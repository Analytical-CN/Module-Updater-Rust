#!/bin/sh
# 校验平板型号并把 zip 推送到 /data/local/tmp/；不改模块。stdout 输出远端路径。
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

ZIP=${1:-$(zip_path)}
[ -f "$ZIP" ] || { echo "zip 不存在: $ZIP" >&2; exit 1; }
require_device
REMOTE="/data/local/tmp/$(basename "$ZIP")"
echo "[push] $(basename "$ZIP") -> $MU_DEVICE ($MODEL):$REMOTE" >&2
"$ADB" -s "$MU_DEVICE" push "$ZIP" "$REMOTE" >/dev/null
printf '%s\n' "$REMOTE"
