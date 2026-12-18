#!/bin/sh
# 镜像配置校验 / 恢复默认 / 测速（假 curl）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/mirtest"; rm -rf "$T"; mkdir -p "$T/root"
export MU_ROOT="$T/root" CURL="$T/curl" MU_LOCK_DIR="$T/lock" KSUD="$T/noksud"
cat > "$T/curl" <<'EOF'
#!/bin/sh
out=/dev/null; url=''
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -w|-m) shift 2;; -sS|-L|-fLsS|-fsS) shift;;
    http*) url=$1; shift;; *) shift;; esac
done
printf '200 0.123456'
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
grep -q '^gitmirror|https://hub.gitmirror.com/{URL}|3$' "$T/root/mirrors.conf"
[ "$("$BIN" mirrors get)" = "auto" ]
OUT=$("$BIN" mirrors test)
echo "$OUT" | grep -q '^gh-proxy	OK	'
echo "PASS mirrors conf test"
