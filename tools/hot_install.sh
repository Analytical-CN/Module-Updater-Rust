#!/bin/sh
# 日常改动后的固定主流程：构建 → 打包 → 推送平板 → 热安装并校验。
# 不改版本号、不提交、不打 tag、不触碰 GitHub。
# 用法: sh tools/hot_install.sh [--no-build] [--hook]
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

NO_BUILD=0
HOOK_ARG=""
for a in "$@"; do
    case "$a" in
        --no-build) NO_BUILD=1 ;;
        --hook) HOOK_ARG="--hook" ;;
        *) echo "用法: sh tools/hot_install.sh [--no-build] [--hook]" >&2; exit 2 ;;
    esac
done

if [ "$NO_BUILD" = 0 ]; then
    if [ -n "$HOOK_ARG" ]; then
        sh "$TOOLS_DIR/build.sh" "$HOOK_ARG"
    else
        sh "$TOOLS_DIR/build.sh"
    fi
else
    echo "[hot_install] 跳过构建（--no-build）" >&2
fi

ZIP=$(MU_DEV_BUILD=1 sh "$TOOLS_DIR/package.sh" | tail -n 1)
echo "[hot_install] 产物: $ZIP ($(wc -c < "$ZIP" | tr -d ' ') bytes)" >&2
sh "$TOOLS_DIR/device_push.sh" "$ZIP" >/dev/null
sh "$TOOLS_DIR/device_install.sh" "$ZIP"
