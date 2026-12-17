"""从固定源码构建带 USB/IP 修正的 VIIPER 共享库。"""

import argparse
import errno
import hashlib
import os
import platform
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from functools import partial
from pathlib import Path
from runpy import run_path
from typing import BinaryIO
from urllib.request import urlopen

SCRIPT = Path(__file__).resolve()
ROOT = SCRIPT.parents[3]
PATCH = SCRIPT.parents[1] / "patch" / "raw.patch"
COMMIT = "84adecba3a7e109a02a76a8c4ba63192adb9080a"
GO_VERSION = "go1.27.5"

check_path = partial(
    run_path(str(ROOT / "crates/padnorm-build/scripts/path_safety.py"))["check_path"],
    context="VIIPER 构建路径",
)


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
        # 归档已校验；使用 Linux 的 tar 解包，避免依赖 Python 3.12 的提取过滤接口。
        destination.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [
                "tar",
                "-xzf",
                archive,
                "-C",
                destination,
                "--no-same-owner",
                "--no-same-permissions",
            ],
            stdout=sys.stderr,
            check=True,
        )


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
        "d32fac0b088b92c35df5c230fd5e8a71f3b68c5196c5c53dd349cbcb989e1847"
        if windows
        else "174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91"
    )
    source_checksum = (
        "0eb76b177621e38134557b30bade5d1f36c1f57c6c38b7663c1e37e8c0e8cd4f"
        if windows
        else "98d3641c36fd999dddef9fd5fecee333fa5a1bd681c27c9c0d2e87f27d14c7f9"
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

    cc = os.environ.get("CC") or "cc"
    executable = shutil.which(cc if windows else shlex.split(cc)[0])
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
            # 上游设备测试的本地服务器间接导入安装器，源码包未生成其嵌入资源。
            shutil.copyfile(
                source / "LICENSE.txt", source / "internal/install/bundle/licenses.txt"
            )
            subprocess.run(
                [
                    go,
                    "test",
                    "-mod=readonly",
                    "./device/dualsense",
                    "./device/dualshock4",
                    "./device/xbox360",
                    "./device/ns2pro",
                    "./device/keyboard",
                    "./device/mouse",
                    "./internal/server/usb",
                    "./lib/viiper",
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
        zipfile.BadZipFile,
    ) as error:
        print(f"构建 VIIPER 失败：{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
