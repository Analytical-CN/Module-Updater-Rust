#!/usr/bin/env bash
# @behavior: unpublish
# @reads: none
# @writes: none
# @side-effect: no
# @idempotent: yes
# 回滚行为：删除本次草稿 Release 或把已发布 Release 转回草稿（不留半成品公开页）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REPO=$(manifest_get publish_repo)
[ -n "$REPO" ] || { emit '{"rolled":"publish","skipped":true}'; exit 0; }
TAG=$(manifest_get release_tag)
[ -n "$TAG" ] || TAG=$(framework_tag release "${FRAMEWORK_VERSION:-}" 2>/dev/null || true)
[ -n "$TAG" ] || { emit '{"rolled":"publish","skipped":true}'; exit 0; }
PC=$(manifest_get project_code)
PV=$(manifest_get project_version)
STAGE="$FRAMEWORK_PROJECT/.framework/stage"
python3 "$PROJECT_ROOT/tools/github_publish.py" "-" "$TAG" "$PC" --display-version "$PV" \
    --repo "$REPO" --confirm --no-tag --stage unpublish --state-dir "$STAGE" >/dev/null 2>&1 \
    || log "unpublish 未完全成功，请人工检查"
emit '{"rolled":"publish"}'
