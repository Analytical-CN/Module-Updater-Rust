#!/bin/sh
# 调用 build/pack.py 生成当前版本的 Module-Updater-<version>.zip。
# stdout 只输出 zip 绝对路径；过程信息走 stderr，便于主脚本捕获路径。
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

python3 "$ROOT_DIR/build/pack.py" 1>&2
ZIP=$(zip_path)
[ -f "$ZIP" ] || { echo "打包产物缺失: $ZIP" >&2; exit 1; }
printf '%s\n' "$ZIP"
