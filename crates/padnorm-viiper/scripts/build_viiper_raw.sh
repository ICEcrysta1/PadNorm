#!/usr/bin/env bash
# 构建带 USB/IP 修正的 Linux VIIPER 共享库。
set -euo pipefail

if (( $# > 1 )); then
    printf '用法：bash %s [输出目录]\n' "$0" >&2
    exit 2
fi
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    printf '此脚本需要 Linux x86_64。\n' >&2
    exit 1
fi

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
patch="$script_dir/../patch/raw.patch"
repo=$(cd -- "$script_dir/../../.." && pwd -P)
cache="$repo/.tmp/viiper_raw_linux"
output=${1:-"$repo/target/viiper_raw_linux"}
commit=ef817d51ca1175c86c6c485c0bf52822c5d6ae49
go_archive=go1.27.2.linux-amd64.tar.gz

mkdir -p -- "$cache" "$output"
output=$(cd -- "$output" && pwd -P)
export CC="${CC:-cc}"
compiler=$(command -v -- "${CC%% *}" || true)
library="$output/libVIIPER_raw.so"
header="$output/libVIIPER_raw.h"
stamp="$output/build.sha256"

# 并发调用共享下载缓存，由 VIIPER 校验自己的构建产物。
exec 9>"$cache/build.lock"
flock 9
signature() {
    printf '%s\n' "$CC"
    sha256sum -- "$script_dir/build_viiper_raw.sh" "$patch" "$library" "$header"
    if [[ -f $compiler ]]; then
        sha256sum -- "$compiler"
    fi
}
if [[ -f $library && -f $header && -f $stamp && $(<"$stamp") == "$(signature)" ]]; then
    printf '%s\n' "$library"
    exit 0
fi

work=$(mktemp -d -- "$output/.build.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT

verified_archive() (
    archive="$cache/$1"
    url=$2
    digest=$3
    candidate=$archive
    if [[ ! -f $archive ]]; then
        candidate=$(mktemp -- "$archive.XXXXXXXX")
        trap 'rm -f -- "$candidate"' EXIT
        curl --fail --location --silent --show-error --retry 2 --output "$candidate" "$url"
    fi
    actual=$(sha256sum < "$candidate")
    if [[ ${actual%% *} != "$digest" ]]; then
        printf 'SHA256 校验失败：%s\n' "$candidate" >&2
        exit 1
    fi
    if [[ $candidate != "$archive" ]]; then
        mv -fT -- "$candidate" "$archive"
    fi
)

verified_archive source.tar.gz "https://codeload.github.com/Alia5/VIIPER/tar.gz/$commit" \
    9a37873653f68de6f02e14ae03bc9ad129dbf922eff2f30ed5dcc656d54317e7
verified_archive "$go_archive" "https://dl.google.com/go/$go_archive" \
    ecbadb99091a3f46e31f5f934b068b1864eafa7995211b39eaddf76996045fe5
tar -xzf "$cache/source.tar.gz" -C "$work"
tar -xzf "$cache/$go_archive" -C "$work"

export GOTOOLCHAIN=local GOOS=linux GOARCH=amd64 CGO_ENABLED=1
export GOPATH="$cache/gopath" GOCACHE="$cache/gocache"
go="$work/go/bin/go"
cd -- "$work/VIIPER-$commit"
# 解压目录可能位于 PadNorm 仓库内，补丁以 VIIPER 源码目录为根。
GIT_CEILING_DIRECTORIES="$work" git apply "$patch"
"$go" test -mod=readonly ./device/dualsense ./internal/server/usb -count=1 -timeout=30s
"$go" build -mod=readonly -trimpath '-ldflags=-buildid=' -buildmode=c-shared \
    -o "$work/libVIIPER_raw.so" ./lib/viiper

cd -- "$output"
mv -fT -- "$work/libVIIPER_raw.h" "$header"
mv -fT -- "$work/libVIIPER_raw.so" "$library"
signature > "$work/build.sha256"
mv -fT -- "$work/build.sha256" "$stamp"
printf '%s\n' "$library"
