#!/usr/bin/env bash
# @behavior: commit
# @requires: package
# @reads: version-sources, package
# @writes: git-commit
# @side-effect: yes
# @rollback: rollback-commit
# @idempotent: yes
# 仅本地提交本次发版变更，不推远端。提交信息由工程配置生成。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
MSG="release: $PV (versionCode $PC)"
if [ "$(git -C "$PROJECT_ROOT" log -1 --format=%s)" = "$MSG" ]; then
    log "HEAD 已是本次提交，跳过"
elif git -C "$PROJECT_ROOT" add -A && ! git -C "$PROJECT_ROOT" diff --cached --quiet; then
    git -C "$PROJECT_ROOT" commit -q -m "$MSG" || die "提交失败" 20
else
    log "无可提交变更，跳过"
fi
emit "{\"commit\":\"$(git -C "$PROJECT_ROOT" rev-parse HEAD)\"}"
