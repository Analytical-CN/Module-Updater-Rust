#!/bin/sh
# 在平板上对已推送的 zip 执行 ksud module install 热安装，并校验 module.prop 版本与 scripts/mu md5。
# 不执行发版/打 tag/上传 GitHub。
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

ZIP=${1:-$(zip_path)}
[ -f "$ZIP" ] || { echo "zip 不存在: $ZIP" >&2; exit 1; }
require_device
REMOTE="/data/local/tmp/$(basename "$ZIP")"

echo "[install] ksud module install $REMOTE" >&2
OUT=$("$ADB" -s "$MU_DEVICE" shell "set -e; [ -f '$REMOTE' ] || { echo '__MISSING__' >&2; exit 3; }; /data/adb/ksu/bin/ksud module install '$REMOTE'; rc=\$?; rm -f '$REMOTE'; echo __RC=\$rc" 2>&1 || true)
printf '%s\n' "$OUT" | tr -d '\r' >&2
RC=$(printf '%s\n' "$OUT" | tr -d '\r' | sed -n 's/^__RC=//p' | tail -n 1)
if printf '%s\n' "$OUT" | grep -q '__MISSING__'; then
    echo "远端 zip 不存在：请先运行 tools/device_push.sh $(basename "$ZIP")" >&2
    exit 3
fi
[ "${RC:-}" = "0" ] || { echo "热安装失败（ksud 返回 ${RC:-unknown}）" >&2; exit 1; }

ID=$(module_id)
VER=$(module_version)
CODE=$(module_code)
LOCAL_MD5=$(md5sum "$ROOT_DIR/scripts/mu" | cut -d' ' -f1)
REMOTE_MOD="/data/adb/modules/$ID"
INFO=$("$ADB" -s "$MU_DEVICE" shell "grep -E '^(id|version|versionCode)=' '$REMOTE_MOD/module.prop' 2>&1; md5sum '$REMOTE_MOD/scripts/mu' 2>&1; [ -f '$REMOTE_MOD/service.sh' ] && echo SERVICE=ok || echo SERVICE=missing; [ -f '$REMOTE_MOD/LICENSE' ] && echo LICENSE=ok || echo LICENSE=missing" | tr -d '\r')
printf '%s\n' "$INFO" >&2
printf '%s\n' "$INFO" | grep -q "^id=$ID\$" || { echo "校验失败: module id 不符（期望 $ID）" >&2; exit 1; }
printf '%s\n' "$INFO" | grep -q "^version=$VER\$" || { echo "校验失败: version 不是 $VER" >&2; exit 1; }
printf '%s\n' "$INFO" | grep -q "^versionCode=$CODE\$" || { echo "校验失败: versionCode 不是 $CODE" >&2; exit 1; }
printf '%s\n' "$INFO" | grep -q "$LOCAL_MD5" || { echo "校验失败: scripts/mu md5 不一致（本地 $LOCAL_MD5）" >&2; exit 1; }
printf '%s\n' "$INFO" | grep -q '^SERVICE=ok$' || { echo "校验失败: 缺少 service.sh" >&2; exit 1; }
printf '%s\n' "$INFO" | grep -q '^LICENSE=ok$' || { echo "校验失败: 缺少 LICENSE" >&2; exit 1; }
echo "[install] OK: $ID $VER ($CODE) 已热安装，mu md5 $LOCAL_MD5 一致" >&2
