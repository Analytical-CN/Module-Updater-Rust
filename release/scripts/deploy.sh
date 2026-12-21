#!/usr/bin/env bash
# @behavior: deploy
# @requires: commit
# @reads: package, git-commit
# @writes: device
# @side-effect: yes
# @rollback: rollback-deploy
# @idempotent: no
# 推 zip 到设备 /sdcard/Download/magisk/<模块name>/ 并热安装。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
[ -n "$REL" ] && [ -f "$ZIP" ] || die "构建产物不存在: ${REL:-<空>}" 10
REMOTE_DIR="$REMOTE_DIR_BASE/$MODULE_NAME"
sh "$PROJECT_ROOT/tools/device_release.sh" push "$ZIP" "$REMOTE_DIR" >/dev/null || die "推送失败" 31
sh "$PROJECT_ROOT/tools/device_release.sh" install "$ZIP" "$REMOTE_DIR" >/dev/null || die "热安装失败" 31
manifest_set deployed "yes"
emit "{\"deployed\":\"$MODULE_NAME\",\"remote\":\"$REMOTE_DIR\"}"
