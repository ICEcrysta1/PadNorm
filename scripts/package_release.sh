#!/usr/bin/env bash
# 按 Linux 运行资源清单组装发行目录。
set -euo pipefail

if (( $# != 2 )); then
    printf '用法：bash %s <Cargo 产物目录> <发行目录>\n' "$0" >&2
    exit 2
fi

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." >/dev/null && pwd -P)
artifacts=$(realpath -ms -- "$1")
output=$(realpath -ms -- "$2")
runtime="$repo/target/viiper_raw_linux/runtime"
manifest=padnorm.runtime-files

if [[ $output == "$artifacts" || $output == "$runtime" ]]; then
    printf '发行目录必须与 Cargo 产物目录和运行资源目录分开。\n' >&2
    exit 1
fi

assert_path() {
    local resolved
    resolved=$(realpath -m -- "$1")
    if [[ $resolved != "$1" || -L $1 ]]; then
        printf '发行路径包含符号链接：%s\n' "$1" >&2
        exit 1
    fi
}

assert_path "$runtime/$manifest"
mapfile -t resources < "$runtime/$manifest"
sources=("$artifacts/padnorm")
destinations=("$output/padnorm")

for relative in "${resources[@]}"; do
    case "/${relative,,}/" in
        *//*|*/./*|*/../*|/config/*|/padnorm/*|/padnorm.runtime-files/*|*\\*|*:*|*[[:cntrl:]]*)
            printf '无效的运行资源路径：%s\n' "$relative" >&2
            exit 1
            ;;
    esac
    sources+=("$runtime/$relative")
    destinations+=("$output/$relative")
done
sources+=("$runtime/$manifest")
destinations+=("$output/$manifest")

# 验证完整清单后再复制，保留 Linux 可执行文件的权限。
for index in "${!sources[@]}"; do
    source=${sources[index]}
    destination=${destinations[index]}
    assert_path "$source"
    assert_path "$destination"
    if [[ ! -f $source ]]; then
        printf '缺少构建产物：%s\n' "$source" >&2
        exit 1
    fi
    if [[ -e $destination && ! -f $destination ]]; then
        printf '发行目标必须是普通文件：%s\n' "$destination" >&2
        exit 1
    fi
done

for index in "${!sources[@]}"; do
    destination=${destinations[index]}
    mkdir -p -- "${destination%/*}"
    cp --remove-destination --preserve=mode -T -- "${sources[index]}" "$destination"
done
printf '%s\n' "$output"
