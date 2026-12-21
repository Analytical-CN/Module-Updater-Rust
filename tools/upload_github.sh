#!/bin/sh
# [已迁移·兼容壳] 上传链现由框架 runner 驱动，入口为仓库根 publish.sh。
# 授权与仓库来自配置（release/adapters/config.sh），不再现场询问、不再自行打 tag。
# 本壳仅转发，确保所有执行经由 runner（规范 §5.3 / §9.2）。
set -e
ROOT_DIR=$(cd "$(dirname "$0")/.." && pwd)
exec sh "$ROOT_DIR/publish.sh" "$@"
