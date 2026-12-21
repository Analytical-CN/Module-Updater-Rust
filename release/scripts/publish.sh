#!/usr/bin/env bash
# @behavior: publish
# @requires: verify-assets
# @reads: package, authorization, assets-uploaded, version-meta
# @writes: published
# @side-effect: yes
# @rollback: unpublish
# @idempotent: yes
# 公开发布草稿 Release（publish 成功即链条成功、不可逆）；不自行打 tag。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
TAG=$(manifest_get release_tag)
REPO=$(manifest_get publish_repo)
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
[ -n "$REL" ] && [ -f "$ZIP" ] && [ -n "$TAG" ] && [ -n "$REPO" ] || die "发布前置状态缺失" 10
STAGE="$FRAMEWORK_PROJECT/.framework/stage"
python3 "$PROJECT_ROOT/tools/github_publish.py" "$ZIP" "$TAG" "$PC" --display-version "$PV" \
    --repo "$REPO" --confirm --no-tag --stage publish --state-dir "$STAGE" >/dev/null || die "发布失败" 31
emit "{\"published\":\"$PV\",\"tag\":\"$TAG\"}"
