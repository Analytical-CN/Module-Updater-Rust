#!/usr/bin/env bash
# @behavior: release-upsert
# @requires: git-sync
# @reads: version-meta, authorization, package, git-remote
# @writes: draft-release
# @side-effect: yes
# @rollback: unpublish
# @idempotent: yes
# 建 GitHub 草稿 Release（不发布、不自行打 tag：--no-tag；tag 由框架负责）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
[ -n "$REL" ] && [ -f "$ZIP" ] || die "构建产物不存在" 10
REPO=$(manifest_get publish_repo)
[ -n "$REPO" ] || die "缺发布仓库" 10
TAG=$(framework_tag release "$FRAMEWORK_VERSION") || die "无法生成发布 tag" 10
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
STAGE="$FRAMEWORK_PROJECT/.framework/stage"
python3 "$PROJECT_ROOT/tools/github_publish.py" "$ZIP" "$TAG" "$PC" --display-version "$PV" \
    --repo "$REPO" --confirm --no-tag --stage draft --state-dir "$STAGE" >/dev/null || die "建草稿失败" 31
manifest_set release_tag "$TAG"
emit "{\"stage\":\"draft\",\"tag\":\"$TAG\"}"
