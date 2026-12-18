#!/bin/sh
# 支持开发累计计数回归（Host）：每 10 个成功安装/更新触发一次 pending；ack 清 pending；
# 未点不再提示则下轮 10 个再触发；optout 后清零并永久停止计数；状态同步写文件与 module config。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/supporttest"; rm -rf "$T"
mkdir -p "$T/root" "$T/bin" "$T/cfg"
cat > "$T/bin/ksud" <<'K'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = config ]; then
  case "$3" in
    get) [ -f "$KSUD_CFG/$4" ] && cat "$KSUD_CFG/$4"; exit 0 ;;
    set) printf '%s' "$5" > "$KSUD_CFG/$4"; exit 0 ;;
    delete) rm -f "$KSUD_CFG/$4"; exit 0 ;;
  esac
fi
exit 0
K
chmod +x "$T/bin/ksud"
export MU_ROOT="$T/root" KSUD="$T/bin/ksud" KSUD_CFG="$T/cfg" \
  MU_STATE="$T/state" MU_RESULT="$T/result" MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock"

echo "== default"
OUT=$("$BIN" support get)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_COUNT=0$' || { echo "FAIL default count: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=0$' || { echo "FAIL default pending: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_OPTOUT=0$' || { echo "FAIL default optout: $OUT"; exit 1; }

echo "== 9 no prompt, 10th triggers pending"
OUT=$("$BIN" support add 9)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_COUNT=9$' || { echo "FAIL add9 count: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=0$' || { echo "FAIL add9 pending: $OUT"; exit 1; }
OUT=$("$BIN" support add 1)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_COUNT=0$' || { echo "FAIL add10 count reset: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=1$' || { echo "FAIL add10 pending: $OUT"; exit 1; }
[ "$(cat "$T/root/support.conf")" = "$(printf 'count=0\npending=1\noptout=0')" ] || { echo "FAIL support.conf: $(cat "$T/root/support.conf")"; exit 1; }
[ "$(cat "$T/cfg/support_pending")" = "1" ] && [ "$(cat "$T/cfg/support_count")" = "0" ] || { echo FAIL config sync; exit 1; }

echo "== fallback to module config when support.conf missing (热安装后)"
rm -f "$T/root/support.conf"
OUT=$("$BIN" support get)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=1$' || { echo "FAIL config fallback: $OUT"; exit 1; }

echo "== ack clears pending; next 10 triggers again"
OUT=$("$BIN" support ack)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=0$' || { echo "FAIL ack: $OUT"; exit 1; }
OUT=$("$BIN" support add 10)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=1$' || { echo "FAIL next round pending: $OUT"; exit 1; }

echo "== optout stops future counting and resets"
OUT=$("$BIN" support optout)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_OPTOUT=1$' || { echo "FAIL optout: $OUT"; exit 1; }
OUT=$("$BIN" support add 25)
printf '%s\n' "$OUT" | grep -q '^SUPPORT_COUNT=0$' || { echo "FAIL optout count: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_PENDING=0$' || { echo "FAIL optout pending: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^SUPPORT_OPTOUT=1$' || { echo "FAIL optout persist: $OUT"; exit 1; }
[ "$(cat "$T/cfg/support_optout")" = "1" ] || { echo FAIL optout config; exit 1; }

echo "== status includes support fields"
STATUS_OUT=$(KSUD="$T/bin/ksud" KSUD_CFG="$T/cfg" MODULES_DIR="$T/mods" MU_ROOT="$T/root" "$BIN" status)
printf '%s\n' "$STATUS_OUT" | grep -q '^SUPPORT_OPTOUT=1$' || { echo "FAIL status support: $STATUS_OUT"; exit 1; }

echo "PASS support test"
