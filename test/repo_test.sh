#!/bin/sh
# 官方仓库索引：刷新/列表/详情页解析/缓存与错误（假 curl + 夹具）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repotest"; rm -rf "$T"; mkdir -p "$T/modules/demo_mod" "$T/modules_update/demo_mod"
printf 'id=demo_mod\nname=Demo\nversion=1.0\nversionCode=5\n' > "$T/modules/demo_mod/module.prop"
printf 'id=demo_mod\nname=Demo\nversion=1.1\nversionCode=6\n' > "$T/modules_update/demo_mod/module.prop"
# 仅残留 update 标记 / 空 modules_update 目录不算待重启
mkdir -p "$T/modules/meta_x"
printf 'id=meta_x\nname=Meta\nversion=0.9\nversionCode=9\n' > "$T/modules/meta_x/module.prop"
: > "$T/modules/meta_x/update"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
cat > "$T/index.json" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[
{"id":"demo_mod","name":"演示模块","summary":"一行\t简介<script>","authors":["A","B"],"tags":["x"],"metamodule":false,"kind":"module","version":"v2.0","updatedAt":"2026-12-18T00:00:00Z","stars":42,"url":"zh-CN/modules/demo_mod/"},
{"id":"meta_x","name":"Meta","summary":"元","authors":["C"],"tags":[],"metamodule":true,"version":"1","updatedAt":"2026-12-01T00:00:00Z","stars":1,"url":"zh-CN/modules/meta_x/"}]}
JSON
cat > "$T/detail.html" <<'HTML'
<a href="https://github.com/a/b/releases/tag/v2.0">tag</a>
<a href="https://github.com/a/b/releases/download/v2.0/demo-log.zip">log</a>
<a href="https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip">下载</a>
HTML
cat > "$T/curl.tpl" <<'TPL'
#!/bin/sh
out=''; url=''; head=0
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -w|-m) shift 2;; -I) head=1; shift;;
    -fLsS|-sS|-L) shift;; http*) url=$1; shift;; *) shift;; esac
done
if [ "$head" = 1 ]; then printf '200 0.010000'; exit 0; fi
case "$url" in
  *search/zh-CN.json) cp "__T__/index.json" "$out" ;;
  *modules/demo_mod/) cp "__T__/detail.html" "$out" ;;
  *.zip) printf 'PK\003\004' > "$out" ;;
  *) exit 22 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
export CURL="$T/curl" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MODULES_DIR="$T/modules" KSUD="$T/ksud" \
  MU_TMP_BASE="$T/tmpmu" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" MU_STREAM="$T/stream" \
  MU_ZIPS="$T/scan.zips" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"
echo "stale-zips-row" > "$T/scan.zips"
"$BIN" repo refresh
OUT=$("$BIN" repo list)
echo "$OUT" | grep -q "^demo_mod	演示模块	v2.0	A,B	42	2026-12-18T00:00:00Z	0	一行 简介<script>	1.0	5	1.1	6$"
echo "$OUT" | grep -q "^meta_x	Meta	1	C	1	2026-12-01T00:00:00Z	1	元	0.9	9		$"
U=$("$BIN" repo resolve demo_mod)
[ "$U" = "https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip" ] || { echo "FAIL resolve: $U"; exit 1; }
# 后台 repo-install 输出必须写入 job.out 的 OUT 段（曾因 println 走被丢弃的 stdout 而丢失结果行）
"$BIN" spawn repo-install demo_mod 777 >/dev/null
JOB_OUT=""; i=0
while [ $i -lt 80 ]; do
  sleep 0.05
  JOB_OUT=$("$BIN" poll 777)
  case "$JOB_OUT" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	demo_mod	OK' || { echo "FAIL repo-install output: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPDONE	1	0' || { echo "FAIL repo-install done: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q '下载镜像：' || { echo "FAIL repo-install did not go through mirrors: $JOB_OUT"; exit 1; }
# 非扫描任务 poll 不应回传 ZIPS 段（避免整份扫描清单造成输出膨胀/截断）
if printf '%s\n' "$JOB_OUT" | grep -q '^ZIPS$'; then echo "FAIL poll leaked ZIPS in non-scan job"; exit 1; fi
# 显式带 offset 时扫描任务才回传 ZIPS
OUT=$("$BIN" poll 0 0)
printf '%s\n' "$OUT" | grep -q '^ZIPS$' && printf '%s\n' "$OUT" | grep -q '^stale-zips-row$' || { echo "FAIL scan poll missing ZIPS: $OUT"; exit 1; }
printf '{"schemaVersion":1,' > "$T/idx"
if "$BIN" repo list >/dev/null 2>"$T/err"; then echo FAIL bad cache; exit 1; fi
grep -q '损坏' "$T/err"
"$BIN" repo refresh
rm -f "$T/curl"; printf '#!/bin/sh\nexit 7\n' > "$T/curl"; chmod +x "$T/curl"
if "$BIN" repo refresh >/dev/null 2>&1; then echo FAIL offline refresh; exit 1; fi
"$BIN" repo list | grep -q "^demo_mod"
echo "PASS repo test"
