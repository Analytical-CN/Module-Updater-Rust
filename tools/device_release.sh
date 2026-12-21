#!/bin/sh
# 发版专用：把 zip 推到设备 /sdcard/Download/magisk/<模块name>/ 并从该路径热安装。
# 兼容 adb root 与仅设备内 su 两种情况（荣耀机 adb root 关闭）。
# 用法: sh tools/device_release.sh push <zip> <remote-dir> | install <zip> <remote-dir>
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

ACTION=${1:-}
ZIP=${2:-}
REMOTE_DIR=${3:-}
# push/install/verify 需要 zip；rollback 只需模块 id（放在 $2）。
case "$ACTION" in
    rollback)
        MODULE_ID_ARG=${2:-}
        [ -n "$MODULE_ID_ARG" ] || { echo "缺少模块 id" >&2; exit 2; }
        if [ -n "${MU_DEVICE:-}" ]; then
            DEVICE="$MU_DEVICE"; MODEL=${MU_DEVICE_MODEL:-}
        else
            require_device
        fi
        ROOT_UID=$("$ADB" -s "$MU_DEVICE" shell id -u 2>/dev/null | tr -d '\r\n')
        if [ "$ROOT_UID" = 0 ]; then
            "$ADB" -s "$MU_DEVICE" shell "[ -d /data/adb/modules/$MODULE_ID_ARG ] && touch /data/adb/modules/$MODULE_ID_ARG/disable" >/dev/null 2>&1 || true
        else
            "$ADB" -s "$MU_DEVICE" shell "su -c \"[ -d /data/adb/modules/$MODULE_ID_ARG ] && touch /data/adb/modules/$MODULE_ID_ARG/disable\"" >/dev/null 2>&1 || true
        fi
        echo "[rollback] $MODULE_ID_ARG 已禁用（未删除数据）"
        exit 0
        ;;
esac
[ -f "$ZIP" ] || { echo "zip 不存在: $ZIP" >&2; exit 2; }
[ -n "$REMOTE_DIR" ] || { echo "缺少远端目录" >&2; exit 2; }
# 由发版链调用时设备已校验过（MU_DEVICE 已 export），跳过重复探测；独立调用仍校验。
if [ -n "${MU_DEVICE:-}" ]; then
    DEVICE="$MU_DEVICE"
    MODEL=${MU_DEVICE_MODEL:-}
else
    require_device
fi

ROOT_UID=$("$ADB" -s "$MU_DEVICE" shell id -u 2>/dev/null | tr -d '\r\n')
if [ "$ROOT_UID" = "0" ]; then
    SU_MODE=0
else
    SU_MODE=1
    # adb root 不可用时，设备内 su 必须可用；否则拒绝写入。
    SU_UID=$("$ADB" -s "$MU_DEVICE" shell 'su -c id -u' 2>/dev/null | tr -d '\r\n')
    [ "$SU_UID" = "0" ] || { echo "设备无 root（adb uid=$ROOT_UID, su uid=${SU_UID:-none}）" >&2; exit 1; }
fi

# 远端命令统一入口：SU_MODE=1 时用 su -c 包一层；路径含空格，内部用单引号。
run_root() {
    if [ "$SU_MODE" = "0" ]; then
        "$ADB" -s "$MU_DEVICE" shell "$1"
    else
        "$ADB" -s "$MU_DEVICE" shell "su -c \"$1\""
    fi
}

REMOTE_ZIP="$REMOTE_DIR/$(basename "$ZIP")"

case "$ACTION" in
    push)
        run_root "mkdir -p '$REMOTE_DIR'"
        echo "[push] $(basename "$ZIP") -> $MU_DEVICE:$REMOTE_ZIP"
        "$ADB" -s "$MU_DEVICE" push "$ZIP" "$REMOTE_ZIP" >/dev/null
        ;;
    install)
        KSUD=$(run_root "[ -x /data/adb/ksu/bin/ksud ] && echo /data/adb/ksu/bin/ksud || echo /data/adb/ksud" | tr -d '\r\n' | tail -n 1)
        [ -n "$KSUD" ] || { echo "找不到 ksud" >&2; exit 1; }
        OUT=$(run_root "$KSUD module install '$REMOTE_ZIP' && echo __OK" 2>&1 || true)
        if ! printf '%s\n' "$OUT" | grep -q '^__OK$'; then
            printf '%s\n' "$OUT" | tr -d '\r' >&2
            echo "热安装失败（ksud 未返回成功标记）" >&2
            exit 1
        fi

        ID=$(module_id)
        VER=$(module_version)
        CODE=$(module_code)
        LOCAL_MD5=$(md5sum "$ROOT_DIR/scripts/mu" | cut -d' ' -f1)
        MOD="/data/adb/modules/$ID"
        INFO=$(run_root "grep -E '^(id|version|versionCode)=' '$MOD/module.prop'; md5sum '$MOD/scripts/mu'; [ -f '$MOD/service.sh' ] && echo SERVICE=ok; [ -f '$MOD/LICENSE' ] && echo LICENSE=ok" | tr -d '\r')
        CHECK="ok"
        printf '%s\n' "$INFO" | grep -q "^id=$ID\$" || CHECK="id 不符（期望 $ID）"
        printf '%s\n' "$INFO" | grep -q "^version=$VER\$" || CHECK="version 不是 $VER"
        printf '%s\n' "$INFO" | grep -q "^versionCode=$CODE\$" || CHECK="versionCode 不是 $CODE"
        printf '%s\n' "$INFO" | grep -q "$LOCAL_MD5" || CHECK="mu md5 不一致（期望 $LOCAL_MD5）"
        printf '%s\n' "$INFO" | grep -q '^SERVICE=ok$' || CHECK="缺少 service.sh"
        printf '%s\n' "$INFO" | grep -q '^LICENSE=ok$' || CHECK="缺少 LICENSE"
        if [ "$CHECK" != "ok" ]; then
            echo "[install] 校验失败：$CHECK；设备实际：" >&2
            printf '%s\n' "$INFO" >&2
            exit 1
        fi
        echo "[install] OK: $ID $VER ($CODE)"
        ;;
    verify)
        # 只读复核：设备已装版本/versionCode/mu 指纹与本地产物一致，不做任何写入。
        ID=$(module_id)
        VER=$(module_version)
        CODE=$(module_code)
        LOCAL_MD5=$(md5sum "$ROOT_DIR/scripts/mu" | cut -d' ' -f1)
        MOD="/data/adb/modules/$ID"
        INFO=$(run_root "grep -E '^(id|version|versionCode)=' '$MOD/module.prop'; md5sum '$MOD/scripts/mu'; [ -f '$MOD/service.sh' ] && echo SERVICE=ok; [ -f '$MOD/LICENSE' ] && echo LICENSE=ok" | tr -d '\r')
        CHECK="ok"
        printf '%s\n' "$INFO" | grep -q "^id=$ID\$" || CHECK="id 不符"
        printf '%s\n' "$INFO" | grep -q "^version=$VER\$" || CHECK="version 不是 $VER"
        printf '%s\n' "$INFO" | grep -q "^versionCode=$CODE\$" || CHECK="versionCode 不是 $CODE"
        printf '%s\n' "$INFO" | grep -q "$LOCAL_MD5" || CHECK="mu md5 不一致"
        printf '%s\n' "$INFO" | grep -q '^SERVICE=ok$' || CHECK="缺少 service.sh"
        printf '%s\n' "$INFO" | grep -q '^LICENSE=ok$' || CHECK="缺少 LICENSE"
        if [ "$CHECK" != "ok" ]; then
            echo "[verify] 失败：$CHECK；设备实际：" >&2
            printf '%s\n' "$INFO" >&2
            exit 1
        fi
        echo "[verify] OK: $ID $VER ($CODE)"
        ;;
    *)
        echo "用法: sh tools/device_release.sh push|install|verify <zip> <remote-dir>" >&2
        exit 2
        ;;
esac
