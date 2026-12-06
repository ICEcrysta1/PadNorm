"""准备 SDL3 Windows x64 和 Linux x86_64 运行库及许可证。"""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import subprocess
import tempfile
from functools import partial
from io import BytesIO
from pathlib import Path
from runpy import run_path
from typing import BinaryIO
from urllib.request import urlopen
from uuid import uuid4
from zipfile import BadZipFile, ZipFile

VERSION = "3.4.22"

check_path = partial(
    run_path(str(Path(__file__).resolve().with_name("path_safety.py")))["check_path"],
    context="SDL 构建路径",
)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(128 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def stage(source: BinaryIO, target: Path, checksum: str | None = None) -> None:
    check_path(target)
    candidate = target.with_name(f"{target.name}.{uuid4().hex}.part")
    output = candidate.open("xb")
    try:
        with output:
            shutil.copyfileobj(source, output)
        digest = sha256(candidate)
        if checksum is not None and digest != checksum:
            raise ValueError(f"SDL {VERSION} 归档校验失败")
        check_path(target)
        if not target.is_file() or sha256(target) != digest:
            candidate.replace(target)
    finally:
        candidate.unlink(missing_ok=True)


def stage_windows(archive: Path, output: Path) -> None:
    with ZipFile(archive) as zip_file:
        for name in ("SDL3.dll", "LICENSE.txt"):
            try:
                content = zip_file.read(name)
            except KeyError as error:
                raise ValueError(f"SDL {VERSION} 归档缺少 {name}") from error
            target = output / name
            check_path(target)
            if not target.is_file() or target.read_bytes() != content:
                stage(BytesIO(content), target)


def stage_linux(archive: Path, output: Path) -> None:
    source = check_path(output / archive.stem)
    if not source.exists():
        with tempfile.TemporaryDirectory(prefix=".source-", dir=output) as temporary:
            with ZipFile(archive) as zip_file:
                zip_file.extractall(temporary)
            (Path(temporary) / source.name).rename(source)

    build = check_path(output / f"{archive.stem}-build")
    # 窗口和音频不使用 SDL，保留手柄、HIDAPI、电量与传感器支持。
    subprocess.run(
        [
            "cmake", "-S", source, "-B", build,
            "-DCMAKE_BUILD_TYPE=Release", "-DSDL_SHARED=ON", "-DSDL_STATIC=OFF",
            f"-DSDL_REVISION=SDL-release-{VERSION}",
            "-DSDL_UNIX_CONSOLE_BUILD=ON",
            "-DSDL_VIDEO=OFF", "-DSDL_AUDIO=OFF", "-DSDL_TEST_LIBRARY=OFF",
        ],
        check=True,
    )
    jobs = os.environ.get("NUM_JOBS") or str(os.cpu_count() or 1)
    subprocess.run(
        ["cmake", "--build", build, "--target", "SDL3-shared", "--parallel", jobs],
        check=True,
    )
    library = (build / "libSDL3.so.0").resolve(strict=True)
    if library.parent != build:
        raise ValueError(f"SDL3 共享库不在构建目录中：{library}")
    for origin, name in (
        (library, "libSDL3.so.0"),
        (source / "LICENSE.txt", "LICENSE.txt"),
        (source / "src/hidapi/LICENSE-bsd.txt", "HIDAPI-LICENSE.txt"),
        (source / "src/video/yuv2rgb/LICENSE", "YUV2RGB-LICENSE.txt"),
    ):
        origin = check_path(origin)
        target = check_path(output / name)
        if not target.is_file() or sha256(target) != sha256(origin):
            with origin.open("rb") as contents:
                stage(contents, target)


def prepare(output: Path, target: str) -> None:
    if target == "windows":
        name = f"SDL3-{VERSION}-win32-x64.zip"
        url = f"https://github.com/libsdl-org/SDL/releases/download/release-{VERSION}/{name}"
        checksum = "274a51d063f1e66dc4a529af80e52e5f9de382be3f045b84f0560d76b277f417"
    else:
        name = f"SDL-release-{VERSION}.zip"
        url = f"https://codeload.github.com/libsdl-org/SDL/zip/refs/tags/release-{VERSION}"
        checksum = "a0339081f0bea3e31fce2a46c2d1750bc00c5298dd8f4681ab19e3f39a2a3449"
    archive = check_path(output / name)
    output = archive.parent
    output.mkdir(parents=True, exist_ok=True)
    if not archive.is_file() or sha256(archive) != checksum:
        with urlopen(url, timeout=60) as source:
            stage(source, archive, checksum)
    if target == "windows":
        stage_windows(archive, output)
        return

    import fcntl

    # debug 和 release 共用源码、CMake 目录与 SDL3 运行库。
    with check_path(output / "build.lock").open("ab") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        stage_linux(archive, output)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=("windows", "linux"), help="目标操作系统")
    parser.add_argument("output", type=Path, help="SDL 归档和运行库目录")
    args = parser.parse_args()
    try:
        prepare(args.output, args.target)
    except (OSError, ValueError, BadZipFile, subprocess.CalledProcessError) as error:
        parser.exit(1, f"准备 SDL3 运行库失败：{error}\n")


if __name__ == "__main__":
    main()
