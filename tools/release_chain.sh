#!/bin/sh
# [已迁移·兼容壳] 发版链现由框架 runner 驱动，入口为仓库根 release.sh。
# 版本由 version-state/dev 游标计算，不再接受 <version> <versionCode> 参数。
# 本壳仅转发，确保所有执行经由 runner（规范 §5.3 / §9.2），不再自行编排或打 tag。
set -e
ROOT_DIR=$(cd "$(dirname "$0")/.." && pwd)
exec sh "$ROOT_DIR/release.sh" "$@"
