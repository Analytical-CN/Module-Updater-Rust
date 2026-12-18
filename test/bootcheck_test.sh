#!/bin/sh
# 开机检查：关闭零动作 / 在线只 check 不装 / 离线静默不写状态 / 配置读写与热装复原。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/boottest"; rm -rf "$T"; mkdir -p "$T/root" "$T/mods" "$T/tmp"
cp "$WS/module.prop" "$T/root/module.prop"
cp "$WS/mirrors.conf" "$T/root/mirrors.conf"
cat > "$T/ksud" <<'KS'
#!/bin/sh
echo "ksud:$*" >> "$KS_LOG"
if [ "$1" = module ] && [ "$2" = config ]; then
  mkdir -p "$KS_CFG"
  case "$3" in
    set) printf '%s' "$5" > "$KS_CFG/$4" ;;
    get) [ -f "$KS_CFG/$4" ] && cat "$KS_CFG/$4" ;;
  esac
fi
exit 0
KS
chmod +x "$T/ksud"
printf '#!/bin/sh\nexit 0\n' > "$T/curl_ok"; chmod +x "$T/curl_ok"
printf '#!/bin/sh\nexit 7\n' > "$T/curl_bad"; chmod +x "$T/curl_bad"
export MU_ROOT="$T/root" MODULES_DIR="$T/mods" MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" \
  MU_RESULT="$T/result" MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock" KSUD="$T/ksud" \
  MU_BOOTCOMPLETED_FILE="$T/boot" KS_LOG="$T/ksud.log" KS_CFG="$T/cfg" MU_BOOT_WAIT_SECS=1 MU_NET_WAIT_SECS=1 MU_SKIP_BOOT_WAIT=1
echo 1 > "$T/boot"

# 默认关闭：零动作
"$BIN" bootcheck-run
[ ! -e "$T/state" ] || { echo FAIL off wrote state; exit 1; }

# 开启 + 在线：只检测（即便 mode=2 也不调 install），写 state
"$BIN" bootcheck set 1
[ "$("$BIN" bootcheck get)" = "BOOTCHECK=1" ]
printf 'mode=2\n' > "$T/root/options.conf"
CURL="$T/curl_ok" "$BIN" bootcheck-run
[ -f "$T/state" ] || { echo FAIL online no state; exit 1; }
grep -q '^phase=done$' "$T/state"
if [ -f "$T/ksud.log" ] && grep -q 'install' "$T/ksud.log"; then echo "FAIL boot installed"; exit 1; fi

# 开启 + 离线：静默，不写 state/desc
rm -f "$T/state" "$T/result" "$T/stream"
CURL="$T/curl_bad" "$BIN" bootcheck-run
[ ! -e "$T/state" ] || { echo FAIL offline wrote state; exit 1; }
[ ! -e "$T/result" ] || { echo FAIL offline wrote result; exit 1; }

# hotinstall 回读 boot_check
rm -f "$T/root/boot_check"
printf '#!/bin/sh\necho "OPT=0"\n' > "$T/fake_options"
# 用真实热装逻辑：无 hook_ctl 时只恢复配置
( . /dev/null; "$BIN" hotinstall >/dev/null )
[ "$(cat "$T/root/boot_check" 2>/dev/null)" = "1" ] || { echo "FAIL hotinstall restore boot_check"; exit 1; }
"$BIN" bootcheck set 0
[ "$("$BIN" bootcheck get)" = "BOOTCHECK=0" ]
echo "PASS bootcheck test"
