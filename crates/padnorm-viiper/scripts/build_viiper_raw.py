"""从固定源码构建带 USB/IP 修正的 VIIPER 共享库。"""

import argparse
import errno
import hashlib
import os
import platform
import shlex
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from pathlib import Path
from typing import BinaryIO
from urllib.request import urlopen

SCRIPT = Path(__file__).resolve()
ROOT = SCRIPT.parents[3]
PATCH = SCRIPT.parents[1] / "patch" / "raw.patch"
COMMIT = "ef817d51ca1175c86c6c485c0bf52822c5d6ae49"
GO_VERSION = "go1.27.4"


def check_path(path: Path) -> None:
    for entry in (*reversed(path.parents), path):
        try:
            info = entry.lstat()
        except FileNotFoundError:
            break
        if stat.S_ISLNK(info.st_mode) or (
            getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
        ):
            raise ValueError(f"VIIPER 构建路径包含链接或重解析点：{entry}")


def digest(path: Path) -> str:
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def verified_archive(archive: Path, url: str, checksum: str) -> Path:
    if archive.is_file() and digest(archive) == checksum:
        return archive

    with tempfile.TemporaryDirectory(prefix=".download-", dir=archive.parent) as temp:
        candidate = Path(temp) / archive.name
        for attempt in range(3):
            try:
                with urlopen(url, timeout=60) as source, candidate.open("wb") as dest:
                    shutil.copyfileobj(source, dest)
                break
            except OSError:
                if attempt == 2:
                    raise
        if digest(candidate) != checksum:
            raise ValueError(f"SHA256 校验失败：{url}")
        candidate.replace(archive)
    return archive


def extract(archive: Path, destination: Path) -> None:
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as source:
            source.extractall(destination)
    else:
        with tarfile.open(archive, "r:gz") as source:
            source.extractall(destination, filter="data")


def lock_cache(lock: BinaryIO, windows: bool) -> None:
    if windows:
        import msvcrt

        while True:
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
                return
            except OSError as error:
                if error.errno != errno.EACCES:
                    raise
                time.sleep(0.1)
    else:
        import fcntl

        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)


def build(target: str, profile: Path) -> tuple[Path, Path]:
    windows = target == "windows"
    component = "viiper_raw" if windows else "viiper_raw_linux"
    cache = ROOT / ".tmp" / component
    output = profile.with_name(component)
    ext = "zip" if windows else "tar.gz"
    go_checksum = (
        "178ab98950ac69ab25069307dc6ade79f3816e414cce95b4da166a115cde1e7e"
        if windows
        else "7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840"
    )
    source_checksum = (
        "f028404f10698fabcd63195ea13b36dda077ca5ec5a728b14433bdfef991e43b"
        if windows
        else "9a37873653f68de6f02e14ae03bc9ad129dbf922eff2f30ed5dcc656d54317e7"
    )
    source_archive = cache / f"source.{ext}"
    go_archive = cache / f"{GO_VERSION}.{target}-amd64.{ext}"
    toolchain = cache / "toolchains" / GO_VERSION
    go_root = toolchain / "go"
    go = go_root / "bin" / ("go.exe" if windows else "go")
    extracted = toolchain / ".extracted"
    lock_path = cache / "build.lock"
    gopath = cache / "gopath"
    gocache = (output if windows else cache) / "gocache"
    library = output / ("libVIIPER_raw.dll" if windows else "libVIIPER_raw.so")
    header = output / "libVIIPER_raw.h"
    stamp = output / "build.sha256"
    for path in (
        source_archive,
        go_archive,
        go,
        extracted,
        lock_path,
        gopath,
        gocache,
        library,
        header,
        stamp,
    ):
        check_path(path)

    cc = "x86_64-w64-mingw32-clang.exe" if windows else os.environ.get("CC") or "cc"
    executable = shutil.which(shlex.split(cc)[0])
    if executable is None:
        raise ValueError(f"无法找到 VIIPER 的 C 编译器：{cc}")
    compiler = Path(executable).absolute()

    def signature() -> str:
        hashes = (
            digest(path) for path in (SCRIPT, PATCH, compiler, go, library, header)
        )
        return "\n".join((target, cc, go_checksum, source_checksum, *hashes)) + "\n"

    cache.mkdir(parents=True, exist_ok=True)
    output.mkdir(parents=True, exist_ok=True)
    with lock_path.open("a+b") as lock:
        lock_cache(lock, windows)
        toolchain_ready = extracted.is_file() and go.is_file()
        if (
            toolchain_ready
            and library.is_file()
            and header.is_file()
            and stamp.is_file()
            and stamp.read_text(encoding="utf-8") == signature()
        ):
            return library, compiler

        if not toolchain_ready:
            archive = verified_archive(
                go_archive, f"https://dl.google.com/go/{go_archive.name}", go_checksum
            )
            extracted.unlink(missing_ok=True)
            extract(archive, toolchain)
            extracted.write_text(f"{GO_VERSION}\n", encoding="utf-8", newline="\n")
        archive = verified_archive(
            source_archive,
            f"https://codeload.github.com/Alia5/VIIPER/{ext}/{COMMIT}",
            source_checksum,
        )

        with tempfile.TemporaryDirectory(prefix=".build-", dir=output) as temp:
            work = Path(temp)
            extract(archive, work)
            source = work / f"VIIPER-{COMMIT}"
            env = dict(
                os.environ,
                GIT_CEILING_DIRECTORIES=str(work),
                GOTOOLCHAIN="local",
                GOROOT=str(go_root),
                GOOS=target,
                GOARCH="amd64",
                CGO_ENABLED="1",
                CC=cc,
                GOPATH=str(gopath),
                GOCACHE=str(gocache),
            )
            if windows:
                scratch = work / "temp"
                scratch.mkdir()
                env.update(
                    CC=f'"{compiler}"',
                    PATH=f"{compiler.parent}{os.pathsep}{env.get('PATH', '')}",
                    GOTMPDIR=str(scratch),
                    TEMP=str(scratch),
                    TMP=str(scratch),
                )

            actual_version = subprocess.check_output(
                [go, "version"], cwd=source, env=env, text=True
            ).strip()
            if actual_version != f"go version {GO_VERSION} {target}/amd64":
                raise ValueError(
                    f"Go 工具链版本应为 {GO_VERSION}，实际为 {actual_version}"
                )
            subprocess.run(
                ["git", "apply", PATCH],
                cwd=source,
                env=env,
                stdout=sys.stderr,
                check=True,
            )
            subprocess.run(
                [
                    go,
                    "test",
                    "-mod=readonly",
                    "./device/dualsense",
                    "./internal/server/usb",
                    "-count=1",
                    "-timeout=30s",
                ],
                cwd=source,
                env=env,
                stdout=sys.stderr,
                check=True,
            )
            staged_library = work / library.name
            subprocess.run(
                [
                    go,
                    "build",
                    "-mod=readonly",
                    "-trimpath",
                    "-ldflags=-buildid=",
                    "-buildmode=c-shared",
                    "-o",
                    staged_library,
                    "./lib/viiper",
                ],
                cwd=source,
                env=env,
                stdout=sys.stderr,
                check=True,
            )
            (work / header.name).replace(header)
            staged_library.replace(library)
            staged_stamp = work / stamp.name
            staged_stamp.write_text(signature(), encoding="utf-8", newline="\n")
            staged_stamp.replace(stamp)
    return library, compiler


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", type=Path, help="Cargo 输出的构建配置目录")
    args = parser.parse_args()
    host = platform.system().lower()
    target = os.environ.get("CARGO_CFG_TARGET_OS", host)
    if (
        host != target
        or target not in ("windows", "linux")
        or platform.machine().lower() not in ("amd64", "x86_64")
        or (target == "linux" and os.environ.get("HOST") != os.environ.get("TARGET"))
    ):
        parser.error(f"VIIPER {target} x86_64 需要对应类型的宿主机")
    try:
        print(*build(target, Path(os.path.abspath(args.profile))), sep="\n")
    except (
        OSError,
        ValueError,
        subprocess.SubprocessError,
        tarfile.TarError,
        zipfile.BadZipFile,
    ) as error:
        print(f"构建 VIIPER 失败：{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
