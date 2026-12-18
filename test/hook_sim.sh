#!/system/bin/sh
# Host 回归测试（Rust 版）：hook.sh 的 urls/trigger/update 分发、四段式 options、
# 独立 lsp-hook 开关（联动 hook_ctl 安装/卸载）、legacy 映射与旧配置迁移基础。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$HERE")
T="$HERE/out/hooktest"
rm -rf "$T"
mkdir -p "$T/scripts" "$T/bin" "$T/mods/mu_a" "$T/mods/mu_b" "$T/mods/mu_c" "$T/empty"
HOST_BIN=${MU_BIN:-$ROOT/rust/target/release/mu}
[ -x "$HOST_BIN" ] || { echo "缺少宿主构建产物 $HOST_BIN；先 cargo build --release --manifest-path rust/Cargo.toml" >&2; exit 1; }
cp "$HOST_BIN" "$T/scripts/mu"
cp "$ROOT/scripts/hook.sh" "$ROOT/scripts/options.sh" "$ROOT/scripts/status.sh" "$T/scripts/"
chmod +x "$T/scripts/mu" "$T/scripts/"*.sh
export MU_ROOT="$T"
export MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" \
       MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock"
cat > "$T/bin/ksud" <<'K'
#!/bin/sh
exit 0
K
chmod +x "$T/bin/ksud"
export KSUD="$T/bin/ksud"

cat > "$T/mods/mu_a/module.prop" <<'P'
id=mu_a
updateJson=https://example.com/a/update.json
P
printf 'id=mu_b\r\nupdateJson=https://example.com/b/update.json\r\n' > "$T/mods/mu_b/module.prop"
cat > "$T/mods/mu_c/module.prop" <<'P'
id=mu_c
name=No Update
P
# 主程序 module.prop：随包 Hook APK 版本号与 versionCode 同步
cat > "$T/module.prop" <<'P'
id=adaptive_module_hub
version=beta1001
versionCode=1001
P

echo "== urls =="
U=$(MODULES_DIR="$T/mods" sh "$T/scripts/hook.sh" urls)
echo "$U"
[ "$U" = "$(printf 'https://example.com/a/update.json\nhttps://example.com/b/update.json')" ] || { echo FAIL urls; exit 1; }

echo "== trigger mode 0 =="
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=0" ] || { echo FAIL default opt; exit 1; }
OUT0=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT0"
[ "$OUT0" = "$(printf 'MU_HOOK\tSKIP')" ] || { echo FAIL trigger0; exit 1; }

# 联动桩：记录 hook_ctl 调用
cat > "$T/scripts/hook_ctl.sh" <<STUB
#!/bin/sh
echo "\$1" >> "$T/ctl.log"
STUB
chmod +x "$T/scripts/hook_ctl.sh"
rm -f "$T/ctl.log"

echo "== mode set is decoupled from hook install =="
[ "$(sh "$T/scripts/options.sh" set 1)" = "OPT=1" ] || { echo FAIL set1; exit 1; }
[ ! -f "$T/ctl.log" ] || { echo "FAIL options set touched hook: $(cat "$T/ctl.log")"; exit 1; }

echo "== trigger mode 1 (仅检查) =="
OUT1=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT1"
echo "$OUT1" | head -1 | grep -q 'MU_HOOK	CHECK' || { echo FAIL trigger1 marker; exit 1; }
echo "$OUT1" | grep -q 'BADGE	0' || { echo FAIL trigger1 check; exit 1; }
echo "$OUT1" | grep -q 'BEGIN	0	0	0	0	0' || { echo FAIL trigger1 check begin; exit 1; }
echo "$OUT1" | grep -q 'END' || { echo FAIL trigger1 check end; exit 1; }

echo "== trigger mode 2 (弹窗询问) =="
[ "$(sh "$T/scripts/options.sh" set 2)" = "OPT=2" ] || { echo FAIL set2; exit 1; }
OUT2=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT2"
echo "$OUT2" | head -1 | grep -q 'MU_HOOK	PROMPT' || { echo FAIL trigger2 marker; exit 1; }
echo "$OUT2" | grep -q 'BEGIN	0	0	0	0	0' || { echo FAIL trigger2 check; exit 1; }

echo "== trigger mode 3 (自动安装) =="
[ "$(sh "$T/scripts/options.sh" set 3)" = "OPT=3" ] || { echo FAIL set3; exit 1; }
OUT3=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" trigger)
echo "$OUT3"
echo "$OUT3" | head -1 | grep -q 'MU_HOOK	AUTO' || { echo FAIL trigger3 marker; exit 1; }
echo "$OUT3" | grep -q 'SCAN	0	0	0	0' || { echo FAIL trigger3 scan; exit 1; }
echo "$OUT3" | grep -q 'LOG	没有需要更新的模块。' || { echo FAIL trigger3 log; exit 1; }
echo "$OUT3" | grep -q 'DONE	0	0	0	0' || { echo FAIL trigger3 done; exit 1; }

echo "== hook.sh update =="
OUTU=$(MODULES_DIR="$T/empty" sh "$T/scripts/hook.sh" update)
echo "$OUTU" | grep -q 'DONE	0	0	0	0' || { echo FAIL update; exit 1; }

echo "== independent lsp-hook switch =="
rm -f "$T/ctl.log" "$T/lsp_hook"
[ "$("$T/scripts/mu" lsp-hook get)" = "LSPHOOK=0" ] || { echo FAIL lsp default; exit 1; }
[ "$("$T/scripts/mu" lsp-hook set 1)" = "LSPHOOK=1" ] || { echo FAIL lsp set1; exit 1; }
[ "$(cat "$T/ctl.log")" = "install" ] || { echo "FAIL lsp install hook: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }
[ "$(cat "$T/lsp_hook")" = "1" ] || { echo FAIL lsp file; exit 1; }
sh "$T/scripts/status.sh" | grep -q '^LSPHOOK=1$' || { echo FAIL status lsp; exit 1; }
rm -f "$T/ctl.log"
[ "$("$T/scripts/mu" lsp-hook set 0)" = "LSPHOOK=0" ] || { echo FAIL lsp set0; exit 1; }
[ "$(cat "$T/ctl.log")" = "uninstall" ] || { echo "FAIL lsp uninstall hook: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }
if "$T/scripts/mu" lsp-hook set 2 >/dev/null 2>&1; then echo FAIL invalid lsp; exit 1; fi

echo "== no-interactive switch ==="
[ "$("$T/scripts/mu" no-interactive get)" = "NOINTERACTIVE=0" ] || { echo FAIL noinput default; exit 1; }
[ "$("$T/scripts/mu" no-interactive set 1)" = "NOINTERACTIVE=1" ] || { echo FAIL noinput set1; exit 1; }
[ "$(cat "$T/no_interactive")" = "1" ] || { echo FAIL noinput file; exit 1; }
sh "$T/scripts/status.sh" | grep -q '^NOINTERACTIVE=1$' || { echo FAIL status noinput; exit 1; }
if "$T/scripts/mu" no-interactive set 2 >/dev/null 2>&1; then echo FAIL invalid noinput; exit 1; fi
rm -f "$T/no_interactive"

echo "== invalid mode rejected =="
if sh "$T/scripts/options.sh" set 4 >/dev/null 2>&1; then echo FAIL invalid; exit 1; fi

echo "== legacy mapping =="
printf 'prompt=1\nauto=0\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy prompt; exit 1; }
printf 'prompt=1\nauto=1\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=3" ] || { echo FAIL legacy auto; exit 1; }
printf 'mode=1\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy mode1; exit 1; }
printf 'version=2\nmode=1\n' > "$T/options.conf"
[ "$(sh "$T/scripts/options.sh" get)" = "OPT=1" ] || { echo FAIL new mode1; exit 1; }

echo "== hook_ctl with fake pm =="
rm -f "$T/options.conf" "$T/pm.log"
cp "$ROOT/scripts/hook_ctl.sh" "$T/scripts/hook_ctl.sh"
chmod +x "$T/scripts/hook_ctl.sh"
cat > "$T/bin/pm" <<'PM'
#!/bin/sh
echo "$@" >> "$PM_LOG"
case "$1" in
    path) [ -f "$PM_STATE" ] && echo "package:/data/app/fake/base.apk" || exit 1 ;;
    install)
        [ -f "$MU_APK_TMP" ] || exit 3
        vc=$(sed -n 's/^versionCode=//p' "$MU_ROOT/module.prop" 2>/dev/null | head -1)
        printf '%s' "${vc:-0}" > "$PM_STATE"; echo "Success"; exit 0 ;;
    uninstall) rm -f "$PM_STATE"; echo "Success"; exit 0 ;;
esac
PM
chmod +x "$T/bin/pm"
cat > "$T/bin/dumpsys" <<'DS'
#!/bin/sh
if [ "$1" = package ] && [ -f "$PM_STATE" ]; then
    printf 'Packages:\n  Package [%s]:\n    versionCode=%s minSdk=26 targetSdk=34\n' "$2" "$(cat "$PM_STATE")"
    exit 0
fi
exit 1
DS
chmod +x "$T/bin/dumpsys"
mkdir -p "$T/hook"; : > "$T/hook/ModuleUpdaterHook.apk"
export PM_LOG="$T/pm.log" PM_STATE="$T/pm.state" MU_APK_TMP="$T/ModuleUpdaterHook.apk"
PATH="$T/bin:$PATH"
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=absent" ] || { echo FAIL status absent; exit 1; }
sh "$T/scripts/hook_ctl.sh" install
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=installed" ] || { echo FAIL status installed; exit 1; }
[ "$(grep -c '^install' "$T/pm.log")" = "1" ] || { echo FAIL first install count; exit 1; }
# 已安装且 versionCode 一致：再次 install 必须跳过 pm install
sh "$T/scripts/hook_ctl.sh" install
[ "$(grep -c '^install' "$T/pm.log")" = "1" ] || { echo "FAIL same version reinstalled: $(cat "$T/pm.log")"; exit 1; }
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=installed" ] || { echo FAIL status after skip; exit 1; }
# 版本号变化：允许覆盖安装
sed -i 's/^versionCode=.*/versionCode=1002/' "$T/module.prop"
sh "$T/scripts/hook_ctl.sh" install
[ "$(grep -c '^install' "$T/pm.log")" = "2" ] || { echo "FAIL version bump did not reinstall: $(cat "$T/pm.log")"; exit 1; }
[ "$(cat "$PM_STATE")" = "1002" ] || { echo "FAIL installed version not updated: $(cat "$PM_STATE")"; exit 1; }
sh "$T/scripts/hook_ctl.sh" uninstall
[ "$(sh "$T/scripts/hook_ctl.sh" status)" = "HOOK=absent" ] || { echo FAIL status uninstalled; exit 1; }
grep -q "^install -r $T/ModuleUpdaterHook.apk\$" "$T/pm.log" || { echo FAIL pm install log; exit 1; }
grep -q '^uninstall cn.analytical.modulesupdater.hook$' "$T/pm.log" || { echo FAIL pm uninstall log; exit 1; }
[ ! -f "$MU_APK_TMP" ] || { echo FAIL temp apk not removed; exit 1; }

echo "PASS hook tests"
