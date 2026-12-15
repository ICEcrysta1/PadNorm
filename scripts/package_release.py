"""CI 将 Cargo 已构建的产物组装成 PadNorm 发行目录。"""

import argparse
import platform
import shutil
import sys
from functools import partial
from pathlib import Path
from runpy import run_path
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[1]

check_path = partial(
    run_path(str(ROOT / "crates/padnorm-build/scripts/path_safety.py"))["check_path"],
    context="打包路径",
)


def assemble(artifacts: Path, output: Path) -> None:
    if sys.platform not in {"linux", "win32"} or platform.machine().lower() not in {
        "amd64",
        "x86_64",
    }:
        raise ValueError("当前仅支持 Windows x86_64 或 Linux x86_64 发行包")
    output = check_path(output)
    if output.exists() and (not output.is_dir() or any(output.iterdir())):
        raise ValueError(f"发行目录须为空或尚未创建：{output}")

    files = {
        "LICENSE": ROOT / "LICENSE",
        "THIRD_PARTY_NOTICES.md": artifacts / "THIRD_PARTY_NOTICES.md",
        "licenses/VIIPER/LICENSE.txt": ROOT / "third_party/viiper/LICENSE.txt",
        "licenses/VIIPER/COPYING.txt": ROOT / "third_party/viiper/COPYING.txt",
        "licenses/VIIPER/raw.patch": ROOT / "crates/padnorm-viiper/patch/raw.patch",
        "licenses/SDL3/LICENSE.txt": artifacts / "licenses/SDL3/LICENSE.txt",
        "licenses/SDL3/HIDAPI-LICENSE.txt": artifacts
        / "licenses/SDL3/HIDAPI-LICENSE.txt",
        "licenses/SDL3/YUV2RGB-LICENSE.txt": artifacts
        / "licenses/SDL3/YUV2RGB-LICENSE.txt",
    }
    if sys.platform == "win32":
        cargo_files = [
            "padnorm.exe",
            "libVIIPER_raw.dll",
            "SDL3.dll",
            "libunwind.dll",
        ]
        files.update(
            {
                "licenses/HidHide/LICENSE.txt": ROOT
                / "third_party/hidhide/LICENSE.txt",
                "licenses/USBip/LICENSE.txt": ROOT
                / "third_party/usbip-win2/LICENSE.txt",
            }
        )
    else:
        cargo_files = [
            "padnorm",
            "libVIIPER_raw.so",
            "libSDL3.so.0",
        ]
    files.update((name, artifacts / name) for name in cargo_files)
    files = {name: check_path(path) for name, path in files.items()}
    for source in files.values():
        if not source.is_file():
            raise ValueError(f"缺少打包产物：{source}")

    # 所有文件到齐后再发布成品目录。
    output.parent.mkdir(parents=True, exist_ok=True)
    package = output.with_name(f".padnorm-{uuid4().hex}")
    package.mkdir()
    try:
        for name, source in files.items():
            destination = package / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, destination)
        if output.exists():
            output.rmdir()
        package.rename(output)
    finally:
        if package.exists():
            shutil.rmtree(package)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path, help="Cargo 产物目录")
    parser.add_argument("output", type=Path, help="空的或尚未创建的发行目录")
    args = parser.parse_args()
    try:
        assemble(args.artifacts, args.output)
    except (OSError, ValueError) as error:
        parser.exit(1, f"打包失败：{error}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
