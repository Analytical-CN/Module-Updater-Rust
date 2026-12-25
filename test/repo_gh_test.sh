#!/bin/sh
# 本地索引 gh=<owner>/<repo> 源：无 updateJson 的 GitHub 仓库按最新 Release 自动刷新。
# 覆盖：资产择优（排除 debug/ko）、只取标签与 zip 地址不下载资产、动态镜像展开原址、
# 列表零网络、静态版本列仅在标签一致时兜底、新 Release 刷新、离线缓存回退。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repogh"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules" "$T/modules_update"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'gh-proxy|https://gh-proxy.com/{URL}|3\ngh-proxy-org|https://gh-proxy.org/{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cat > "$T/root/repo-indexes/no-updatejson-github.conf" <<'IDX'
lkm_test|LKM 测试|ver2.0.0 (179)|179|gh=testowner/lkmrepo|Tester|无清单模块 A|2026-12-21
zn_test|审计补丁|v1.2.0 (18)|18|gh=testowner/znrepo|Tester|无清单模块 B|2026-12-21
bad_gh|坏索引|1|1|gh=not-a-repo|X|应被忽略|2026-12-21
IDX
cat > "$T/lkm_release.json" <<'JSON'
{"tag_name":"ver2.0.0","published_at":"2026-12-20T12:00:00Z","assets":[
 {"name":"susfs_guard_lkm-android13-5.15.ko","browser_download_url":"https://github.com/testowner/lkmrepo/releases/download/ver2.0.0/susfs_guard_lkm-android13-5.15.ko"},
 {"name":"susfs_guard_lkm-module-v2.0.0-arm64-debug.zip","browser_download_url":"https://github.com/testowner/lkmrepo/releases/download/ver2.0.0/debug.zip"},
 {"name":"susfs_guard_lkm-module-v2.0.0-arm64.zip","browser_download_url":"https://github.com/testowner/lkmrepo/releases/download/ver2.0.0/susfs_guard_lkm-module-v2.0.0-arm64.zip"}]}
JSON
cat > "$T/zn_release.json" <<'JSON'
{"tag_name":"v1.2.0","published_at":"2026-12-21T00:00:00Z","assets":[
 {"name":"ZN---Audit-Patch-v1.2.0-18-release.zip","browser_download_url":"https://github.com/testowner/znrepo/releases/download/v1.2.0/ZN---Audit-Patch-v1.2.0-18-release.zip"}]}
JSON
cat > "$T/index.json" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[
{"id":"demo_mod","name":"Demo","summary":"演示","authors":["A"],"tags":[],"metamodule":false,"kind":"module","version":"v1","updatedAt":"2026-12-21T00:00:00Z","stars":1,"url":"zh-CN/modules/demo_mod/"}]}
JSON
cat > "$T/curl.tpl" <<'TPL'
#!/bin/sh
out=''; url=''; head=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w|-m|--connect-timeout|--speed-limit|--speed-time|-H) shift 2 ;;
    -I) head=1; shift ;;
    -4|-fLsS|-sS|-L|-f|-sS) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
[ -n "$CURL_LOG" ] && printf '%s\n' "$url" >> "$CURL_LOG"
if [ "$head" = 1 ]; then printf '200 0.010000'; exit 0; fi
emit(){ if [ -n "$out" ]; then cp "$1" "$out"; else cat "$1"; fi; }
case "$url" in
  *search/zh-CN.json) emit "__T__/index.json" ;;
  *api.github.com/repos/testowner/lkmrepo/releases/latest*) emit "__T__/lkm_release.json" ;;
  *api.github.com/repos/testowner/znrepo/releases/latest*) emit "__T__/zn_release.json" ;;
  *) exit 22 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" CURL_LOG="$T/curl.log" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MU_ROOT="$T/root" MU_MODEL=TB322FC \
  MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" \
  MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" \
  MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"

: > "$T/curl.log"
"$BIN" repo refresh
# gh 清单缓存：key=gh:owner/repo，version=Release tag，versionCode 留空（不下载资产），
# zipUrl=排除 debug/ko 后选出的 zip 资产原址；刷新全过程不请求 releases/download
grep -q "^gh:testowner/lkmrepo	ver2.0.0		https://github.com/testowner/lkmrepo/releases/download/ver2.0.0/susfs_guard_lkm-module-v2.0.0-arm64.zip	" "$T/zips.manifests" || { echo "FAIL lkm gh cache: $(cat "$T/zips.manifests")"; exit 1; }
grep -q "^gh:testowner/znrepo	v1.2.0		https://github.com/testowner/znrepo/releases/download/v1.2.0/ZN---Audit-Patch-v1.2.0-18-release.zip	" "$T/zips.manifests" || { echo "FAIL zn gh cache: $(cat "$T/zips.manifests")"; exit 1; }
grep -q 'gh-proxy.com/https://api.github.com/repos/testowner/lkmrepo/releases/latest' "$T/curl.log" || { echo "FAIL gh api not via dynamic mirror: $(cat "$T/curl.log")"; exit 1; }
grep -q '/releases/download/' "$T/curl.log" && { echo "FAIL refresh downloaded release asset: $(cat "$T/curl.log")"; exit 1; }
# 统一缓存 schema：固定 6 列（key/version/versionCode/zipUrl/fetched/mirror）
awk -F"\t" 'NF!=6 { bad=1 } END { exit bad }' "$T/zips.manifests" || { echo "FAIL gh cache columns: $(cat "$T/zips.manifests")"; exit 1; }

# 列表只读缓存（零网络）：标签与索引静态版本一致时回退静态 versionCode
: > "$T/curl.log"
OUT=$("$BIN" repo list)
[ ! -s "$T/curl.log" ] || { echo "FAIL repo list hit network: $(cat "$T/curl.log")"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^lkm_test	LKM 测试	ver2.0.0	Tester	0	2026-12-21	0	无清单模块 A					local	179		$" || { echo "FAIL lkm list row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q "^zn_test	审计补丁	v1.2.0	Tester	0	2026-12-21	0	无清单模块 B					local	18		$" || { echo "FAIL zn list row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | grep -q '^bad_gh	' && { echo "FAIL bad gh repo accepted"; exit 1; }
# resolve：实时取最新 Release 地址（经镜像），不下载资产
: > "$T/curl.log"
[ "$("$BIN" repo resolve lkm_test)" = "https://github.com/testowner/lkmrepo/releases/download/ver2.0.0/susfs_guard_lkm-module-v2.0.0-arm64.zip" ] || { echo "FAIL gh resolve"; exit 1; }
grep -q 'api.github.com/repos/testowner/lkmrepo/releases/latest' "$T/curl.log" || { echo "FAIL gh resolve api not called"; exit 1; }
grep -q '/releases/download/' "$T/curl.log" && { echo "FAIL gh resolve downloaded asset unnecessarily: $(cat "$T/curl.log")"; exit 1; }
# 新 Release：刷新缓存新标签/新 zip 地址；标签不再匹配静态列，列表清空 versionCode 避免误判降级
cat > "$T/lkm_release.json" <<'JSON'
{"tag_name":"ver2.1.0","published_at":"2026-12-21T08:00:00Z","assets":[
 {"name":"susfs_guard_lkm-module-v2.1.0-arm64.zip","browser_download_url":"https://github.com/testowner/lkmrepo/releases/download/ver2.1.0/susfs_guard_lkm-module-v2.1.0-arm64.zip"}]}
JSON
: > "$T/curl.log"
"$BIN" repo refresh
grep -q "^gh:testowner/lkmrepo	ver2.1.0		https://github.com/testowner/lkmrepo/releases/download/ver2.1.0/susfs_guard_lkm-module-v2.1.0-arm64.zip	" "$T/zips.manifests" || { echo "FAIL gh cache not updated: $(cat "$T/zips.manifests")"; exit 1; }
grep -q '/releases/download/' "$T/curl.log" && { echo "FAIL new release refresh downloaded asset: $(cat "$T/curl.log")"; exit 1; }
: > "$T/curl.log"
"$BIN" repo list | grep -q "^lkm_test	LKM 测试	ver2.1.0	Tester	0	2026-12-21	0	无清单模块 A					local			$" || { echo "FAIL list not using new cache / stale code not cleared"; exit 1; }
[ ! -s "$T/curl.log" ] || { echo "FAIL list hit network after bump"; exit 1; }
# 离线：refresh 失败但列表/解析仍用缓存
printf '#!/bin/sh\nexit 7\n' > "$T/curl"; chmod +x "$T/curl"
if "$BIN" repo refresh >/dev/null 2>&1; then echo "FAIL offline refresh should fail"; exit 1; fi
"$BIN" repo list | grep -q "^lkm_test	LKM 测试	ver2.1.0	Tester	0	2026-12-21	0	无清单模块 A					local			$" || { echo "FAIL offline list lost gh cache"; exit 1; }
[ "$("$BIN" repo resolve lkm_test)" = "https://github.com/testowner/lkmrepo/releases/download/ver2.1.0/susfs_guard_lkm-module-v2.1.0-arm64.zip" ] || { echo "FAIL offline resolve did not fall back to cached gh zip"; exit 1; }
echo "PASS repo gh test"
