#!/system/bin/sh
# Host 回归测试（Rust 版）：hook.sh 的 urls/trigger/update 分发、options.sh 联动 hook_ctl、
# hook_ctl 安装/卸载，同时覆盖 scripts/mu 与各兼容垫片。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$HERE")
T="$HERE/out/hooktest"
rm -rf "$T"
mkdir -p "$T/scripts" "$T/bin" "$T/mods/mu_a" "$T/mods/mu_b" "$T/mods/mu_c" "$T/empty"
HOST_BIN=${MU_BIN:-$ROOT/rust/target/release/mu}
[ -x "$HOST_BIN" ] || { echo "缺少宿主构建产物 $HOST_BIN；先 cargo build --release --manifest-path rust/Cargo.toml" >&2; exit 1; }
cp "$HOST_BIN" "$T/scripts/mu"
cp "$ROOT/scripts/hook.sh" "$ROOT/scripts/hook_ctl.sh" \
   "$ROOT/scripts/options.sh" "$ROOT/scripts/status.sh" "$T/scripts/"
chmod +x "$T/scripts/mu" "$T/scripts/"*.sh
export MU_ROOT="$T"
export MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" \
       MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock"
cat > "$T/bin/ksud" <<'EOF'
#!/bin/sh
exit 0
EOF
chmod +x "$T/bin/ksud"
export KSUD="$T/bin/ksud"

cat > "$T/mods/mu_a/module.prop" <<'EOF'
id=mu_a
updateJson=https://example.com/a/update.json
EOF
printf 'id=mu_b\r\nupdateJson=https://example.com/b/update.json\r\n' > "$T/mods/mu_b/module.prop"
cat > "$T/mods/mu_c/module.prop" <<'EOF'
id=mu_c
name=No Update
EOF

echo "== urls =="
U=$(MODULES_DIR="$T/mods" sh "$T/scripts/hook.sh" urls)
echo "$U"
[ "$U" = "$(printf 'https://example.com/a/update.json\nhttps://example.com/b/update.json')" ] || { echo FAIL urls; exit 1; }

echo "== trigger mode 0 =="
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=0" ] || { echo FAIL default opt; exit 1; }
OUT0=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT0"
[ "$OUT0" = "$(printf 'MU_HOOK\tSKIP')" ] || { echo FAIL trigger0; exit 1; }

echo "== trigger mode 1 =="
# 联动桩：记录 hook_ctl 调用（options set 在检测到 scripts/hook_ctl.sh 存在时经 sh 调用它）
cat > "$T/scripts/hook_ctl.sh" <<EOF
#!/bin/sh
echo "\$1" >> "$T/ctl.log"
EOF
chmod +x "$T/scripts/hook_ctl.sh"
rm -f "$T/ctl.log"
[ "$(sh "$T/scripts/options.sh" set 1)" = "OPT=1" ] || { echo FAIL set1; exit 1; }
[ "$(cat "$T/ctl.log")" = "install" ] || { echo "FAIL install hook: $(cat "$T/ctl.log")"; exit 1; }
OUT1=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT1"
echo "$OUT1" | head -1 | grep -q 'MU_HOOK	PROMPT' || { echo FAIL trigger1 marker; exit 1; }
echo "$OUT1" | grep -q 'BADGE	0' || { echo FAIL trigger1 check; exit 1; }
echo "$OUT1" | grep -q 'BEGIN	0	0	0	0	0' || { echo FAIL trigger1 check begin; exit 1; }
echo "$OUT1" | grep -q 'END' || { echo FAIL trigger1 check end; exit 1; }

echo "== mode 1 -> 2 no reinstall =="
rm -f "$T/ctl.log"
[ "$(sh "$T/scripts/options.sh" set 2)" = "OPT=2" ] || { echo FAIL set2; exit 1; }
[ ! -f "$T/ctl.log" ] || { echo "FAIL reinstall on 1->2: $(cat "$T/ctl.log")"; exit 1; }
OUT2=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT2"
echo "$OUT2" | head -1 | grep -q 'MU_HOOK	AUTO' || { echo FAIL trigger2 marker; exit 1; }
echo "$OUT2" | grep -q 'SCAN	0	0	0	0' || { echo FAIL trigger2 scan; exit 1; }
echo "$OUT2" | grep -q 'LOG	没有需要更新的模块。' || { echo FAIL trigger2 log; exit 1; }
echo "$OUT2" | grep -q 'DONE	0	0	0	0' || { echo FAIL trigger2 done; exit 1; }

echo "== hook.sh update =="
OUTU=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" update)
echo "$OUTU" | grep -q 'DONE	0	0	0	0' || { echo FAIL update; exit 1; }

echo "== mode 2 -> 0 uninstall =="
rm -f "$T/ctl.log"
[ "$(sh "$T/scripts/options.sh" set 0)" = "OPT=0" ] || { echo FAIL set0; exit 1; }
[ "$(cat "$T/ctl.log")" = "uninstall" ] || { echo "FAIL uninstall hook: $(cat "$T/ctl.log")"; exit 1; }

echo "== invalid mode rejected =="
if sh "$T/scripts/options.sh" set 3 >/dev/null 2>&1; then echo FAIL invalid; exit 1; fi

echo "== legacy mapping =="
printf 'prompt=1\nauto=0\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=1" ] || { echo FAIL legacy prompt; exit 1; }
printf 'prompt=1\nauto=1\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy auto; exit 1; }

echo "== hook_ctl with fake pm =="
rm -f "$T/options.conf" "$T/pm.log"
cat > "$T/bin/pm" <<'EOF'
#!/bin/sh
echo "$@" >> "$PM_LOG"
case "$1" in
    path) [ -f "$PM_STATE" ] && echo "package:/data/app/fake/base.apk" || exit 1 ;;
    install)
        [ -f "$MU_APK_TMP" ] || exit 3
        touch "$PM_STATE"; echo "Success"; exit 0 ;;
    uninstall) rm -f "$PM_STATE"; echo "Success"; exit 0 ;;
esac
EOF
chmod +x "$T/bin/pm"
cp "$ROOT/scripts/hook_ctl.sh" "$T/scripts/hook_ctl.sh"
chmod +x "$T/scripts/hook_ctl.sh"
mkdir -p "$T/hook"; : > "$T/hook/ModulesUpdaterHook.apk"
export PM_LOG="$T/pm.log" PM_STATE="$T/pm.state" MU_APK_TMP="$T/ModulesUpdaterHook.apk"
PATH="$T/bin:$PATH"
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=absent" ] || { echo FAIL status absent; exit 1; }
sh "$T/scripts/hook_ctl.sh" install
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=installed" ] || { echo FAIL status installed; exit 1; }
sh "$T/scripts/hook_ctl.sh" uninstall
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=absent" ] || { echo FAIL status uninstalled; exit 1; }
grep -q "^install -r $T/ModulesUpdaterHook.apk\$" "$T/pm.log" || { echo FAIL pm install log; exit 1; }
grep -q '^uninstall cn.analytical.modulesupdater.hook$' "$T/pm.log" || { echo FAIL pm uninstall log; exit 1; }
[ ! -f "$MU_APK_TMP" ] || { echo FAIL temp apk not removed; exit 1; }

echo "PASS hook tests"
