#!/usr/bin/env bash
# @behavior: verify-assets
# @requires: assets-upload
# @reads: package, authorization, assets-uploaded
# @writes: none
# @side-effect: no
# @idempotent: yes
# 校验远端草稿附件存在、字节数与本地产物一致（只读）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
TAG=$(manifest_get release_tag)
REPO=$(manifest_get publish_repo)
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
[ -n "$REL" ] && [ -f "$ZIP" ] && [ -n "$TAG" ] && [ -n "$REPO" ] || die "校验前置状态缺失" 10
STAGE="$FRAMEWORK_PROJECT/.framework/stage"
python3 "$PROJECT_ROOT/tools/github_publish.py" "$ZIP" "$TAG" "$PC" --display-version "$PV" \
    --repo "$REPO" --confirm --no-tag --stage verify-assets --state-dir "$STAGE" >/dev/null || die "附件校验失败" 31
emit "{\"assets\":\"verified\"}"
