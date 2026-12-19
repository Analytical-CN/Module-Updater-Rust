#!/bin/sh
# 本模块自更新回归：module.prop 声明 updateJson 后，重新扫描包含自身并允许更新，
# 但 SELF 状态从列表分离（status 的 SELF 段 / check 与 update 的 SELF 行），列表 MOD 不显示自身。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/selfupdate"; rm -rf "$T"; mkdir -p "$T/root" "$T/modules/adaptive_module_hub" "$T/modules/mod_a" "$T/bin" "$T/tmp"
cp "$WS/module.prop" "$T/root/module.prop"
cp "$WS/mirrors.conf" "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cp "$WS/module.prop" "$T/modules/adaptive_module_hub/module.prop"
printf 'id=mod_a\nname=ModA\nversion=1.0\nversionCode=10\nupdateJson=https://raw.githubusercontent.com/test/mod_a/update.json\n' > "$T/modules/mod_a/module.prop"

python3 - "$T" <<'PYZ'
import os, sys, zipfile
d = sys.argv[1]
for mid, ver, code in [("adaptive_module_hub", "beta9999", 9999), ("mod_a", "2.0", 20)]:
    with zipfile.ZipFile(os.path.join(d, mid + ".zip"), "w") as z:
        z.writestr("module.prop", f"id={mid}\nname={mid}\nversion={ver}\nversionCode={code}\n")
PYZ
export T_FIX="$T" MU_RETRY_DELAY_MS=50 MU_DL_RETRY_DELAY_MS=50
cat > "$T/bin/curl" <<'CURL'
#!/bin/sh
out=''; url=''; hasw=0
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -w) hasw=1; shift 2;; -m|-r|--connect-timeout|--speed-limit|--speed-time) shift 2;; -4|-fLsS|-sS|-L|-I|-f) shift;; *) url=$1; shift;; esac
done
case "$url" in
  *Module-Updater-Rust/main/update.json*)
    printf '{"version":"beta9999","versionCode":9999,"zipUrl":"https://raw.githubusercontent.com/Analytical-CN/Module-Updater-Rust/main/self.zip"}' > "$out" ;;
  *mod_a.zip*) cp "$T_FIX/mod_a.zip" "$out" ;;
  *self.zip*) cp "$T_FIX/adaptive_module_hub.zip" "$out" ;;
  *mod_a*) printf '{"version":"2.0","versionCode":20,"zipUrl":"https://raw.githubusercontent.com/test/mod_a.zip"}' > "$out" ;;
  *) printf '{"version":"0","versionCode":0}' > "$out" ;;
esac
[ "$hasw" = 1 ] && printf '200 0.010000\n'
exit 0
CURL
cat > "$T/bin/ksud" <<'KSUD'
#!/bin/sh
printf '%s\n' "$*" >> "$KSU_LOG"
echo "installed $*"
exit 0
KSUD
chmod +x "$T/bin/curl" "$T/bin/ksud"

export MODULES_DIR="$T/modules" MU_ROOT="$T/root" KSUD="$T/bin/ksud" CURL="$T/bin/curl" KSU_LOG="$T/ksud.log" \
  MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/tmp/state" MU_RESULT="$T/tmp/result" MU_STREAM="$T/tmp/stream" \
  MU_LOCK_DIR="$T/tmp/lock" MU_CHANGELOG="$T/tmp/changelog"

# update.json 与本模块 module.prop 版本同步
python3 - "$WS" <<'PY'
import json, re, sys
ws = sys.argv[1]
prop = open(ws + "/module.prop", encoding="utf-8").read()
ver = re.search(r"^version=(.+)$", prop, re.M).group(1).strip()
code = re.search(r"^versionCode=(.+)$", prop, re.M).group(1).strip()
j = json.load(open(ws + "/update.json", encoding="utf-8"))
assert j["version"] == ver and str(j["versionCode"]) == code, (j, ver, code)
assert ver in j["zipUrl"] and j["changelog"], j
assert "updateJson=" in prop
PY

"$BIN" check > "$T/check.out" 2> "$T/check.err"
grep -q "^SELF	adaptive_module_hub	Module Updater	.*	update$" "$T/check.out" || { echo "FAIL check SELF: $(cat "$T/check.out")"; exit 1; }
grep -q "^MOD	adaptive_module_hub" "$T/check.out" && { echo "FAIL check leaked self MOD"; exit 1; }
grep -q "^MOD	mod_a	ModA" "$T/check.out" || { echo "FAIL check missing mod_a"; exit 1; }
grep -q "^adaptive_module_hub" "$T/tmp/stream" && { echo "FAIL stream leaked self"; exit 1; }

"$BIN" status > "$T/status.out" 2>&1
awk 'BEGIN{sec=""} /^SELF$/{sec="self";next} /^MODS$/{sec="mods";next} /^CHANGELOG$/{sec="chg";next} sec=="self" && /^adaptive_module_hub\t/{found=1} sec=="mods" && /^adaptive_module_hub\t/{bad=1} END{exit !(found && !bad)}' "$T/status.out" || { echo "FAIL status SELF section: $(cat "$T/status.out")"; exit 1; }

"$BIN" update > "$T/update.out" 2> "$T/update.err"
grep -q "^SELF	adaptive_module_hub	Module Updater" "$T/update.out" || { echo "FAIL update SELF"; cat "$T/update.out"; exit 1; }
grep -q "^MOD	adaptive_module_hub" "$T/update.out" && { echo "FAIL update leaked self MOD"; exit 1; }
grep -q "^INSTALL	adaptive_module_hub	OK" "$T/update.out" || { echo "FAIL self not installed"; cat "$T/update.out"; exit 1; }
grep -q "module install .*z.adaptive_module_hub" "$T/ksud.log" || { echo "FAIL ksud self install: $(cat "$T/ksud.log")"; exit 1; }
echo "PASS self update test"
