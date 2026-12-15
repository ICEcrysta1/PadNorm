"""按 Cargo 的真实包名检查工作区分层，包括所有平台、特性和测试。"""

import json
import subprocess
from collections import deque
from pathlib import Path

# 工作区内允许的直接依赖方向，新增包或跨层引用需要在这里说明。
GUI = {"padnorm-app", "padnorm-gui", "iced-controls"}
BACKEND = {"padnorm-gamepad", "padnorm-sdl"}
DIRECT = {
    "padnorm-app": {"padnorm-gui"},
    "padnorm-gui": {
        "iced-controls",
        "padnorm-core",
        "padnorm-i18n",
        "padnorm-message",
        "padnorm-platform",
        "padnorm-plugin-api",
        "padnorm-theme",
        "fs-kit",
    },
    "iced-controls": {"fs-kit"},
    "padnorm-core": {
        "padnorm-gamepad",
        "padnorm-message",
        "padnorm-platform",
        "padnorm-plugin-api",
        "padnorm-viiper",
        "fs-kit",
    },
    "padnorm-platform": {
        "fs-kit",
        "padnorm-gamepad",
        "padnorm-sdl",
        "padnorm-windows-support",
        "padnorm-linux-support",
    },
    "padnorm-windows-support": BACKEND | {"fs-kit"},
    "padnorm-linux-support": BACKEND,
    "padnorm-sdl": {"padnorm-gamepad", "padnorm-plugin-api", "fs-kit"},
    "padnorm-viiper": {"padnorm-gamepad", "padnorm-plugin-api"},
    "padnorm-gamepad": {"padnorm-plugin-api"},
    "padnorm-i18n": {"padnorm-message", "padnorm-plugin-api"},
    "padnorm-theme": {"padnorm-plugin-api"},
    "padnorm-build": {"fs-kit"},
    "padnorm-message": set(),
    "padnorm-plugin-api": set(),
    "fs-kit": set(),
}
SCOPES = {
    None: DIRECT,
    # 核心测试核对译文，业务代码只投递结构化消息。
    "dev": {
        "padnorm-core": {"padnorm-i18n", "padnorm-platform", "padnorm-viiper"},
        "padnorm-gui": {"iced-controls", "padnorm-platform"},
    },
    "build": {
        "padnorm-app": {"padnorm-build"},
        "padnorm-sdl": {"padnorm-build"},
        "padnorm-viiper": {"padnorm-build"},
        "padnorm-windows-support": {"padnorm-build"},
    },
}
NATIVE = {
    "windows-sys": "padnorm-windows-support",
    "libc": "padnorm-linux-support",
    "sdl3-sys": "padnorm-sdl",
}


def is_iced(name: str) -> bool:
    return name == "iced" or name.startswith("iced_")


def gui_path(member: str, packages: dict, edges: dict) -> list[str] | None:
    # 穿过第三方依赖和工作区外的路径依赖，报告最短路径。
    queue = deque([(member, [packages[member]["name"]])])
    seen = {member}
    while queue:
        node, path = queue.popleft()
        for child in edges[node]:
            if child in seen:
                continue
            seen.add(child)
            target = packages[child]["name"]
            chain = [*path, target]
            if is_iced(target) or target in GUI:
                return chain
            queue.append((child, chain))
    return None


def violations(metadata: dict):
    packages = {p["id"]: p for p in metadata["packages"]}
    edges = {n["id"]: n["dependencies"] for n in metadata["resolve"]["nodes"]}
    for member in metadata["workspace_members"]:
        package = packages[member]
        name = package["name"]
        if name not in DIRECT:
            yield f"{name} 尚未声明工作区依赖边界"
            continue

        if name not in GUI:
            chain = gui_path(member, packages, edges)
            if chain and len(chain) > 2:
                yield f"{' -> '.join(chain)}：非界面包不得间接依赖 GUI"

        for dep in package["dependencies"]:
            target, kind = dep["name"], dep["kind"]
            link = f"{name} -> {target} ({kind or 'normal'})"
            if is_iced(target) and name != "iced-controls":
                yield f"{link}：只有 iced-controls 可以直接依赖 Iced"
            elif target in NATIVE and name != NATIVE[target]:
                yield f"{link}：原生接口应由 {NATIVE[target]} 封装"
            elif name == "fs-kit":
                yield f"{link}：fs-kit 只使用标准库"
            elif target in DIRECT and target not in SCOPES[kind].get(name, ()):
                yield f"{link}：不允许的工作区依赖方向"


if __name__ == "__main__":
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version=1", "--locked", "--all-features"],
            cwd=Path(__file__).resolve().parents[1],
        )
    )
    errors = list(violations(metadata))
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"工作区依赖边界检查通过，共 {len(metadata['workspace_members'])} 个包")
