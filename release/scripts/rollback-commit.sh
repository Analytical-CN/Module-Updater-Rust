#!/usr/bin/env bash
# @behavior: rollback-commit
# @reads: none
# @writes: none
# @side-effect: no
# @idempotent: yes
# 失败回滚：本地重置到提交前（manifest 记录提交前 HEAD）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
BASE=$(manifest_get head_before)
if [ -n "$BASE" ]; then
    git -C "$PROJECT_ROOT" reset --soft "$BASE" || log "回滚 commit 失败"
    log "commit 已回滚到 $BASE"
else
    log "无提交前基线，跳过回滚"
fi
emit "{\"rolled\":\"commit\"}"
