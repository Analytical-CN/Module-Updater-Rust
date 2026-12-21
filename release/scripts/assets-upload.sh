#!/usr/bin/env bash
# @behavior: assets-upload
# @requires: release-upsert
# @reads: package, authorization, draft-release
# @writes: assets-uploaded
# @side-effect: yes
# @rollback: unpublish
# @idempotent: yes
# 上传 zip 附件到草稿 Release（不发布）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
TAG=$(manifest_get release_tag)
REPO=$(manifest_get publish_repo)
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
[ -n "$REL" ] && [ -f "$ZIP" ] && [ -n "$TAG" ] && [ -n "$REPO" ] || die "上传前置状态缺失" 10
STAGE="$FRAMEWORK_PROJECT/.framework/stage"
python3 "$PROJECT_ROOT/tools/github_publish.py" "$ZIP" "$TAG" "$PC" --display-version "$PV" \
    --repo "$REPO" --confirm --no-tag --stage assets --state-dir "$STAGE" >/dev/null || die "附件上传失败" 31
emit "{\"stage\":\"assets\",\"tag\":\"$TAG\"}"
