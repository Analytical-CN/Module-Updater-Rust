#!/bin/sh
# 真机只读冒烟（不写入设备、不触碰界面）：核对已热安装版本/文件哈希、待重启状态、
# 仓库列表可读性与临时文件残留。用法: sh test/smoke_device.sh
set -e
. "$(dirname "$0")/../tools/_common.sh"
if ! "$ADB" devices 2>/dev/null | tail -n +2 | awk '$2=="device"{print $1}' | grep -q .; then
    "$ADB" connect 100.115.103.14:5354 >/dev/null 2>&1 || true
fi
require_device
A="$ADB -s $MU_DEVICE"
MOD="/data/adb/modules/$(module_id)"
run() { $A shell "$1" 2>&1 | tr -d '\r'; }

fail() { echo "SMOKE FAIL: $1" >&2; exit 1; }

# 1) 版本一致
PROP=$(run "cat $MOD/module.prop")
DV=$(printf '%s\n' "$PROP" | sed -n 's/^version=//p' | head -n 1)
DC=$(printf '%s\n' "$PROP" | sed -n 's/^versionCode=//p' | head -n 1)
[ "$DV" = "$(module_version)" ] || fail "version 不一致：设备=$DV 本地=$(module_version)"
[ "$DC" = "$(module_code)" ] || fail "versionCode 不一致：设备=$DC 本地=$(module_code)"
echo "version=$DV versionCode=$DC OK"

# 2) 二进制/页面哈希与本地构建一致
if [ -f "$ROOT_DIR/rust/target/aarch64-linux-android/release/mu" ]; then
    LM=$(md5sum "$ROOT_DIR/rust/target/aarch64-linux-android/release/mu" | awk '{print $1}')
    DM=$(run "md5sum $MOD/scripts/mu" | awk '{print $1}')
    [ "$LM" = "$DM" ] || fail "scripts/mu md5 不一致：设备=$DM 本地=$LM"
    echo "mu md5=$DM OK"
fi
LH=$(md5sum "$ROOT_DIR/webroot/index.html" | awk '{print $1}')
DH=$(run "md5sum $MOD/webroot/index.html" | awk '{print $1}')
[ "$LH" = "$DH" ] || fail "webroot/index.html md5 不一致：设备=$DH 本地=$LH"
echo "index.html md5=$DH OK"

# 3) 热安装开发标记（允许不存在：正式包）
DB=$(run "cat $MOD/dev_build 2>/dev/null" | head -n 1)
echo "dev_build=${DB:-<无>}"

# 4) 待重启摘要（只记录）
RI=$(run "$MOD/scripts/mu reboot-info")
echo "$RI" | grep -q '^PENDING=' || fail "reboot-info 输出异常：$RI"
echo "reboot-info: $(printf '%s' "$RI" | tr '\n' ' ')"

# 5) 仓库列表可读（列表本身零网络）
RL=$(run "$MOD/scripts/mu repo list")
RN=$(printf '%s\n' "$RL" | grep -c . || true)
[ "$RN" -gt 0 ] || fail "repo list 无输出"
LOC=$(printf '%s\n' "$RL" | awk -F'\t' '$13=="local"' | wc -l | tr -d ' ')
echo "repo rows=$RN local=$LOC"

# 6) 临时文件残留（探针响应/清单刷新临时文件应为空）
LEFT=$(run "ls /data/local/tmp/module-updater.repo-zips.* 2>/dev/null | grep -E '\\.(manifest|ghdl|gh)\\.' || true")
[ -z "$LEFT" ] || fail "临时文件残留：$LEFT"
echo "temp residue: none"
echo "SMOKE PASS"
