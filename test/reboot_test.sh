#!/bin/sh
# 重启判定与执行回归（Host）：越狱/晚加载模式→软重启(ksud soft-reboot)，普通模式→硬重启(svc power reboot)，
# 无法识别→保守软重启；待重启模块计数（modules_update/<id>/module.prop 有效）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/reboottest"; rm -rf "$T"
mkdir -p "$T/modules/mod_a" "$T/modules_update/mod_ok" "$T/modules_update/bad" "$T/bin" "$T/root"
printf 'id=mod_a\nname=ModA\nversion=1.0\nversionCode=1\n' > "$T/modules/mod_a/module.prop"
printf 'id=mod_ok\nname=Ok\nversion=2.0\nversionCode=2\n' > "$T/modules_update/mod_ok/module.prop"
printf 'id=other\nname=Bad\nversion=3.0\nversionCode=3\n' > "$T/modules_update/bad/module.prop"

cat > "$T/ksud" <<'KSUD'
#!/bin/sh
if [ "$1" = "debug" ] && [ "$2" = "info" ]; then
  [ "${FAKE_INFO_FAIL:-0}" = "1" ] && exit 2
  echo "version: 41001"
  echo "flags: 0x0"
  echo "late_load: ${FAKE_LATE:-false}"
  echo "runtime_mode: ${FAKE_RUNTIME:-built-in}"
  exit 0
fi
if [ "$1" = "soft-reboot" ]; then
  echo "ksud soft-reboot" >> "$REBOOT_LOG"
  exit 0
fi
exit 0
KSUD
cat > "$T/bin/svc" <<'SVC'
#!/bin/sh
echo "svc $*" >> "$REBOOT_LOG"
exit 0
SVC
chmod +x "$T/ksud" "$T/bin/svc"
export MU_ROOT="$T/root" KSUD="$T/ksud" MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" \
  MU_STATE="$T/state" MU_RESULT="$T/result" MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock" \
  PATH="$T/bin:$PATH" REBOOT_LOG="$T/reboot.log"

echo "== reboot-info: 普通模式 → 硬重启，待重启计数只算有效暂存"
OUT=$(FAKE_LATE=false "$BIN" reboot-info)
printf '%s\n' "$OUT" | grep -q '^REBOOT=hard$' || { echo "FAIL hard info: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^DETECTED=1$' || { echo "FAIL hard detected: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^PENDING=1$' || { echo "FAIL pending count: $OUT"; exit 1; }
# 同版本热安装残留：modules_update 与已装版本/versionCode 相同，不算待重启
mkdir -p "$T/modules/mod_same" "$T/modules_update/mod_same"
printf 'id=mod_same\nname=Same\nversion=2.0\nversionCode=2\n' > "$T/modules/mod_same/module.prop"
printf 'id=mod_same\nname=Same\nversion=2.0\nversionCode=2\n' > "$T/modules_update/mod_same/module.prop"
OUT=$(FAKE_LATE=false "$BIN" reboot-info)
printf '%s\n' "$OUT" | grep -q '^PENDING=1$' || { echo "FAIL same-version hot residue counted as pending: $OUT"; exit 1; }
rm -rf "$T/modules/mod_same" "$T/modules_update/mod_same"

echo "== reboot-info: 越狱/晚加载模式 → 软重启"
OUT=$(FAKE_LATE=true "$BIN" reboot-info)
printf '%s\n' "$OUT" | grep -q '^REBOOT=soft$' || { echo "FAIL soft info: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^DETECTED=1$' || { echo "FAIL soft detected: $OUT"; exit 1; }

echo "== reboot-info: 旧版 ksud 无 debug info → 保守软重启"
OUT=$(FAKE_INFO_FAIL=1 "$BIN" reboot-info)
printf '%s\n' "$OUT" | grep -q '^REBOOT=soft$' || { echo "FAIL fallback mode: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^DETECTED=0$' || { echo "FAIL fallback detected: $OUT"; exit 1; }

echo "== reboot auto: 越狱模式调用 ksud soft-reboot"
: > "$REBOOT_LOG"
OUT=$(FAKE_LATE=true "$BIN" reboot auto)
printf '%s\n' "$OUT" | grep -q '^REBOOT=soft$' || { echo "FAIL auto soft: $OUT"; exit 1; }
grep -q '^ksud soft-reboot$' "$REBOOT_LOG" || { echo "FAIL soft-reboot not called: $(cat "$REBOOT_LOG")"; exit 1; }
! grep -q '^svc ' "$REBOOT_LOG" || { echo "FAIL soft mode called svc"; exit 1; }

echo "== reboot auto: 普通模式调用 svc power reboot"
: > "$REBOOT_LOG"
OUT=$(FAKE_LATE=false "$BIN" reboot auto)
printf '%s\n' "$OUT" | grep -q '^REBOOT=hard$' || { echo "FAIL auto hard: $OUT"; exit 1; }
grep -q '^svc power reboot$' "$REBOOT_LOG" || { echo "FAIL svc not called: $(cat "$REBOOT_LOG")"; exit 1; }
! grep -q '^ksud soft-reboot$' "$REBOOT_LOG" || { echo "FAIL hard mode called soft"; exit 1; }

echo "== reboot explicit soft/hard 覆盖自动判定"
: > "$REBOOT_LOG"
FAKE_LATE=false "$BIN" reboot soft >/dev/null
grep -q '^ksud soft-reboot$' "$REBOOT_LOG" || { echo "FAIL explicit soft"; exit 1; }
: > "$REBOOT_LOG"
FAKE_LATE=true "$BIN" reboot hard >/dev/null
grep -q '^svc power reboot$' "$REBOOT_LOG" || { echo "FAIL explicit hard"; exit 1; }

echo "== reboot invalid arg rejected"
if "$BIN" reboot bogus >/dev/null 2>&1; then echo "FAIL invalid reboot arg"; exit 1; fi

echo "== pending=0 when no staged"
rm -rf "$T/modules_update/mod_ok" "$T/modules_update/bad"
OUT=$(FAKE_LATE=false "$BIN" reboot-info)
printf '%s\n' "$OUT" | grep -q '^PENDING=0$' || { echo "FAIL pending zero: $OUT"; exit 1; }

echo "PASS reboot test"
