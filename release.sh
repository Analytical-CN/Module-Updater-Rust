#!/usr/bin/env bash
# 发版链入口（dev 通道）：一次调用跑到底，stdout 仅一行 JSON（§0）。
# 版本由框架从 version-state/dev 游标计算，入口不传版本、不自行解析参数。
# 用法: ./release.sh [--verbose]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
FW_DIR=${FRAMEWORK_DIR:-/home/analytical-cn/Data/FrameWork/发版链规范及其框架runner}
exec bash "$FW_DIR/release.sh" --project "$HERE/release" "$@"
