#!/bin/sh
# Host 回归：用户设置（三段式选项、镜像模式）在模块目录文件被重置后
# 仍能从 KernelSU module config 回读；热安装脚本会恢复缓存并重装小模块。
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
   "$ROOT/scripts/hook_ctl.sh" "$T/scripts/"
chmod +x "$T/scripts/mu" "$T/scripts/"*.sh
cp "$ROOT/hotinstall.sh" "$T/hotinstall.sh"

# 假 ksud：module config get/set key [value]
cat > "$T/bin/ksud" <<'EOF'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = config ]; then
    case "$3" in
        get) [ -f "$KSUD_STATE/$4" ] && cat "$KSUD_STATE/$4" || exit 1 ;;
        set) printf '%s' "$5" > "$KSUD_STATE/$4"; exit 0 ;;
    esac
fi
exit 0
EOF
chmod +x "$T/bin/ksud"
export KSUD="$T/bin/ksud" KSUD_STATE="$T/cfg"
export MU_STATE="$T/state" MU_RESULT="$T/result"
unset MU_ROOT

S="$T/scripts"
echo "== default =="
[ "$(sh "$S/options.sh" get)" = "OPT=0" ] || { echo FAIL default opt; exit 1; }
[ "$(sh "$S/mirrors.sh" get)" = "auto" ] || { echo FAIL default mirror; exit 1; }

echo "== set option persists in ksud config =="
[ "$(sh "$S/options.sh" set 1)" = "OPT=1" ] || { echo FAIL set1; exit 1; }
[ "$(cat "$T/cfg/options_mode")" = "1" ] || { echo FAIL cfg set; exit 1; }
[ "$(cat "$T/options.conf")" = "mode=1" ] || { echo FAIL file set; exit 1; }
rm -f "$T/options.conf"   # 模拟模块目录被热安装重置
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL fallback opt; exit 1; }
[ "$(sh "$S/options.sh" set 2)" = "OPT=2" ] || { echo FAIL set2; exit 1; }
rm -f "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL fallback opt 2; exit 1; }
[ "$(cat "$T/cfg/options_mode")" = "2" ] || { echo FAIL cfg2; exit 1; }

echo "== status reads config fallback =="
OUT=$(sh "$S/status.sh")
echo "$OUT" | grep -q '^MODE=auto$' || { echo FAIL status mode; exit 1; }
echo "$OUT" | grep -q '^OPT=2$' || { echo FAIL status opt; exit 1; }

echo "== mirror mode persists =="
sh "$S/mirrors.sh" set gh-proxy
[ "$(cat "$T/cfg/mirror_mode")" = "gh-proxy" ] || { echo FAIL mirror cfg; exit 1; }
rm -f "$T/mirror.mode"
[ "$(sh "$S/mirrors.sh" get)" = "gh-proxy" ] || { echo FAIL mirror fallback; exit 1; }
OUT=$(sh "$S/status.sh")
echo "$OUT" | grep -q '^MODE=gh-proxy$' || { echo FAIL status mode fallback; exit 1; }
if sh "$S/mirrors.sh" set evil >/dev/null 2>&1; then echo FAIL invalid mirror; exit 1; fi

echo "== legacy prompt file still wins over stale config =="
printf 'prompt=1\nauto=0\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL legacy prompt; exit 1; }
printf 'prompt=1\nauto=1\n' > "$T/options.conf"
[ "$(sh "$S/options.sh" get)" = "OPT=2" ] || { echo FAIL legacy auto; exit 1; }
rm -f "$T/options.conf"

echo "== config fallback without local files =="
printf '1' > "$T/cfg/options_mode"
printf 'gh-proxy' > "$T/cfg/mirror_mode"
rm -f "$T/options.conf" "$T/mirror.mode"
[ "$(sh "$S/options.sh" get)" = "OPT=1" ] || { echo FAIL config fallback opt; exit 1; }
[ "$(sh "$S/mirrors.sh" get)" = "gh-proxy" ] || { echo FAIL config fallback mirror; exit 1; }

echo "== fresh install (no saved option) never installs hook =="
# 无 options.conf、无 module config：默认关闭，只执行 uninstall（无残留可卸也不安装）
rm -f "$T/options.conf" "$T/mirror.mode" "$T/ctl.log" "$T/state" "$T/pm.log" "$T/pm.state"
rm -f "$T/cfg/options_mode" "$T/cfg/mirror_mode"
cat > "$T/scripts/hook_ctl.sh" <<EOF
#!/bin/sh
echo "\$1" >> "$T/ctl.log"
exit 0
EOF
chmod +x "$T/scripts/hook_ctl.sh"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "mode=0" ] || { echo FAIL fresh default opt; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "uninstall" ] || { echo "FAIL fresh install must not install hook: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall restores cache and syncs hook APK =="
# options_mode=1, mirror_mode=gh-proxy；无本地文件；hook_ctl 用假 pm 记录
rm -f "$T/options.conf" "$T/mirror.mode" "$T/ctl.log" "$T/state" "$T/pm.log" "$T/pm.state"
printf '1' > "$T/cfg/options_mode"
printf 'gh-proxy' > "$T/cfg/mirror_mode"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "mode=1" ] || { echo FAIL hot restore opt; exit 1; }
[ "$(cat "$T/mirror.mode")" = "gh-proxy" ] || { echo FAIL hot restore mirror; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "install" ] || { echo "FAIL hot sync hook: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "== hotinstall with mode 0 removes leftover hook APK =="
rm -f "$T/ctl.log" "$T/options.conf" "$T/mirror.mode"
printf '0' > "$T/cfg/options_mode"
sh "$T/hotinstall.sh" >/dev/null
[ "$(cat "$T/options.conf")" = "mode=0" ] || { echo FAIL hot restore opt0; exit 1; }
[ "$(cat "$T/ctl.log" 2>/dev/null)" = "uninstall" ] || { echo "FAIL hot uninstall sync: $(cat "$T/ctl.log" 2>/dev/null)"; exit 1; }

echo "PASS persist tests"
