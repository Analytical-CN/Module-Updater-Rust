#!/bin/sh
# 防降级与热安装开发构建保护回归：
# 1) 自动链路不覆盖同版本/降级（复用缓存里残留的更新行也会被拦下）；
# 2) 扫描缓存与本地已装版本/热安装 dev_build 标记不一致时丢弃复用重新扫描；
# 3) 手动仓库安装仍允许降级（界面确认在 WebUI，后端不拦）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/nodown"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules/mod_a" "$T/bin" "$T/fix"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'gh-proxy|https://gh-proxy.com/{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
printf 'id=mod_a\nname=ModA\nversion=2.0\nversionCode=20\nupdateJson=https://raw.githubusercontent.com/test/mod_a/update.json\n' > "$T/modules/mod_a/module.prop"
printf 'mod_a|ModA|1.0|10|zip=https://github.com/test/v1.zip|Tester|旧版|2026-12-19\n' > "$T/root/repo-indexes/local.conf"
python3 - "$T/fix" <<'PYZ'
import os, sys, zipfile
d = sys.argv[1]
for name, ver, code in [("v2.zip", "2.0", 20), ("v1.zip", "1.0", 10)]:
    with zipfile.ZipFile(os.path.join(d, name), "w") as z:
        z.writestr("module.prop", f"id=mod_a\nname=ModA\nversion={ver}\nversionCode={code}\n")
PYZ
cat > "$T/bin/curl" <<'CURL'
#!/bin/sh
out=''; url=''; hasw=0; head=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w) hasw=1; shift 2 ;;
    -I) head=1; shift ;;
    -m|-r|--connect-timeout|--speed-limit|--speed-time) shift 2 ;;
    -4|-fLsS|-sS|-L|-f) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
if [ "$head" = 1 ]; then [ "$hasw" = 1 ] && printf '200 0.010000\n'; exit 0; fi
code=200
case "$url" in
  *mod_a/update.json*)
    if [ "$T_REMOTE_OLD" = 1 ]; then
      printf '{"version":"1.0","versionCode":10,"zipUrl":"https://raw.githubusercontent.com/test/v1.zip"}' > "$out"
    else
      printf '{"version":"2.0","versionCode":20,"zipUrl":"https://raw.githubusercontent.com/test/v2.zip"}' > "$out"
    fi
    n=$(cat "$T_CNT" 2>/dev/null || echo 0); echo $((n + 1)) > "$T_CNT" ;;
  *v2.zip*) cp "$T_FIX/v2.zip" "$out" ;;
  *v1.zip*) cp "$T_FIX/v1.zip" "$out" ;;
  *) code=404; printf 'x' > "$out" ;;
esac
[ "$hasw" = 1 ] && printf '%s 0.010000\n' "$code"
exit 0
CURL
cat > "$T/bin/ksud" <<'KSUD'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = install ]; then
  printf '%s\n' "$*" >> "$KS_LOG"
  echo "installed $*"
fi
exit 0
KSUD
chmod +x "$T/bin/curl" "$T/bin/ksud"
export T_FIX="$T/fix" T_CNT="$T/curl.cnt" T_REMOTE_OLD=0 \
  MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" MU_ROOT="$T/root" \
  MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" MU_STREAM="$T/stream" \
  MU_LOCK_DIR="$T/lock" MU_CHANGELOG="$T/changelog" KSUD="$T/bin/ksud" CURL="$T/bin/curl" \
  KS_LOG="$T/ksud.log" MU_REPO_INDEX="$T/repo-index" MU_REPO_ZIP="$T/repo-zips" \
  MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token"

write_cache() {
  printf 'phase=done\ndone=1\ntotal=1\nupd=1\nerr=0\ninst=0\nfail=0\nstg=0\nts=%s\n' "$(date +%s)" > "$T/state"
  printf 'mod_a\tModA\t%s\t%s\t2.0\t20\tdirect\t%s\thttps://raw.githubusercontent.com/test/v2.zip\n' "$1" "$2" "$3" > "$T/result"
  : > "$T/ksud.log"
  : > "$T/curl.cnt"
}
set_prop() {
  printf 'id=mod_a\nname=ModA\nversion=%s\nversionCode=%s\nupdateJson=https://raw.githubusercontent.com/test/mod_a/update.json\n' "$1" "$2" > "$T/modules/mod_a/module.prop"
}
run_job() {
  tok=$1; shift
  "$BIN" spawn "$@" "$tok" >/dev/null
  i=0; JOB=""
  while [ $i -lt 120 ]; do
    sleep 0.05; JOB=$("$BIN" poll "$tok")
    case "$JOB" in *"JOB done"*) break ;; esac
    i=$((i + 1))
  done
  case "$JOB" in *"JOB done"*) : ;; *) echo "FAIL job hung: $JOB"; exit 1 ;; esac
}

# 1) 自动链路：复用缓存里残留 update 行，但目标 2.0(20) 不高于已装 2.0(20) -> 必须跳过
set_prop 2.0 20
write_cache 2.0 20 update
run_job 101 update silent reuse
printf '%s\n' "$JOB" | grep -q '自动更新不覆盖当前版本，已跳过：ModA' || { echo "FAIL auto guard log missing: $JOB"; exit 1; }
[ ! -s "$T/ksud.log" ] || { echo "FAIL auto guard still installed: $(cat "$T/ksud.log")"; exit 1; }

# 2) 本地已装版本与缓存记录不一致（期间发生安装/热安装）-> 丢弃复用重新扫描，不再覆盖本地
set_prop 2.0 20
write_cache 1.0 10 update
run_job 102 update silent reuse
[ "$(cat "$T/curl.cnt")" = "1" ] || { echo "FAIL stale cache not rescanned (curl=$(cat "$T/curl.cnt"))"; exit 1; }
[ ! -s "$T/ksud.log" ] || { echo "FAIL stale cache overwrote local: $(cat "$T/ksud.log")"; exit 1; }

# 3) 热安装 dev_build 晚于缓存结果 -> 丢弃复用；远端有更新仍正常升级
set_prop 1.0 10
write_cache 1.0 10 update
python3 - "$T/root/dev_build" "$T/result" <<'PYT'
import os, sys
with open(sys.argv[1], "w") as f:
    f.write("10\n")
st = os.stat(sys.argv[2])
os.utime(sys.argv[1], (st.st_atime + 10, st.st_mtime + 10))
PYT
run_job 103 update silent reuse
[ "$(cat "$T/curl.cnt")" = "1" ] || { echo "FAIL dev_build cache not rescanned (curl=$(cat "$T/curl.cnt"))"; exit 1; }
grep -q 'module install' "$T/ksud.log" || { echo "FAIL dev_build rescan did not upgrade: $JOB"; exit 1; }
rm -f "$T/root/dev_build"

# 4) 远端清单低于本地（旧缓存）自动更新不会降级
set_prop 2.0 20
: > "$T/ksud.log"
T_REMOTE_OLD=1 "$BIN" update > "$T/old.out" 2>&1
! grep -q 'module install' "$T/ksud.log" || { echo "FAIL auto update downgraded: $(cat "$T/ksud.log")"; exit 1; }
grep -q 'MOD	mod_a	ModA	2.0	20	1.0	10	.*	latest' "$T/old.out" || { echo "FAIL old manifest not filtered: $(cat "$T/old.out")"; exit 1; }

# 5) 手动仓库安装允许降级（从 2.0(20) 回退到 1.0(10)）
set_prop 2.0 20
: > "$T/ksud.log"
"$BIN" repo install mod_a > "$T/down.out" 2>&1
grep -q 'ZIPINSTALL	0	mod_a	OK' "$T/down.out" || { echo "FAIL manual repo downgrade blocked: $(cat "$T/down.out")"; exit 1; }
grep -q 'module install' "$T/ksud.log" || { echo "FAIL manual downgrade did not call ksud"; exit 1; }
echo "PASS no-downgrade test"
