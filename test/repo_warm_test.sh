#!/bin/sh
# 本地索引动态源后台预热（mu repo warm）：新鲜即退出、过期才调度、--run 同步刷新、锁互斥。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repowarm"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules" "$T/modules_update" "$T/zips"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cat > "$T/root/repo-indexes/community.conf" <<'IDX'
ext_warm|预热测试|1.0|10|json=https://example.com/ext/update.json|Tester|预热用例|2026-12-21
IDX
cat > "$T/idx" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[{"id":"demo_mod","name":"Demo","summary":"x","authors":["A"],"tags":[],"metamodule":false,"kind":"module","version":"v1","updatedAt":"2026-12-21T00:00:00Z","stars":1,"url":"zh-CN/modules/demo_mod/"}]}
JSON
cat > "$T/update.json" <<'JSON'
{"version":"1.3","versionCode":13,"zipUrl":"https://github.com/test/ext/releases/download/v1.3/ext.zip","changelog":"x"}
JSON
cat > "$T/curl" <<EOF
#!/bin/sh
out=''
while [ \$# -gt 0 ]; do
  case "\$1" in
    -o) out=\$2; shift 2;;
    -w|-m|--connect-timeout|--speed-limit|--speed-time|-H) shift 2;;
    -I) head=1; shift;;
    -4|-sS|-L|-fLsS|-fsS) shift;;
    http*) url=\$1; shift;;
    *) shift;;
  esac
done
if [ -n "\$out" ] && [ "\$out" != "/dev/null" ]; then cp "$T/update.json" "\$out"; fi
printf '\\n__MU_PROBE__200 0.010000'
EOF
chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips/repo-zips" MU_ROOT="$T/root" MU_MODEL=TB322FC \
  MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" \
  MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" \
  MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate" MU_LOCK_DIR="$T/warm.lock"

# 1) 无缓存：调度模式打印 WARM scheduled，后台子进程完成后缓存写入
OUT=$("$BIN" repo warm 1800)
[ "$OUT" = "WARM scheduled" ] || { echo "FAIL cold warm should schedule: $OUT"; exit 1; }
i=0
while [ $i -lt 60 ]; do
  grep -q "^json:https://example.com/ext/update.json	1.3	13	" "$T/zips/repo-zips.manifests" 2>/dev/null && break
  i=$((i+1)); sleep 0.1
done
grep -q "^json:https://example.com/ext/update.json	1.3	13	https://github.com/test/ext/releases/download/v1.3/ext.zip	" "$T/zips/repo-zips.manifests" || { echo "FAIL warm did not refresh cache: $(cat "$T/zips/repo-zips.manifests" 2>/dev/null)"; exit 1; }
# 锁目录已释放
[ ! -d "$T/warm.lock.warm" ] || { echo "FAIL warm lock not released"; exit 1; }
# 2) 缓存新鲜：打印 WARM fresh 且不重建缓存（mtime 不变）
MT=$(stat -c %Y "$T/zips/repo-zips.manifests")
OUT=$("$BIN" repo warm 1800)
[ "$OUT" = "WARM fresh" ] || { echo "FAIL fresh warm should be fresh: $OUT"; exit 1; }
[ "$(stat -c %Y "$T/zips/repo-zips.manifests")" = "$MT" ] || { echo "FAIL fresh warm rewrote cache"; exit 1; }
# 3) 缓存过期：--run 同步刷新（curl 新版本）
cat > "$T/update.json" <<'JSON'
{"version":"1.4","versionCode":14,"zipUrl":"https://github.com/test/ext/releases/download/v1.4/ext.zip","changelog":"x"}
JSON
printf 'json:https://example.com/ext/update.json\t1.3\t13\thttps://github.com/test/ext/releases/download/v1.3/ext.zip\t1\tgh-proxy\n' > "$T/zips/repo-zips.manifests"
"$BIN" repo warm --run 1800
grep -q "^json:https://example.com/ext/update.json	1.4	14	https://github.com/test/ext/releases/download/v1.4/ext.zip	" "$T/zips/repo-zips.manifests" || { echo "FAIL warm --run did not refresh stale: $(cat "$T/zips/repo-zips.manifests")"; exit 1; }
# 4) 锁被占用：--run 不刷新缓存
printf 'json:https://example.com/ext/update.json\t1.3\t13\thttps://github.com/test/ext/releases/download/v1.3/ext.zip\t1\tgh-proxy\n' > "$T/zips/repo-zips.manifests"
mkdir -p "$T/warm.lock.warm"
printf '%s %s\n' "$$" "$(date +%s)" > "$T/warm.lock.warm/owner"
"$BIN" repo warm --run 1800
grep -q "^json:https://example.com/ext/update.json	1.3	13	" "$T/zips/repo-zips.manifests" || { echo "FAIL warm --run ignored held lock"; exit 1; }
rm -rf "$T/warm.lock.warm"
# 5) 无动态源：直接 fresh
rm -rf "$T/root/repo-indexes/community.conf" "$T/zips/repo-zips.manifests"
OUT=$("$BIN" repo warm 1800)
[ "$OUT" = "WARM fresh" ] || { echo "FAIL no dynamic source should be fresh: $OUT"; exit 1; }
echo "PASS repo warm test"
