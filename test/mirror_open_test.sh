#!/bin/sh
# mirrors open：按当前镜像模式并发探活 GitHub 页面，选最先有效响应的镜像站；
# direct 模式零请求；全失败回退原地址；非 GitHub 链接拒绝。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/mirroropen"; rm -rf "$T"; mkdir -p "$T/root" "$T/bin"
cp "$WS/module.prop" "$T/root/module.prop"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/ksud"; chmod +x "$T/bin/ksud"
cat > "$T/bin/curl" <<'CURL'
#!/bin/sh
url=''; w=''; to=3
while [ $# -gt 0 ]; do
  case "$1" in
    -o) shift 2 ;;
    -w) w=$2; shift 2 ;;
    -m) to=$2; shift 2 ;;
    -4|-sS|-L|-fLsS|-I) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
[ -n "$CURL_LOG" ] && printf '%s\n' "$url" >> "$CURL_LOG"
case "$url" in
  *gh-fast.com/*) sleep 0.03; printf '200'; exit 0 ;;
  *bad-mirror.com/*) printf '404'; exit 0 ;;
  *slow-mirror.com/*) sleep 0.25; printf '200'; exit 0 ;;
  https://github.com/*) sleep 0.15; printf '200'; exit 0 ;;
  *) printf '000'; exit 28 ;;
esac
CURL
chmod +x "$T/bin/curl"
export MU_ROOT="$T/root" CURL="$T/bin/curl" KSUD="$T/bin/ksud" CURL_LOG="$T/curl.log"
printf 'gh-fast|https://gh-fast.com/{URL}|3\nbad-mirror|https://bad-mirror.com/{URL}|3\nslow-mirror|https://slow-mirror.com/{URL}|3\ndirect|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
: > "$T/curl.log"
OUT=$("$BIN" mirrors open 'https://github.com/Analytical-CN')
[ "$OUT" = "https://gh-fast.com/https://github.com/Analytical-CN" ] || { echo "FAIL fastest mirror for home: $OUT"; exit 1; }
grep -q 'bad-mirror.com/https://github.com/Analytical-CN' "$T/curl.log" || { echo "FAIL probes not concurrent/complete: $(cat "$T/curl.log")"; exit 1; }
sleep 0.3
OUT=$("$BIN" mirrors open 'https://github.com/Analytical-CN/DualWifi')
[ "$OUT" = "https://gh-fast.com/https://github.com/Analytical-CN/DualWifi" ] || { echo "FAIL fastest mirror for repo: $OUT"; exit 1; }
# direct 模式：不发起任何探测，原样输出
printf 'direct\n' > "$T/root/mirror.mode"; : > "$T/curl.log"
OUT=$("$BIN" mirrors open 'https://github.com/Analytical-CN')
[ "$OUT" = "https://github.com/Analytical-CN" ] || { echo "FAIL direct mode: $OUT"; exit 1; }
[ ! -s "$T/curl.log" ] || { echo "FAIL direct mode should not probe: $(cat "$T/curl.log")"; exit 1; }
# 指定单镜像模式：只探测该镜像
printf 'slow-mirror\n' > "$T/root/mirror.mode"; : > "$T/curl.log"
OUT=$("$BIN" mirrors open 'https://github.com/Analytical-CN/DualWifi')
[ "$OUT" = "https://slow-mirror.com/https://github.com/Analytical-CN/DualWifi" ] || { echo "FAIL single mirror mode: $OUT"; exit 1; }
grep -q 'gh-fast.com' "$T/curl.log" && { echo "FAIL single mirror mode probed others"; exit 1; }
# 全部失败：回退原地址（浏览器直连）
printf 'auto\n' > "$T/root/mirror.mode"
printf 'bad-mirror|https://bad-mirror.com/{URL}|3\n' > "$T/root/mirrors.conf"
OUT=$("$BIN" mirrors open 'https://github.com/Analytical-CN')
[ "$OUT" = "https://github.com/Analytical-CN" ] || { echo "FAIL all-fail fallback: $OUT"; exit 1; }
# 非 GitHub 链接拒绝
if "$BIN" mirrors open 'https://example.com/x' >/dev/null 2>"$T/err"; then echo "FAIL non-github accepted"; exit 1; fi
grep -q 'github.com' "$T/err"
echo "PASS mirror open test"
