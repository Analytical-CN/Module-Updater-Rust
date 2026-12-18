#!/bin/sh
# Host 回归：四段式选项/独立 LSPosed Hook 开关/镜像模式在模块目录文件被重置后
# 仍能从 KernelSU module config 回读；热安装恢复缓存并同步小模块 APK；旧三段式自动迁移。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$HERE")
T="$HERE/out/persist"
rm -rf "$T"
mkdir -p "$T/scripts" "$T/bin" "$T/cfg"

HOST_BIN=${MU_BIN:-$ROOT/rust/target/release/mu}
[ -x "$HOST_BIN" ] || { echo "缺少宿主构建产物 $HOST_BIN；先 cargo build --release --manifest-path rust/Cargo.toml" >&2; exit 1; }
cp "$HOST_BIN" "$T/scripts/mu"
cp "$ROOT/scripts/options.sh" "$ROOT/scripts/mirrors.sh" "$ROOT/scripts/status.sh" \
   "$ROOT/hotinstall.sh" "$T/scripts/" 2>/dev/null || true
cp "$ROOT/hotinstall.sh" "$T/hotinstall.sh"
chmod +x "$T/scripts/mu" "$T/scripts/"*.sh

# 假 ksud：module config get/set key [value]
cat > "$T/bin/ksud" <<'K'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = config ]; then
    printf '%s|%s\n' "${KSU_MODULE:-}" "$3" >> "$KSUD_STATE/ksu_mod.log"
    case "$3" in
        get) [ -f "$KSUD_STATE/$4" ] && cat "$KSUD_STATE/$4" || exit 1 ;;
        set) printf '%s' "$5" > "$KSUD_STATE/$4"; exit 0 ;;
        delete) rm -f "$KSUD_STATE/$4"; exit 0 ;;
    esac
fi
exit 0
K
chmod +x "$T/bin/ksud"
export KSUD="$T/bin/ksud" KSUD_STATE="$T/cfg"
export MU_STATE="$T/state" MU_RESULT="$T/result"
unset MU_ROOT

S="$T/scripts"
echo "== default =="
[ "$(sh "$S/options.sh" get)" = "OPT=0" ] || { echo FAIL default opt; exit 1; }
[ "$(sh "$S/mirrors.sh" get)" = "auto" ] || { echo FAIL default mirror; exit 1; }
[ "$("$T/scripts/mu" lsp-hook get)" = "LSPHOOK=0" ] || { echo FAIL default lsp; exit 1; }

echo "== set option persists in ksud config =="
[ "$(sh "$S/options.sh" set 1)" = "OPT=1" ] || { echo FAIL set1; exit 1; }
[ "$(cat "$T/cfg/options_mode")" = "1" ] || { echo FAIL cfg set; exit 1; }
[ "$(cat "$T/cfg/options_schema")" = "2" ] || { echo FAIL cfg schema; exit 1; }
grep -q '^adaptive_module_hub|set$' "$T/cfg/ksu_mod.log" || { echo FAIL KSU_MODULE id; exit 1; }
if grep -qv '^adaptive_module_hub|' "$T/cfg/ksu_mod.log"; then echo FAIL legacy KSU_MODULE; exit 1; fi
[ "$(cat "$T/options.conf")" = "$(printf 'version=2\nmode=1')" ] || { echo FAIL file set; exit 1; }
rm -f "$T/options.conf"   # 模拟模块目录被热安装重置
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL fallback opt; exit 1; }
[ "$(sh "$S/options.sh" set 2)" = "OPT=2" ] || { echo FAIL set2; exit 1; }
rm -f "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL fallback opt 2; exit 1; }
[ "$(sh "$S/options.sh" set 3)" = "OPT=3" ] || { echo FAIL set3; exit 1; }
[ "$(cat "$T/cfg/options_mode")" = "3" ] || { echo FAIL cfg3; exit 1; }

echo "== status reads config fallback =="
OUT=$(sh "$S/status.sh")
echo "$OUT" | grep -q '^MODE=auto$' || { echo FAIL status mode; exit 1; }
echo "$OUT" | grep -q '^OPT=3$' || { echo FAIL status opt; exit 1; }
echo "$OUT" | grep -q '^LSPHOOK=0$' || { echo FAIL status lsp; exit 1; }

echo "== mirror mode persists =="
sh "$S/mirrors.sh" set gh-proxy
[ "$(cat "$T/cfg/mirror_mode")" = "gh-proxy" ] || { echo FAIL mirror cfg; exit 1; }
rm -f "$T/mirror.mode"
[ "$(sh "$S/mirrors.sh" get)" = "gh-proxy" ] || { echo FAIL mirror fallback; exit 1; }
OUT=$(sh "$S/status.sh")
echo "$OUT" | grep -q '^MODE=gh-proxy$' || { echo FAIL status mode fallback; exit 1; }
if sh "$S/mirrors.sh" set evil >/dev/null 2>&1; then echo FAIL invalid mirror; exit 1; fi

echo "== legacy three-stage file maps to four-stage (0->0,1->2,2->3) =="
printf 'prompt=1\nauto=0\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy prompt; exit 1; }
printf 'prompt=1\nauto=1\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=3" ] || { echo FAIL legacy auto; exit 1; }
printf 'mode=1\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy mode1; exit 1; }
printf 'version=2\nmode=1\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL new mode1; exit 1; }
rm -f "$T/options.conf"

echo "== legacy config fallback without local files =="
printf '1' > "$T/cfg/options_mode"
rm -f "$T/cfg/options_schema" "$T/options.conf"
printf 'gh-proxy' > "$T/cfg/mirror_mode"
rm -f "$T/mirror.mode"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy config fallback; exit 1; }
printf '2' > "$T/cfg/options_schema"
printf '1' > "$T/cfg/options_mode"
rm -f "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL new config fallback; exit 1; }
[ "$(sh "$S/mirrors.sh" get)" = "gh-proxy" ] || { echo FAIL config fallback mirror; exit 1; }

# 统一 hook_ctl 记录桩
cat > "$T/scripts/hook_ctl.sh" <<STUB
#!/bin/sh
echo "\$1" >> "$T/ctl.log"
exit 0
STUB
chmod +x "$T/scripts/hook_ctl.sh"

echo "== fresh install (no saved option) never installs hook =="
rm -f "$T/options.conf" "$T/lsp_hook" "$T/mirror.mode" "$T/ctl.log" "$T/state"
rm -f "$T/cfg/options_mode" "$T/cfg/options_schema" "$T/cfg/mirror_mode" "$T/cfg/lsp_hook"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "$(printf 'version=2\nmode=0')" ] || { echo FAIL fresh default opt; exit 1; }
[ "$(cat "$T/lsp_hook")" = "0" ] || { echo FAIL fresh lsp; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "uninstall" ] || { echo "FAIL fresh install must not install hook: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall restores cache and syncs hook by independent switch =="
rm -f "$T/options.conf" "$T/lsp_hook" "$T/mirror.mode" "$T/ctl.log"
printf '2' > "$T/cfg/options_mode"
printf '2' > "$T/cfg/options_schema"
printf 'gh-proxy' > "$T/cfg/mirror_mode"
printf '1' > "$T/cfg/lsp_hook"
printf '1' > "$T/cfg/no_interactive"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "$(printf 'version=2\nmode=2')" ] || { echo FAIL hot restore opt; exit 1; }
[ "$(cat "$T/mirror.mode")" = "gh-proxy" ] || { echo FAIL hot restore mirror; exit 1; }
[ "$(cat "$T/lsp_hook")" = "1" ] || { echo FAIL hot restore lsp; exit 1; }
[ "$(cat "$T/no_interactive")" = "1" ] || { echo FAIL hot restore no_interactive; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "install" ] || { echo "FAIL hot sync hook install: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall with lsp_hook=0 uninstalls even in auto mode =="
rm -f "$T/options.conf" "$T/lsp_hook" "$T/mirror.mode" "$T/ctl.log"
printf '3' > "$T/cfg/options_mode"
printf '2' > "$T/cfg/options_schema"
printf '0' > "$T/cfg/lsp_hook"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "$(printf 'version=2\nmode=3')" ] || { echo FAIL hot restore opt3; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "uninstall" ] || { echo "FAIL lsp_hook=0 should uninstall: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall migrates legacy three-stage config =="
# 旧版 mode=1(弹窗询问) -> 新 mode=2，且旧版开启自动更新时曾自动装 hook -> lsp_hook=1
rm -f "$T/options.conf" "$T/lsp_hook" "$T/mirror.mode" "$T/ctl.log"
rm -f "$T/cfg/options_schema" "$T/cfg/lsp_hook" "$T/cfg/options_mode"
printf '1' > "$T/cfg/options_mode"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "$(printf 'version=2\nmode=2')" ] || { echo "FAIL migrate opt: $(cat "$T/options.conf")"; exit 1; }
[ "$(cat "$T/cfg/options_mode")" = "2" ] || { echo FAIL migrate cfg; exit 1; }
[ "$(cat "$T/cfg/options_schema")" = "2" ] || { echo FAIL migrate schema; exit 1; }
[ "$(cat "$T/lsp_hook")" = "1" ] || { echo "FAIL migrate lsp: $(cat "$T/lsp_hook")"; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "install" ] || { echo "FAIL migrate hook install: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall auto migrates legacy id artifacts =="
M="$T/mig"; rm -rf "$M"
mkdir -p "$M/modules/adaptive_module_hub" "$M/modules/module_updater" "$M/ksu/bin" \
  "$M/ksu/module_configs/module_updater" "$M/ksu/module_configs/adaptive_module_hub" \
  "$M/ksu/hot_install_trash/module_updater.1" "$M/ksu/hot_install_trash/modules_updater.2" \
  "$M/ksu/hot_install_trash/adaptive_module_hub.3" "$M/cfg/module_updater" "$M/cfg/adaptive_module_hub"
printf 'id=module_updater\nversion=beta1001\nversionCode=1001\n' > "$M/modules/module_updater/module.prop"
printf 'version=2\nmode=3\n' > "$M/modules/module_updater/options.conf"
cp "$ROOT/module.prop" "$M/modules/adaptive_module_hub/module.prop"
cp "$ROOT/mirrors.conf" "$M/modules/adaptive_module_hub/mirrors.conf"
cat > "$M/ksu/bin/ksud" <<'MK'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = config ]; then
  d="$KSU_CFG_DIR/${KSU_MODULE:-}"
  mkdir -p "$d"
  case "$3" in
    get) [ -f "$d/$4" ] && cat "$d/$4"; exit 0 ;;
    set) printf '%s' "$5" > "$d/$4"; exit 0 ;;
    delete) rm -f "$d/$4"; exit 0 ;;
  esac
fi
exit 0
MK
chmod +x "$M/ksu/bin/ksud"
printf '3' > "$M/cfg/module_updater/options_mode"
printf '2' > "$M/cfg/module_updater/options_schema"
printf 'gh-proxy' > "$M/cfg/module_updater/mirror_mode"
printf '1' > "$M/cfg/module_updater/boot_check"
printf '1' > "$M/cfg/module_updater/lsp_hook"
env MU_ROOT="$M/modules/adaptive_module_hub" KSUD="$M/ksu/bin/ksud" KSU_CFG_DIR="$M/cfg" \
  MU_STATE="$M/state" MU_RESULT="$M/result" MU_STREAM="$M/stream" "$T/scripts/mu" hotinstall >/dev/null
[ ! -e "$M/modules/module_updater" ] || { echo FAIL legacy module dir kept; exit 1; }
[ ! -e "$M/ksu/module_configs/module_updater" ] || { echo FAIL legacy config dir kept; exit 1; }
[ ! -e "$M/ksu/hot_install_trash/module_updater.1" ] || { echo FAIL legacy trash1 kept; exit 1; }
[ ! -e "$M/ksu/hot_install_trash/modules_updater.2" ] || { echo FAIL legacy trash2 kept; exit 1; }
[ -d "$M/ksu/hot_install_trash/adaptive_module_hub.3" ] || { echo FAIL current trash removed; exit 1; }
[ "$(cat "$M/modules/adaptive_module_hub/options.conf")" = "$(printf 'version=2\nmode=3')" ] || { echo FAIL legacy opt not migrated; exit 1; }
[ "$(cat "$M/modules/adaptive_module_hub/mirror.mode")" = "gh-proxy" ] || { echo FAIL legacy mirror not migrated; exit 1; }
[ "$(cat "$M/modules/adaptive_module_hub/boot_check")" = "1" ] || { echo FAIL legacy boot_check not migrated; exit 1; }
[ "$(cat "$M/modules/adaptive_module_hub/lsp_hook")" = "1" ] || { echo FAIL legacy lsp_hook not migrated; exit 1; }
[ "$(cat "$M/cfg/adaptive_module_hub/options_mode")" = "3" ] || { echo FAIL legacy config not copied; exit 1; }

echo "PASS persist tests"
