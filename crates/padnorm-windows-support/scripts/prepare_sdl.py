"""准备 SDL3 Windows x64 运行库及许可证。"""

from __future__ import annotations

import argparse
import hashlib
import shutil
from functools import partial
from io import BytesIO
from pathlib import Path
from runpy import run_path
from typing import BinaryIO
from urllib.request import urlopen
from uuid import uuid4
from zipfile import BadZipFile, ZipFile

ROOT = Path(__file__).resolve().parents[3]
VERSION = "3.4.22"
ASSET = f"SDL3-{VERSION}-win32-x64.zip"
CHECKSUM = "274a51d063f1e66dc4a529af80e52e5f9de382be3f045b84f0560d76b277f417"
URL = f"https://github.com/libsdl-org/SDL/releases/download/release-{VERSION}/{ASSET}"
FILES = ("SDL3.dll", "LICENSE.txt")

check_path = partial(
    run_path(str(ROOT / "crates/padnorm-build/scripts/path_safety.py"))["check_path"],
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


def prepare(output: Path) -> None:
    archive = check_path(output / ASSET)
    output = archive.parent
    for name in FILES:
        check_path(output / name)
    output.mkdir(parents=True, exist_ok=True)

    if not archive.is_file() or sha256(archive) != CHECKSUM:
        with urlopen(URL, timeout=60) as source:
            stage(source, archive, CHECKSUM)

    with ZipFile(archive) as zip_file:
        for name in FILES:
            try:
                content = zip_file.read(name)
            except KeyError as error:
                raise ValueError(f"SDL {VERSION} 归档缺少 {name}") from error
            target = output / name
            check_path(target)
            if not target.is_file() or target.read_bytes() != content:
                stage(BytesIO(content), target)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="SDL 归档和运行库目录")
    args = parser.parse_args()
    try:
        prepare(args.output)
    except (OSError, ValueError, BadZipFile) as error:
        parser.exit(1, f"准备 SDL3 运行库失败：{error}\n")


if __name__ == "__main__":
    main()
