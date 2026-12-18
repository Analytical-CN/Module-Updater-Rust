#!/bin/sh
# 无交互安装仅静默生效：mu update（静默）隐藏 getevent；spawn update manual（界面）保留 getevent。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/intermode"; rm -rf "$T"
mkdir -p "$T/modules/mod_a" "$T/modules_update" "$T/root" "$T/tmp" "$T/fakebin"
printf 'id=mod_a\nname=ModA\nversion=1.0\nversionCode=1\nupdateJson=https://raw.githubusercontent.com/test/mod_a/update.json\n' > "$T/modules/mod_a/module.prop"
cp "$WS/module.prop" "$T/root/module.prop"
cp "$WS/mirrors.conf" "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
printf '1\n' > "$T/root/no_interactive"
printf '#!/bin/sh\nexit 1\n' > "$T/fakebin/getevent"; chmod +x "$T/fakebin/getevent"
python3 - "$T/inter.zip" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("module.prop", "id=mod_a\nname=ModA\nversion=2.0\nversionCode=20\n")
    z.writestr("install.sh", "#!/system/bin/sh\ngetevent -qlc 1\n")
PY
cat > "$T/curl" <<'CURL'
#!/bin/sh
out=''; url=''; w=''
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w) w=$2; shift 2 ;;
    -m) shift 2 ;;
    -fLsS|-sS|-L|-I) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
case "$url" in
  *update.json) printf '{"version":"2.0","versionCode":20,"zipUrl":"https://raw.githubusercontent.com/test/mod_a.zip"}' > "$out" ;;
  *mod_a.zip) cp "$INTER_ZIP" "$out" ;;
  *) : ;;
esac
[ -n "$w" ] && printf '200 0.010000\n'
exit 0
CURL
chmod +x "$T/curl"
cat > "$T/ksud" <<'KSUD'
#!/bin/sh
if [ "$1" = "module" ] && [ "$2" = "config" ]; then exit 0; fi
if [ "$1" = "module" ] && [ "$2" = "install" ]; then
  if command -v getevent >/dev/null 2>&1; then echo HAS_GETEVENT >> "$KS_SEEN"; else echo NO_GETEVENT >> "$KS_SEEN"; fi
fi
echo "FAKE_INSTALL"
exit 0
KSUD
chmod +x "$T/ksud"
export MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" MU_ROOT="$T/root" \
  MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" MU_STREAM="$T/stream" \
  MU_LOCK_DIR="$T/lock" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate" \
  MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/repozips" MU_ZIPS="$T/zips" \
  MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  KSUD="$T/ksud" CURL="$T/curl" INTER_ZIP="$T/inter.zip" KS_SEEN="$T/ks_seen"
export PATH="$T/fakebin:$PATH"
: > "$KS_SEEN"

# 1) 直接 mu update = 静默安装：no_interactive=1 生效，隐藏 getevent
"$BIN" update > "$T/out1" 2>"$T/err1"
grep -q '静默安装且已开启' "$T/out1" || { echo "FAIL silent update warning: $(cat "$T/out1")"; exit 1; }
grep -q '^NO_GETEVENT$' "$KS_SEEN" || { echo "FAIL silent update did not hide getevent: $(cat "$KS_SEEN")"; exit 1; }
# 成功更新其他模块 1 个：支持开发累计计数应 +1
"$BIN" support get | grep -q '^SUPPORT_COUNT=1$' || { echo "FAIL update should count support usage: $("$BIN" support get)"; exit 1; }
if grep -q '^HAS_GETEVENT$' "$KS_SEEN"; then echo "FAIL silent update exposed getevent"; exit 1; fi

# 2) spawn update manual = WebUI 手动更新：忽略开关，保留 getevent
rm -rf "$T/modules_update" "$T/state" "$T/result" "$T/stream" "$T/tmp" "$T/lock"; mkdir -p "$T/modules_update" "$T/tmp"
: > "$KS_SEEN"
"$BIN" spawn update manual 555555 >/dev/null
JOB=""; i=0
while [ $i -lt 150 ]; do
  sleep 0.05
  JOB=$("$BIN" poll 555555)
  case "$JOB" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
case "$JOB" in *"JOB done"*) : ;; *) echo "FAIL manual update job hung: $JOB"; exit 1 ;; esac
printf '%s\n' "$JOB" | grep -q '当前为界面安装' || { echo "FAIL manual update warning: $JOB"; exit 1; }
printf '%s\n' "$JOB" | grep -q '本次不启用' || { echo "FAIL manual update should ignore no-interactive: $JOB"; exit 1; }
grep -q '^HAS_GETEVENT$' "$KS_SEEN" || { echo "FAIL manual update hid getevent: $(cat "$KS_SEEN")"; exit 1; }
echo "PASS interactive mode test"
