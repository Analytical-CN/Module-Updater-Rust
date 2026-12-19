#!/bin/sh
# 异步更新流水线回归：扫到即下载、首个下载完即安装、安装串行、下载失败校验、暂态重试一次、
# 以及显式 reuse 复用 30 秒内 check 结果不再重复扫描。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/pipetest"; rm -rf "$T"; mkdir -p "$T/root" "$T/bin" "$T/fix"
cp "$WS/module.prop" "$T/root/module.prop"
cp "$WS/mirrors.conf" "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
python3 - "$T/fix" <<'PY'
import os, sys, zipfile
d = sys.argv[1]
for mid in ["mod_fast", "mod_slowscan", "mod_retry", "mod_x"]:
    with zipfile.ZipFile(os.path.join(d, mid + ".zip"), "w") as z:
        z.writestr("module.prop", f"id={mid}\nname={mid}\nversion=2.0\nversionCode=2\n")
open(os.path.join(d, "mod_bad.zip"), "wb").write(b"PK\x03\x04garbage-not-a-zip")
PY
mkdir -p "$T/modules"
for id in mod_fast mod_slowscan mod_retry mod_badzip; do
  mkdir -p "$T/modules/$id"
  printf 'id=%s\nname=%s\nversion=1.0\nversionCode=1\nupdateJson=https://raw.githubusercontent.com/test/%s/update.json\n' "$id" "$id" "$id" > "$T/modules/$id/module.prop"
done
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
if [ "$head" = 1 ]; then
  [ "$hasw" = 1 ] && printf '200 0.010000\n'
  exit 0
fi
code=200
case "$url" in
  *mod_fast/update.json*) printf '{"version":"2.0","versionCode":2,"zipUrl":"https://raw.githubusercontent.com/test/mod_fast.zip"}' > "$out" ;;
  *mod_slowscan/update.json*) sleep 0.8; printf '{"version":"2.0","versionCode":2,"zipUrl":"https://raw.githubusercontent.com/test/mod_slowscan.zip"}' > "$out" ;;
  *mod_retry/update.json*)
    n=$(cat "$T_RETRY_CNT" 2>/dev/null || echo 0); n=$((n+1)); echo "$n" > "$T_RETRY_CNT"
    if [ "$n" -le 1 ]; then code=500; printf '<html>busy</html>' > "$out"; else
      printf '{"version":"2.0","versionCode":2,"zipUrl":"https://raw.githubusercontent.com/test/mod_retry.zip"}' > "$out"
    fi ;;
  *mod_badzip/update.json*) printf '{"version":"2.0","versionCode":2,"zipUrl":"https://raw.githubusercontent.com/test/mod_bad.zip"}' > "$out" ;;
  *mod_fast.zip*) cp "$T_FIX/mod_fast.zip" "$out" ;;
  *mod_slowscan.zip*) cp "$T_FIX/mod_slowscan.zip" "$out" ;;
  *mod_retry.zip*) cp "$T_FIX/mod_retry.zip" "$out" ;;
  *mod_bad.zip*) cp "$T_FIX/mod_bad.zip" "$out" ;;
  *) code=404; printf 'not found' > "$out" ;;
esac
[ "$hasw" = 1 ] && printf '%s 0.010000\n' "$code"
exit 0
CURL
cat > "$T/bin/ksud" <<'KSUD'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = install ]; then
  if [ -e "$KS_MARK" ]; then echo CONCURRENT >> "$KS_LOG"; fi
  echo "start $3" >> "$KS_LOG"; touch "$KS_MARK"; sleep 0.15; rm -f "$KS_MARK"; echo "end $3" >> "$KS_LOG"
  echo "installed $3"
fi
exit 0
KSUD
chmod +x "$T/bin/curl" "$T/bin/ksud"
export T_FIX="$T/fix" T_RETRY_CNT="$T/retry.cnt" KS_LOG="$T/ksud.log" KS_MARK="$T/ksud.mark" \
  MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" MU_ROOT="$T/root" \
  MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" MU_STREAM="$T/stream" \
  MU_LOCK_DIR="$T/lock" MU_CHANGELOG="$T/changelog" KSUD="$T/bin/ksud" CURL="$T/bin/curl" \
  MU_RETRY_DELAY_MS=250 MU_DL_RETRY_DELAY_MS=50 MU_DL_CONCURRENCY=2

"$BIN" update > "$T/update.out" 2> "$T/update.err"
# 1) 扫到 mod_fast 后立刻下载并开始安装，不等慢模块（mod_slowscan 扫描 sleep 0.8s）结束
FAST_START=$(grep -n '^INSTALL	mod_fast	START$' "$T/update.out" | head -1 | cut -d: -f1)
SLOW_MOD=$(grep -n '^MOD	mod_slowscan' "$T/update.out" | head -1 | cut -d: -f1)
[ -n "$FAST_START" ] && [ -n "$SLOW_MOD" ] && [ "$FAST_START" -lt "$SLOW_MOD" ] || {
  echo "FAIL pipeline did not install before slow scan finished: fast=$FAST_START slow=$SLOW_MOD"; cat "$T/update.out"; exit 1; }
# 2) 安装串行：没有并发标记，且三个合法模块都安装成功，坏包被校验拦截
! grep -q CONCURRENT "$T/ksud.log" || { echo "FAIL install scripts overlapped: $(cat "$T/ksud.log")"; exit 1; }
for id in mod_fast mod_slowscan mod_retry; do
  grep -q "^INSTALL	$id	OK$" "$T/update.out" || { echo "FAIL $id not installed"; cat "$T/update.out"; exit 1; }
done
grep -q "^DL	mod_badzip	FAIL$" "$T/update.out" && grep -q '安装包校验失败' "$T/update.out" && ! grep -q '^INSTALL	mod_badzip' "$T/update.out" || {
  echo "FAIL bad zip not rejected:"; cat "$T/update.out"; exit 1; }
# 3) 暂态 500 失败后延迟重试成功
grep -q '探测失败，稍后重试：mod_retry' "$T/update.out" && grep -q '重试成功：mod_retry' "$T/update.out" || {
  echo "FAIL transient check retry missing:"; cat "$T/update.out"; exit 1; }
# 4) 显式 reuse：check 一次后 update manual reuse 不再请求 update.json，并完成安装
T2="$T/reuse"; mkdir -p "$T2/root" "$T2/modules/mod_x"
cp "$WS/module.prop" "$T2/root/module.prop"; printf 'auto\n' > "$T2/root/mirror.mode"
printf 'direct|{URL}|3\n' > "$T2/root/mirrors.conf"
printf 'id=mod_x\nname=mod_x\nversion=1.0\nversionCode=1\nupdateJson=https://raw.githubusercontent.com/test/mod_x/update.json\n' > "$T2/modules/mod_x/module.prop"
cp "$T/bin/curl" "$T2/curl"; cp "$T/bin/ksud" "$T2/ksud"; chmod +x "$T2/curl" "$T2/ksud"
cat > "$T2/curl" <<'CURL2'
#!/bin/sh
out=''; url=''; hasw=0; head=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;; -w) hasw=1; shift 2 ;; -I) head=1; shift ;;
    -m|-r|--connect-timeout|--speed-limit|--speed-time) shift 2 ;;
    -4|-fLsS|-sS|-L|-f) shift ;; http*) url=$1; shift ;; *) shift ;;
  esac
done
if [ "$head" = 1 ]; then [ "$hasw" = 1 ] && printf '200 0.010000\n'; exit 0; fi
code=200
case "$url" in
  *mod_x/update.json*) n=$(cat "$T2_CNT" 2>/dev/null || echo 0); n=$((n+1)); echo "$n" > "$T2_CNT"
    printf '{"version":"2.0","versionCode":2,"zipUrl":"https://raw.githubusercontent.com/test/mod_x.zip"}' > "$out" ;;
  *mod_x.zip*) cp "$T_FIX/mod_x.zip" "$out" ;;
  *) code=404; printf 'x' > "$out" ;;
esac
[ "$hasw" = 1 ] && printf '%s 0.010000\n' "$code"
exit 0
CURL2
chmod +x "$T2/curl"
export MODULES_DIR="$T2/modules" MODULES_UPDATE_DIR="$T2/modules_update" MU_ROOT="$T2/root" \
  MU_TMP_BASE="$T2/tmp/mu" MU_STATE="$T2/state" MU_RESULT="$T2/result" MU_STREAM="$T2/stream" \
  MU_LOCK_DIR="$T2/lock" MU_CHANGELOG="$T2/changelog" KSUD="$T2/ksud" CURL="$T2/curl" \
  KS_LOG="$T2/ksud.log" KS_MARK="$T2/ksud.mark" T2_CNT="$T2/curl.cnt" \
  MU_JOB_OUT="$T2/job.out" MU_JOB_RC="$T2/job.rc" MU_JOB_ACTIVE="$T2/job.active" MU_JOB_TOKEN="$T2/job.token"
"$BIN" check > "$T2/check.out" 2>&1
[ "$(cat "$T2/curl.cnt")" = "1" ] || { echo "FAIL check manifest count: $(cat "$T2/curl.cnt")"; exit 1; }
"$BIN" spawn update manual reuse 777777 >/dev/null
i=0; JOB=""
while [ $i -lt 100 ]; do
  sleep 0.05; JOB=$("$BIN" poll 777777)
  case "$JOB" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
case "$JOB" in *"JOB done"*) : ;; *) echo "FAIL reuse job hung: $JOB"; exit 1 ;; esac
[ "$(cat "$T2/curl.cnt")" = "1" ] || { echo "FAIL reuse rescanned update.json: count=$(cat "$T2/curl.cnt")"; echo "$JOB"; exit 1; }
printf '%s\n' "$JOB" | grep -q "^INSTALL	mod_x	OK$" || { echo "FAIL reuse did not install mod_x: $JOB"; exit 1; }
echo "PASS update pipeline test"
