#!/bin/sh
# 模块仓库多索引：官方索引缓存 + 模块目录 repo-indexes/*.conf 本地索引（多文件/多行、
# 设备机型筛选、zip=/json= 来源、本地优先去重覆盖官方、本模块置末、列表零网络与安装链路）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repotest"; rm -rf "$T"; mkdir -p "$T/modules/demo_mod" "$T/modules_update/demo_mod" "$T/root/repo-indexes"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'gh-proxy|https://gh-proxy.com/{URL}|3\ngh-proxy-stale|https://gh-proxy.org/{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cat > "$T/root/repo-indexes/author.conf" <<'IDX'
# 推荐索引：本地 zip 源 + 按机型两行
dualwifi|双频并联|v1.47|147|zip=https://github.com/Analytical-CN/DualWifi/releases/download/v1.47/dualwifi-147-v1.47.zip|Analytical_CN|5G 与 2.4G 同时在线|2026-12-19
charge_boost|Charge Boost|v1.0.0|1|zip=https://github.com/Analytical-CN/ChargeBoost/releases/download/v1.0.0/charge_boost_for_honor_gtpro.zip|Analytical_CN|荣耀 GT Pro 机型快充|2026-12-19|PPG-AN00
charge_boost|Charge Boost|v1.0.0|1|zip=https://github.com/Analytical-CN/ChargeBoost/releases/download/v1.0.0/charge_boost_for_y700gen4.zip|Analytical_CN|联想 Y700 机型快充|2026-12-19|TB322FC
tailscaled-next|Tailscaled Next|beta1001|1001|zip=https://github.com/Analytical-CN/Tailscaled-Next/releases/download/beta1001/Tailscaled-Next-beta1001.zip|Analytical_CN|Rust 核心|2026-12-19
adaptive_module_hub|Module Updater|beta1|9001|json=https://raw.githubusercontent.com/test/self/update.json|Analytical_CN|本模块简介|2026-12-19
IDX
cat > "$T/root/repo-indexes/extra.conf" <<'IDX'
# 额外索引：json 源、本地同名覆盖官方、与其他索引重复 id+name（后者忽略）、非法行忽略
ext_json|扩展模块|1.2|12|json=https://raw.githubusercontent.com/test/ext/update.json|Tester|来自 json 清单|2026-12-19
meta_x|Meta|0.9|9|zip=https://example.com/meta_x.zip|C|本地覆盖官方|2026-12-19
dualwifi|双频并联|0.1|1|zip=https://example.com/dup.zip|X|应被忽略|2026-12-19
broken-line-no-pipes
bad_scheme|坏源|1|1|file=/tmp/x|X|应忽略|2026-12-19
IDX
cat > "$T/update.json" <<'JSON'
{"version":"beta9","versionCode":9000,"zipUrl":"https://github.com/test/self/releases/download/beta9/Module-Updater-beta9.zip"}
JSON
cat > "$T/ext.json" <<'JSON'
{"version":"1.2","versionCode":12,"zipUrl":"https://github.com/test/ext/releases/download/v1.2/ext.zip"}
JSON
# 模拟会缓存旧清单的镜像：versionCode 11，应与最新 12 共存时选 12
cat > "$T/ext_old.json" <<'JSON'
{"version":"1.1","versionCode":11,"zipUrl":"https://github.com/test/ext/releases/download/v1.1/ext.zip"}
JSON
printf 'id=demo_mod\nname=Demo\nversion=1.0\nversionCode=5\n' > "$T/modules/demo_mod/module.prop"
printf 'id=demo_mod\nname=Demo\nversion=1.1\nversionCode=6\n' > "$T/modules_update/demo_mod/module.prop"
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
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w|-m) shift 2 ;;
    -I) head=1; shift ;;
    -4|-fLsS|-sS|-L) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
[ -n "$CURL_LOG" ] && printf '%s\n' "$url" >> "$CURL_LOG"
if [ "$head" = 1 ]; then printf '200 0.010000'; exit 0; fi
emit(){ if [ -n "$out" ]; then cp "$1" "$out"; else cat "$1"; fi; }
case "$url" in
  *search/zh-CN.json) emit "__T__/index.json" ;;
  *gh-proxy.org/*test/ext/update.json*) emit "__T__/ext_old.json" ;;
  *test/ext/update.json*) emit "__T__/ext.json" ;;
  *test/self/update.json*) emit "__T__/update.json" ;;
  *modules/demo_mod/) emit "__T__/detail.html" ;;
  *.zip) if [ -n "$out" ]; then printf 'PK\003\004' > "$out"; else printf 'PK\003\004'; fi ;;
  *) exit 22 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
export CURL="$T/curl" CURL_LOG="$T/curl.log" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MU_ROOT="$T/root" MU_MODEL=TB322FC \
  MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" \
  MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" \
  MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"
"$BIN" repo refresh
# 清单缓存：json= 条目经镜像刷新写入缓存（静态 version/versionCode 仅兜底）
[ -s "$T/zips.manifests" ] || { echo "FAIL manifest cache missing"; exit 1; }
grep -q '^json:https://raw.githubusercontent.com/test/self/update.json	beta9	9000	' "$T/zips.manifests" || { echo "FAIL self manifest cache: $(cat "$T/zips.manifests")"; exit 1; }
grep -q '^json:https://raw.githubusercontent.com/test/ext/update.json	1.2	12	' "$T/zips.manifests" || { echo "FAIL ext manifest cache (stale mirror should not win): $(cat "$T/zips.manifests")"; exit 1; }
# 统一缓存 schema：固定 6 列且 json key 带前缀
awk -F"\t" 'NF!=6 { bad=1 } END { exit bad }' "$T/zips.manifests" || { echo "FAIL manifest cache columns: $(cat "$T/zips.manifests")"; exit 1; }
grep -q '^json:' "$T/zips.manifests" || { echo "FAIL json key prefix missing: $(cat "$T/zips.manifests")"; exit 1; }

: > "$T/curl.log"
OUT=$("$BIN" repo list)
# 列表只读本地/缓存文件：不应产生任何网络请求（此前逐内置模块拉清单导致慢）
[ ! -s "$T/curl.log" ] || { echo "FAIL repo list hit network: $(cat "$T/curl.log")"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^dualwifi	双频并联	v1.47	Analytical_CN	0	2026-12-19	0	5G 与 2.4G 同时在线					local	147		$" || { echo "FAIL dualwifi row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^charge_boost	Charge Boost	v1.0.0	Analytical_CN	0	2026-12-19	0	联想 Y700 机型快充					local	1		$" || { echo "FAIL charge_boost(TB322FC) row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^tailscaled-next	Tailscaled Next	beta1001	Analytical_CN	0	2026-12-19	0	Rust 核心					local	1001		$" || { echo "FAIL tailscaled-next row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^ext_json	扩展模块	1.2	Tester	0	2026-12-19	0	来自 json 清单					local	12		$" || { echo "FAIL ext_json row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^meta_x	Meta	0.9	C	0	2026-12-19	0	本地覆盖官方					local	9		$" || { echo "FAIL local override meta_x row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^demo_mod	演示模块	v2.0	A,B	42	2026-12-18T00:00:00Z	0	一行 简介<script>	1.0	5	1.1	6				$" || { echo "FAIL official demo_mod row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^adaptive_module_hub	Module Updater	beta9	Analytical_CN	0	2026-12-19	0	本模块简介					local	9000		$" || { echo "FAIL self row: $OUT"; exit 1; }
# 多索引/去重/设备筛选数量
[ "$(printf '%s\n' "$OUT" | wc -l | tr -d ' ')" = "7" ] || { echo "FAIL row count: $OUT"; exit 1; }
[ "$(printf '%s\n' "$OUT" | grep -c '^charge_boost	')" = "1" ] || { echo "FAIL device rows not filtered"; exit 1; }
[ "$(printf '%s\n' "$OUT" | grep -c '^dualwifi	')" = "1" ] || { echo "FAIL duplicate id not deduped"; exit 1; }
[ "$(printf '%s\n' "$OUT" | grep -c '^meta_x	')" = "1" ] || { echo "FAIL local override duplicated official"; exit 1; }
# 排序：本地条目（文件/行序）在前 → 官方索引 → 本模块自身置末
L_DW=$(printf '%s\n' "$OUT" | grep -n '^dualwifi	' | cut -d: -f1)
L_CB=$(printf '%s\n' "$OUT" | grep -n '^charge_boost	' | cut -d: -f1)
L_TS=$(printf '%s\n' "$OUT" | grep -n '^tailscaled-next	' | cut -d: -f1)
L_EXT=$(printf '%s\n' "$OUT" | grep -n '^ext_json	' | cut -d: -f1)
L_META=$(printf '%s\n' "$OUT" | grep -n '^meta_x	' | cut -d: -f1)
L_DEMO=$(printf '%s\n' "$OUT" | grep -n '^demo_mod	' | cut -d: -f1)
L_SELF=$(printf '%s\n' "$OUT" | grep -n '^adaptive_module_hub	' | cut -d: -f1)
[ "$L_DW" -lt "$L_CB" ] && [ "$L_CB" -lt "$L_TS" ] && [ "$L_TS" -lt "$L_EXT" ] && [ "$L_EXT" -lt "$L_META" ] && [ "$L_META" -lt "$L_DEMO" ] && [ "$L_DEMO" -lt "$L_SELF" ] || { echo "FAIL order $(echo "$L_DW $L_CB $L_TS $L_EXT $L_META $L_DEMO $L_SELF")"; exit 1; }
# 第 9 列机型筛选：PPG-AN00 显示荣耀清单，未知机型不显示 ChargeBoost
OUT_P=$(MU_MODEL=PPG-AN00 "$BIN" repo list)
printf '%s\n' "$OUT_P" | grep -q "^charge_boost	Charge Boost	v1.0.0	Analytical_CN	0	2026-12-19	0	荣耀 GT Pro 机型快充					local	1		$" || { echo "FAIL PPG row: $OUT_P"; exit 1; }
printf '%s\n' "$OUT_P" | grep -q '联想 Y700' && { echo "FAIL PPG leaked Y700 row"; exit 1; }
OUT_U=$(MU_MODEL=UNKNOWN_MODEL "$BIN" repo list)
printf '%s\n' "$OUT_U" | grep -q '^charge_boost	' && { echo "FAIL unknown model should hide device rows"; exit 1; }
# resolve：本地 zip= 零网络直接返回；json= 按镜像逻辑取 update.json；官方仍走详情页
: > "$T/curl.log"
[ "$("$BIN" repo resolve dualwifi)" = "https://github.com/Analytical-CN/DualWifi/releases/download/v1.47/dualwifi-147-v1.47.zip" ] || { echo "FAIL dualwifi resolve"; exit 1; }
[ "$("$BIN" repo resolve charge_boost)" = "https://github.com/Analytical-CN/ChargeBoost/releases/download/v1.0.0/charge_boost_for_y700gen4.zip" ] || { echo "FAIL charge_boost TB resolve"; exit 1; }
[ "$(MU_MODEL=PPG-AN00 "$BIN" repo resolve charge_boost)" = "https://github.com/Analytical-CN/ChargeBoost/releases/download/v1.0.0/charge_boost_for_honor_gtpro.zip" ] || { echo "FAIL charge_boost PPG resolve"; exit 1; }
[ "$("$BIN" repo resolve meta_x)" = "https://example.com/meta_x.zip" ] || { echo "FAIL local override resolve"; exit 1; }
[ ! -s "$T/curl.log" ] || { echo "FAIL zip= resolve should not hit network: $(cat "$T/curl.log")"; exit 1; }
# 自模块清单源：resolve 经镜像取 update.json 的 zipUrl
: > "$T/curl.log"
[ "$("$BIN" repo resolve adaptive_module_hub)" = "https://github.com/test/self/releases/download/beta9/Module-Updater-beta9.zip" ] || { echo "FAIL self resolve"; exit 1; }
grep -q 'gh-proxy.com/https://raw.githubusercontent.com/test/self/update.json' "$T/curl.log" || { echo "FAIL self manifest not fetched via mirror: $(cat "$T/curl.log")"; exit 1; }
# 清单更新后 resolve 走镜像取到新 zipUrl 并顺带刷新缓存，随后 list 无需联网即显示新版本
: > "$T/curl.log"
cat > "$T/ext.json" <<'JSON'
{"version":"1.3","versionCode":13,"zipUrl":"https://github.com/test/ext/releases/download/v1.3/ext.zip"}
JSON
[ "$("$BIN" repo resolve ext_json)" = "https://github.com/test/ext/releases/download/v1.3/ext.zip" ] || { echo "FAIL json source resolve"; exit 1; }
grep -q 'gh-proxy.com/https://raw.githubusercontent.com/test/ext/update.json' "$T/curl.log" || { echo "FAIL json source not fetched via mirror: $(cat "$T/curl.log")"; exit 1; }
grep -q '^json:https://raw.githubusercontent.com/test/ext/update.json	1.3	13	' "$T/zips.manifests" || { echo "FAIL resolve did not update manifest cache: $(cat "$T/zips.manifests")"; exit 1; }
grep -q '^json:https://raw.githubusercontent.com/test/ext/update.json	1.3	13	https://github.com/test/ext/releases/download/v1.3/ext.zip	[0-9]*	gh-proxy$' "$T/zips.manifests" || { echo "FAIL manifest cache mirror provenance: $(cat "$T/zips.manifests")"; exit 1; }
: > "$T/curl.log"
"$BIN" repo list | grep -q '^ext_json	扩展模块	1.3	Tester	0	2026-12-19	0	来自 json 清单' || { echo "FAIL list did not use updated manifest cache"; exit 1; }
[ ! -s "$T/curl.log" ] || { echo "FAIL repo list hit network after cache update: $(cat "$T/curl.log")"; exit 1; }
U=$("$BIN" repo resolve demo_mod)
[ "$U" = "https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip" ] || { echo "FAIL official resolve: $U"; exit 1; }
# repo-install：官方与本地（zip=、json=）均能后台安装并输出到 poll OUT
run_install(){
  "$BIN" spawn repo-install "$1" "$2" >/dev/null
  JOB_OUT=""; i=0
  while [ $i -lt 80 ]; do
    sleep 0.05
    JOB_OUT=$("$BIN" poll "$2")
    case "$JOB_OUT" in *"JOB done"*) break ;; esac
    i=$((i+1))
  done
  printf '%s\n' "$JOB_OUT" | grep -q "ZIPINSTALL	0	$1	OK" || { echo "FAIL repo-install $1: $JOB_OUT"; exit 1; }
  printf '%s\n' "$JOB_OUT" | grep -q 'ZIPDONE	1	0' || { echo "FAIL repo-install done $1: $JOB_OUT"; exit 1; }
}
run_install demo_mod 777
printf '%s\n' "$JOB_OUT" | grep -q '下载镜像：' || { echo "FAIL demo_mod install not via mirror: $JOB_OUT"; exit 1; }
run_install dualwifi 779
printf '%s\n' "$JOB_OUT" | grep -q 'dualwifi-147-v1.47.zip' || { echo "FAIL dualwifi install zip url: $JOB_OUT"; exit 1; }
run_install ext_json 780
# 非扫描任务 poll 不应回传 ZIPS 段
if printf '%s\n' "$JOB_OUT" | grep -q '^ZIPS$'; then echo "FAIL poll leaked ZIPS in non-scan job"; exit 1; fi
# 失败归因：解析/下载失败输出 DLFAIL，安装失败输出 FAIL（不把下载失败说成安装失败）
"$BIN" spawn repo-install old_mod 781 >/dev/null
JOB_OUT=""; i=0
while [ $i -lt 80 ]; do
  sleep 0.05
  JOB_OUT=$("$BIN" poll 781)
  case "$JOB_OUT" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	old_mod	DLFAIL	' || { echo "FAIL DLFAIL output: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPDONE	0	1' || { echo "FAIL DLFAIL done: $JOB_OUT"; exit 1; }
cp "$T/ksud" "$T/ksud.ok"; printf '#!/bin/sh\nexit 1\n' > "$T/ksud"; chmod +x "$T/ksud"
"$BIN" spawn repo-install demo_mod 782 >/dev/null
JOB_OUT=""; i=0
while [ $i -lt 80 ]; do
  sleep 0.05
  JOB_OUT=$("$BIN" poll 782)
  case "$JOB_OUT" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	demo_mod	FAIL	' || { echo "FAIL install-fail output: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q '下载失败' && { echo "FAIL install-fail mislabeled as download: $JOB_OUT"; exit 1; }
mv "$T/ksud.ok" "$T/ksud"
# 官方缓存损坏：本地索引仍可展示（返回 0，仅告警）；无本地索引时才失败
printf '{"schemaVersion":1,' > "$T/idx"
OUT_BAD=$("$BIN" repo list 2>"$T/err")
grep -q '索引缓存损坏' "$T/err" || { echo "FAIL corrupt warning missing"; exit 1; }
printf '%s\n' "$OUT_BAD" | grep -q '^dualwifi	' || { echo "FAIL locals blocked by corrupt official cache"; exit 1; }
printf '%s\n' "$OUT_BAD" | grep -q '^demo_mod	' && { echo "FAIL official row from corrupt cache"; exit 1; }
mv "$T/root/repo-indexes/author.conf" "$T/author.bak"; mv "$T/root/repo-indexes/extra.conf" "$T/extra.bak"
if "$BIN" repo list >/dev/null 2>&1; then echo "FAIL corrupt cache should fail without locals"; exit 1; fi
mv "$T/author.bak" "$T/root/repo-indexes/author.conf"; mv "$T/extra.bak" "$T/root/repo-indexes/extra.conf"
"$BIN" repo refresh
# 离线：refresh 失败但 list 仍用缓存 + 本地索引
printf '#!/bin/sh\nexit 7\n' > "$T/curl"; chmod +x "$T/curl"
if "$BIN" repo refresh >/dev/null 2>&1; then echo "FAIL offline refresh"; exit 1; fi
"$BIN" repo list | grep -q '^demo_mod	'
# 离线时清单缓存仍保留（refresh 失败不清缓存），json= 条目 resolve 回退缓存地址
"$BIN" repo list | grep -q '^ext_json	扩展模块	1.3	' || { echo "FAIL offline list lost manifest cache"; exit 1; }
[ "$("$BIN" repo resolve ext_json)" = "https://github.com/test/ext/releases/download/v1.3/ext.zip" ] || { echo "FAIL offline json resolve did not fall back to cached zip"; exit 1; }
echo "PASS repo test"
