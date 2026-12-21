#!/usr/bin/env bash
# @behavior: build
# @requires: fingerprint
# @reads: fingerprint
# @writes: build-output
# @side-effect: no
# @idempotent: yes
# 按指纹决定是否需要重建；cargo 与 hook 并行，命令集中在本工程底层脚本。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
if [ "$(manifest_get need_build)" = no ]; then
    log "构建输入无变化，跳过"
    emit "{\"built\":false}"
    exit 0
fi
OUT=$(sh "$PROJECT_ROOT/tools/build.sh" 2>&1) || die "构建失败: $OUT" 20
log "$OUT"
emit "{\"built\":true}"
