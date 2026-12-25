#!/bin/sh
# 刷新索引（mu repo refresh）异步调度：--sched 立即返回后台分离进程执行、
# 后台并行刷新自动索引（官方缓存+MMA）与本地动态源清单缓存、status 查询运行/完成时间戳、
# 锁互斥（已运行时不重复调度）、完成时间戳推进供 WebUI 判定结束后重载列表。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/reporefresh"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules" "$T/modules_update" "$T/zips"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"

cat > "$T/root/repo-indexes/community.conf" <<'IDX'
ext_json|刷新测试|1.0|10|json=https://example.com/ext/update.json|Tester|刷新用例|2026-12-21
IDX
cat > "$T/idx.json" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[{"id":"official_mod","name":"官方模块","summary":"x","authors":["A"],"tags":[],"metamodule":false,"kind":"module","version":"1.0","updatedAt":"2026-12-21T00:00:00Z","stars":1,"url":"zh-CN/modules/official_mod/"}]}
JSON
cat > "$T/mma.json" <<'JSON'
{"modules":[{"id":"auto_mod","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/auto_mod/main/module.prop"}]}
JSON
cat > "$T/auto.prop" <<'PROP'
id=auto_mod
name=自动同步模块
version=v1.0
versionCode=5
author=Auto
description=auto discovered
PROP
cat > "$T/auto_update.json" <<'JSON'
{"version":"v1.0","versionCode":5,"zipUrl":"https://github.com/x/y/releases/download/v1.0/auto.zip"}
JSON
cat > "$T/update.json" <<'JSON'
{"version":"1.3","versionCode":13,"zipUrl":"https://github.com/test/ext/releases/download/v1.3/ext.zip","changelog":"x"}
JSON
cat > "$T/curl.tpl" <<'TPL'
#!/bin/sh
out=''; url=''
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w|-m|--connect-timeout|--speed-limit|--speed-time|-H) shift 2 ;;
    -4|-sS|-L|-fLsS|-fsS|-sSL|-IsS) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
[ -n "$CURL_LOG" ] && printf '%s\n' "$url" >> "$CURL_LOG"
emit(){ if [ -n "$out" ] && [ "$out" != "/dev/null" ]; then cp "$1" "$out"; else cat "$1"; fi; printf '\n__MU_PROBE__200 0.010000'; }
case "$url" in
  *search/zh-CN.json) emit "__T__/idx.json" ;;
  *json/main/modules.json) emit "__T__/mma.json" ;;
  */auto_mod/main/module.prop) emit "__T__/auto.prop" ;;
  */auto_mod/main/update.json|*/auto_mod/master/update.json) emit "__T__/auto_update.json" ;;
  *example.com/ext/update.json) emit "__T__/update.json" ;;
  *) printf '\n__MU_PROBE__404 0.010000'; exit 0 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" CURL_LOG="$T/curl.log" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips/repo-zips" \
  MU_REPO_AUTO="$T/repo-auto" MU_REPO_AUTO_MMR="$T/repo-auto-mmr" \
  MU_ROOT="$T/root" MU_MODEL=TB322FC MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" \
  MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate" \
  MU_LOCK_DIR="$T/lock"

DONE_F="$T/lock.refresh.done"

# 1) 初始状态：未运行、无完成时间戳
OUT=$("$BIN" repo refresh status)
[ "$OUT" = "REFRESH running=0 done=0" ] || { echo "FAIL initial status: $OUT"; exit 1; }

# 2) 调度模式：立即返回 scheduled（不阻塞调用方），后台并行完成两路刷新
S0=$(date +%s%3N)
OUT=$("$BIN" repo refresh --sched)
S1=$(date +%s%3N)
[ "$OUT" = "REFRESH scheduled base=0" ] || { echo "FAIL sched output: $OUT"; exit 1; }
[ $((S1-S0)) -lt 1200 ] || { echo "FAIL sched blocked caller: $((S1-S0))ms"; exit 1; }
i=0
while [ $i -lt 150 ]; do
  if [ -s "$DONE_F" ] && [ ! -d "$T/lock.refresh" ]; then break; fi
  i=$((i+1)); sleep 0.1
done
[ -s "$DONE_F" ] && [ ! -d "$T/lock.refresh" ] || { echo "FAIL refresh did not finish"; exit 1; }
D1=$(cat "$DONE_F")
# 本地动态源清单缓存已强制刷新
grep -q "^json:https://example.com/ext/update.json	1.3	13	https://github.com/test/ext/releases/download/v1.3/ext.zip	" "$T/zips/repo-zips.manifests" || { echo "FAIL manifest cache not refreshed: $(cat "$T/zips/repo-zips.manifests" 2>/dev/null)"; exit 1; }
# 官方索引缓存已刷新（sync 一路）
[ -s "$T/idx" ] && grep -q '"official_mod"' "$T/idx" || { echo "FAIL official cache not refreshed"; exit 1; }
# MMA 自动索引已生成（sync 一路）
grep -q "^auto_mod|自动同步模块|v1.0|5|json=https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/auto_mod/main/update.json|" "$T/repo-auto" || { echo "FAIL auto index not generated: $(cat "$T/repo-auto" 2>/dev/null)"; exit 1; }
# 两路请求确实发生且局部并发：日志同时包含三类 URL
grep -q 'search/zh-CN.json' "$T/curl.log" && grep -q 'json/main/modules.json' "$T/curl.log" && grep -q 'example.com/ext/update.json' "$T/curl.log" || { echo "FAIL requests missing: $(cat "$T/curl.log")"; exit 1; }
# 3) 状态可查询完成时间戳
OUT=$("$BIN" repo refresh status)
[ "$OUT" = "REFRESH running=0 done=$D1" ] || { echo "FAIL done status: $OUT"; exit 1; }

# 4) 锁被占用：已运行时不重复调度（返回 running 与当前 base），--run 直接退出不改缓存
cat > "$T/update.json" <<'JSON'
{"version":"1.4","versionCode":14,"zipUrl":"https://github.com/test/ext/releases/download/v1.4/ext.zip","changelog":"x"}
JSON
mkdir -p "$T/lock.refresh"; printf '%s %s\n' "$$" "$(date +%s)" > "$T/lock.refresh/owner"
OUT=$("$BIN" repo refresh status)
[ "$OUT" = "REFRESH running=1 done=$D1" ] || { echo "FAIL held status: $OUT"; exit 1; }
OUT=$("$BIN" repo refresh --sched)
[ "$OUT" = "REFRESH running base=$D1" ] || { echo "FAIL held sched should report running: $OUT"; exit 1; }
"$BIN" repo refresh --run
[ "$(cat "$DONE_F")" = "$D1" ] || { echo "FAIL --run should skip when lock held"; exit 1; }
grep -q "^json:https://example.com/ext/update.json	1.4	14	" "$T/zips/repo-zips.manifests" && { echo "FAIL --run refreshed despite held lock"; exit 1; }
rm -rf "$T/lock.refresh"

# 5) 再次调度：base 为上轮完成时间，完成后时间戳推进、缓存刷新到新版本
OUT=$("$BIN" repo refresh --sched)
[ "$OUT" = "REFRESH scheduled base=$D1" ] || { echo "FAIL second sched base: $OUT"; exit 1; }
i=0
while [ $i -lt 150 ]; do
  D2=$(cat "$DONE_F" 2>/dev/null || echo 0)
  if [ "$D2" != "$D1" ] && [ ! -d "$T/lock.refresh" ]; then break; fi
  i=$((i+1)); sleep 0.1
done
D2=$(cat "$DONE_F")
[ "$D2" != "$D1" ] || { echo "FAIL done timestamp did not advance"; exit 1; }
grep -q "^json:https://example.com/ext/update.json	1.4	14	https://github.com/test/ext/releases/download/v1.4/ext.zip	" "$T/zips/repo-zips.manifests" || { echo "FAIL manifest cache not refreshed to 1.4: $(cat "$T/zips/repo-zips.manifests")"; exit 1; }

echo "PASS repo refresh test"
