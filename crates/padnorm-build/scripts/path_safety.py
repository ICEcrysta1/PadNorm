"""构建与发行脚本共用的路径校验。"""

import os
import stat
from pathlib import Path


def check_path(path: Path, *, context: str) -> Path:
    path = Path(os.path.abspath(path))
    for entry in (*reversed(path.parents), path):
        try:
            info = entry.lstat()
        except FileNotFoundError:
            break
        if stat.S_ISLNK(info.st_mode) or (
            getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
        ):
            raise ValueError(f"{context}包含链接或重解析点：{entry}")
    return path
