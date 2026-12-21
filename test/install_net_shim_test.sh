#!/bin/sh
# 安装脚本外部下载可达性回归：安装子进程 PATH 垫片包装 curl/wget。
# 覆盖：GitHub 地址镜像选优与失败回退直连、IPv4/超时注入、参数与输出不变、
# [net] 日志、安装前脚本 URL 静态扫描提示、非 GitHub 直连、MU_NET_SHIM=0 可关闭。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/netshim"; rm -rf "$T"; mkdir -p "$T/root" "$T/bin" "$T/zips" "$T/modules" "$T/out1" "$T/out2"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\ngh-proxy|https://gh-proxy.com/{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"

cat > "$T/bin/curl" <<'CURL'
#!/bin/sh
{ printf 'CALL'; for a in "$@"; do printf '\t%s' "$a"; done; printf '\n'; } >> "$CURL_LOG"
out=''; url=''; head=0; hasw=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w) hasw=1; shift 2 ;;
    -H|-m|--connect-timeout|--speed-limit|--speed-time) shift 2 ;;
    -I) head=1; shift ;;
    -4|-sS|-L|-fsSL|-f|-s|-S|-q|-fLsS) shift ;;
    http://*|https://*) url=$1; shift ;;
    *) shift ;;
  esac
done
if [ "$head" = 1 ]; then
  case "$url" in
    *gh-proxy.com*) printf '200 0.010000' ;;
    *) printf '200 0.050000' ;;
  esac
  exit 0
fi
case "$url" in
  *gh-proxy.com*fallback.bin*) exit 22 ;;
esac
body="CONTENT:$url"
if [ -n "$out" ] && [ "$out" != "/dev/null" ]; then printf '%s\n' "$body" > "$out"; else printf '%s\n' "$body"; fi
[ "$hasw" = 1 ] && printf '200 0.020000'
exit 0
CURL
cat > "$T/bin/wget" <<'WGET'
#!/bin/sh
{ printf 'CALL'; for a in "$@"; do printf '\t%s' "$a"; done; printf '\n'; } >> "$WGET_LOG"
out=''; url=''
while [ $# -gt 0 ]; do
  case "$1" in
    -O) out=$2; shift 2 ;;
    -T|-t|-U|-P) shift 2 ;;
    -q|-4) shift ;;
    http://*|https://*) url=$1; shift ;;
    *) shift ;;
  esac
done
printf 'WGET:%s\n' "$url" > "$out"
exit 0
WGET
cat > "$T/bin/ksud" <<'KSUD'
#!/bin/sh
if [ "$1" = module ] && [ "$2" = install ]; then
  echo "fake-ksud installing $3"
  sh "$INNER_SCRIPT"
  rc=$?
  echo "fake-ksud done rc=$rc"
  exit $rc
fi
exit 0
KSUD
chmod +x "$T/bin/curl" "$T/bin/wget" "$T/bin/ksud"

python3 - "$T/zips/mod_shim.zip" <<'PYZ'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("module.prop", "id=mod_shim\nname=ShimTest\nversion=1.0\nversionCode=1\n")
    z.writestr("customize.sh",
        "#!/system/bin/sh\n"
        "curl -fsSL 'https://raw.githubusercontent.com/test/repo/main/pkg.bin' -o x\n"
        "wget -q 'https://raw.githubusercontent.com/test/repo/main/wget.bin' -O y\n"
        "curl -fsSL 'https://example.com/plain/file.bin' -o z\n")
PYZ
cat > "$T/inner.sh" <<'INNER'
set -e
curl -fsSL -H "X-Test: 1" "https://raw.githubusercontent.com/test/repo/main/pkg.bin" -o "$OUTDIR/mirror_ok.bin"
curl -fsSL "https://raw.githubusercontent.com/test/repo/main/fallback.bin" -o "$OUTDIR/fallback.bin"
wget -q "https://raw.githubusercontent.com/test/repo/main/wget.bin" -O "$OUTDIR/wget.bin"
curl -fsSL "https://example.com/plain/file.bin" -o "$OUTDIR/plain.bin"
INNER

export PATH="$T/bin:$PATH" CURL_LOG="$T/curl.log" WGET_LOG="$T/wget.log" INNER_SCRIPT="$T/inner.sh" OUTDIR="$T/out1" \
  MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" MU_ROOT="$T/root" \
  MU_SCAN_ROOT="$T/zips" MU_ZIPS="$T/zips.list" MU_ZIPSTATE="$T/zipstate" MU_ZIPSTOP="$T/zipstop" \
  MU_INSTSTATE="$T/inststate" MU_TMP_BASE="$T/tmp/mu" MU_STATE="$T/state" MU_RESULT="$T/result" \
  MU_STREAM="$T/stream" MU_LOCK_DIR="$T/lock" MU_CHANGELOG="$T/changelog" KSUD="$T/bin/ksud" CURL="$T/bin/curl"
"$BIN" scan-zips t1 >/dev/null 2>&1
"$BIN" install-zips 1 > "$T/install1.out" 2>&1
grep -q "ZIPINSTALL	1	mod_shim	OK" "$T/install1.out" || { echo "FAIL install1 not ok"; cat "$T/install1.out"; exit 1; }
# 安装前静态扫描提示
grep -q '安装脚本引用的联网地址：https://raw.githubusercontent.com/test/repo/main/pkg.bin' "$T/install1.out" || { echo "FAIL static url scan missing"; cat "$T/install1.out"; exit 1; }
# [net] 日志（镜像成功 / 回退 / wget / 非 GitHub 直连）
grep -q '\[net\] curl -> 镜像 gh-proxy https://gh-proxy.com/https://raw.githubusercontent.com/test/repo/main/pkg.bin' "$T/install1.out" || { echo "FAIL net mirror log missing"; cat "$T/install1.out"; exit 1; }
grep -q '\[net\] curl 第 1 次尝试失败' "$T/install1.out" && grep -q '\[net\] curl 回退第 2 次' "$T/install1.out" || { echo "FAIL net fallback log missing"; cat "$T/install1.out"; exit 1; }
grep -q '\[net\] wget -> 镜像 gh-proxy https://gh-proxy.com/https://raw.githubusercontent.com/test/repo/main/wget.bin' "$T/install1.out" || { echo "FAIL wget net log missing"; cat "$T/install1.out"; exit 1; }
grep -q '\[net\] curl -> 直连 https://example.com/plain/file.bin' "$T/install1.out" || { echo "FAIL direct net log missing"; cat "$T/install1.out"; exit 1; }
# 输出内容：GitHub 走镜像；镜像失败回退直连；非 GitHub 原样；参数与内容不被篡改
grep -q 'CONTENT:https://gh-proxy.com/https://raw.githubusercontent.com/test/repo/main/pkg.bin' "$T/out1/mirror_ok.bin" || { echo "FAIL mirror_ok content: $(cat "$T/out1/mirror_ok.bin")"; exit 1; }
grep -q 'CONTENT:https://raw.githubusercontent.com/test/repo/main/fallback.bin' "$T/out1/fallback.bin" || { echo "FAIL fallback content: $(cat "$T/out1/fallback.bin")"; exit 1; }
! grep -q 'gh-proxy.com' "$T/out1/fallback.bin" || { echo "FAIL fallback still mirror"; exit 1; }
grep -q 'WGET:https://gh-proxy.com/https://raw.githubusercontent.com/test/repo/main/wget.bin' "$T/out1/wget.bin" || { echo "FAIL wget content: $(cat "$T/out1/wget.bin")"; exit 1; }
grep -q 'CONTENT:https://example.com/plain/file.bin' "$T/out1/plain.bin" || { echo "FAIL plain content"; exit 1; }
# 注入参数与原始参数保留：确认 GET（带 -o 目标文件）调用行
CALL=$(grep "mirror_ok.bin" "$T/curl.log" | grep 'gh-proxy.com' | tail -n 1)
printf '%s\n' "$CALL" | grep -q -- '-4	--connect-timeout	15	--speed-limit	1024	--speed-time	20' || { echo "FAIL curl safety flags missing: $CALL"; exit 1; }
printf '%s\n' "$CALL" | grep -q -- '-H	X-Test: 1' || { echo "FAIL curl header not preserved: $CALL"; exit 1; }
WGETCALL=$(grep 'wget.bin' "$T/wget.log" | tail -n 1)
printf '%s\n' "$WGETCALL" | grep -q -- 'CALL	-T	30' || { echo "FAIL wget timeout missing: $WGETCALL"; exit 1; }
printf '%s\n' "$WGETCALL" | grep -q 'gh-proxy.com' || { echo "FAIL wget url not rewritten: $WGETCALL"; exit 1; }

# MU_NET_SHIM=0：关闭垫片，脚本直接调用真实 curl/wget，不做镜像改写与注入
: > "$T/curl.log"; : > "$T/wget.log"
OUTDIR="$T/out2" MU_NET_SHIM=0 "$BIN" install-zips 1 > "$T/install2.out" 2>&1
grep -q "ZIPINSTALL	1	mod_shim	OK" "$T/install2.out" || { echo "FAIL install2 not ok"; cat "$T/install2.out"; exit 1; }
! grep -q '\[net\]' "$T/install2.out" || { echo "FAIL shim logs leaked when disabled"; cat "$T/install2.out"; exit 1; }
! grep -q '安装脚本引用的联网地址' "$T/install2.out" || { echo "FAIL pre-scan leaked when disabled"; exit 1; }
grep -q 'CONTENT:https://raw.githubusercontent.com/test/repo/main/pkg.bin' "$T/out2/mirror_ok.bin" || { echo "FAIL disabled shim altered url"; cat "$T/out2/mirror_ok.bin"; exit 1; }
CALL2=$(grep "mirror_ok.bin" "$T/curl.log" | tail -n 1)
! printf '%s\n' "$CALL2" | grep -q -- '--connect-timeout' || { echo "FAIL disabled shim injected flags: $CALL2"; exit 1; }
echo "PASS install net shim test"
