#!/bin/sh
# 镜像配置校验 / 恢复默认 / 测速（假 curl）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/mirtest"; rm -rf "$T"; mkdir -p "$T/root"
export MU_ROOT="$T/root" CURL="$T/curl" MU_LOCK_DIR="$T/lock" KSUD="$T/noksud"
cat > "$T/curl" <<'EOF'
#!/bin/sh
out=''; url=''
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -w|-m|--connect-timeout) shift 2;; -sS|-L|-fLsS|-fsS|-4|-I) shift;;
    http*) url=$1; shift;; *) shift;; esac
done
body='# General\n.DS_Store\n.localized\n__MACOSX/\n'
if [ -n "$out" ] && [ "$out" != "/dev/null" ]; then printf '%b' "$body" > "$out"; fi
printf '\n__MU_PROBE__200 0.123456'
exit 0
EOF
chmod +x "$T/curl"
BIN_ARG() { printf '%s' "$1" | base64 -w0; }
# 合法自定义
"$BIN" mirrors set-conf "$(BIN_ARG 'direct|{URL}|3
my-proxy|https://example.org/proxy/{URL}|5
')"
grep -q 'my-proxy|https://example.org/proxy/{URL}|5' "$T/root/mirrors.conf"
"$BIN" mirrors set my-proxy
[ "$("$BIN" mirrors get)" = "my-proxy" ]
# 非 auto 模式下 status 的 MIRRORS 段仍应输出全部条目（供设置页编辑/切换）
ST=$("$BIN" status)
printf '%s\n' "$ST" | grep -q '^my-proxy'
printf '%s\n' "$ST" | grep -q '^direct'
# 非法样例全部拒绝且不改文件
BEFORE=$(cat "$T/root/mirrors.conf")
for bad in 'bad line' 'x|ftp://a/{URL}|3' 'x|https://a/{URL}|0' 'x|https://a/{URL}|3
x|https://b/{URL}|3' 'auto|{URL}|3' 'x|https://a/no-token|3'; do
  if "$BIN" mirrors set-conf "$(BIN_ARG "$bad")" >/dev/null 2>&1; then
    echo "FAIL accepted: $bad"; exit 1
  fi
done
[ "$(cat "$T/root/mirrors.conf")" = "$BEFORE" ]
# 超 8 条拒绝
BAD=$(i=1; while [ $i -le 9 ]; do printf 'm%d|https://e/%s/{URL}|3\n' $i $i; i=$((i+1)); done)
if "$BIN" mirrors set-conf "$(BIN_ARG "$BAD")" >/dev/null 2>&1; then echo FAIL >8; exit 1; fi
# 测速输出每个镜像一行 OK+毫秒
"$BIN" mirrors set auto
OUT=$("$BIN" mirrors test)
echo "$OUT" | grep -q '^my-proxy	OK	'
echo "$OUT" | grep -q '^direct	OK	'
# 恢复默认
"$BIN" mirrors reset-conf
grep -q '^fastgit|https://fastgit.cc/{URL}|3$' "$T/root/mirrors.conf"
[ "$("$BIN" mirrors get)" = "auto" ]
OUT=$("$BIN" mirrors test)
echo "$OUT" | grep -q '^gh-proxy	OK	'
# 返回 200 但内容不是探针文件（错误页）必须判失败
cat > "$T/curl_bad" <<'BADEOF'
#!/bin/sh
out=''
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -w|-m|--connect-timeout) shift 2;; -4|-sS|-L|-I) shift;; http*) shift;; *) shift;; esac
done
if [ -n "$out" ] && [ "$out" != "/dev/null" ]; then printf '<!doctype html><html>blocked</html>' > "$out"; fi
printf '\n__MU_PROBE__200 0.200000'
exit 0
BADEOF
chmod +x "$T/curl_bad"
OUT=$(CURL="$T/curl_bad" "$BIN" mirrors test)
echo "$OUT" | grep -q '^gh-proxy	FAIL	0	badbody$' || { echo "FAIL badbody: $OUT"; exit 1; }
# 后台任务路径（WebUI 设置页走 spawn mirrors-test + poll）
export MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  MU_STREAM="$T/stream" MU_ZIPS="$T/zips" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"
"$BIN" spawn mirrors-test 4242 >/dev/null
JOB_OUT=""
i=0
while [ $i -lt 60 ]; do
  sleep 0.05
  JOB_OUT=$("$BIN" poll 4242)
  case "$JOB_OUT" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
printf '%s\n' "$JOB_OUT" | grep -q '^gh-proxy	OK	' || { echo "FAIL spawn mirrors-test: $JOB_OUT"; exit 1; }
echo "PASS mirrors conf test"
