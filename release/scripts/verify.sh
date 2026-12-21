#!/usr/bin/env bash
# @behavior: verify
# @requires: deploy
# @reads: package, device
# @writes: none
# @side-effect: no
# @idempotent: yes
# 独立行为：复核设备版本/versionCode/mu 指纹与产物一致。
# 验证记录（基线、commit、产物哈希）由框架在 dev 链成功后写入 .framework/verified.json（规范 §2）。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
REL=$(manifest_get zip_rel)
ZIP="$FRAMEWORK_PROJECT/$REL"
[ -n "$REL" ] && [ -f "$ZIP" ] || die "构建产物不存在" 10
REMOTE_DIR="$REMOTE_DIR_BASE/$MODULE_NAME"
sh "$PROJECT_ROOT/tools/device_release.sh" verify "$ZIP" "$REMOTE_DIR" >&2 || die "设备校验失败" 31
emit "{\"verified\":true}"
