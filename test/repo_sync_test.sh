#!/bin/sh
# 本地索引自动同步（mu repo sync）：MMA 清单补 module.prop + update.json 探测生成自动索引，
# KernelSU 官方清单同步刷新；快照就绪后对应随包索引（magisk-alt/magisk-official）权威覆盖；
# 可选 GitHub Token 时同步 Magisk-Modules-Repo（MMR）；覆盖状态查询/手动调度/锁/增量/失败保留。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/reposync"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules" "$T/modules_update"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"

cat > "$T/root/repo-indexes/community.conf" <<'IDX'
dup_mma|社区模块|1.0|10|json=https://raw.githubusercontent.com/example/dup/update.json|A|社区精选（同 id 与 MMA 冲突）|2026-01-01
mmr_dup|社区占用|1.0|10|json=https://raw.githubusercontent.com/example/mmr_dup/update.json|A|社区精选（同 id 与 MMR 冲突）|2026-01-01
IDX
# 静态 seed：old_mma 是旧名（上游改名/改版本后应被自动索引权威隐藏）；gone_mma 上游已删除
cat > "$T/root/repo-indexes/magisk-alt.conf" <<'IDX'
old_mma|MMA 旧名|v1.0|10|json=https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/old_mma/main/update.json|A|旧简介|2026-01-01
gone_mma|已下架|v1|1|json=https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/gone_mma/main/update.json|A|旧静态残留|2026-01-01
IDX
cat > "$T/root/repo-indexes/magisk-official.conf" <<'IDX'
mmr_static|MMR 静态旧名|v1||gh=Magisk-Modules-Repo/mmr_static|Magisk-Modules-Repo|旧静态|2026-01-01
IDX

cat > "$T/mma.json" <<'JSON'
{"modules":[
 {"id":"old_mma","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/old_mma/main/module.prop"},
 {"id":"new_mma","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/new_mma/main/module.prop"},
 {"id":"noup_mma","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/noup_mma/main/module.prop"},
 {"id":"bad_mma","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/bad_mma/main/module.prop"},
 {"id":"dup_mma","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/dup_mma/main/module.prop"}
]}
JSON
cat > "$T/old.prop" <<'PROP'
id=old_mma
name=MMA 旧模块
version=v2.0
versionCode=20
author=AuthorA
description=Updated | desc with pipe
PROP
cat > "$T/new.prop" <<'PROP'
id=new_mma
name=MMA 新模块
version=v1.0
versionCode=5
PROP
cat > "$T/noup.prop" <<'PROP'
id=noup_mma
name=No Update
version=1.0
versionCode=1
author=N
description=no manifest
PROP
cat > "$T/bad.prop" <<'PROP'
id=bad_mma
name=Bad Update
version=1.0
versionCode=1
author=B
description=invalid manifest zipUrl empty
PROP
cat > "$T/bad_update.json" <<'JSON'
{"version":"1.0","versionCode":1,"zipUrl":""}
JSON
cat > "$T/old_update.json" <<'JSON'
{"version":"v2.0","versionCode":20,"zipUrl":"https://github.com/x/y/releases/download/v2.0/old.zip"}
JSON
cat > "$T/new_update.json" <<'JSON'
{"version":"v1.0","versionCode":5,"zipUrl":"https://github.com/x/y/releases/download/v1.0/new.zip"}
JSON
cat > "$T/index.json" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[{"id":"official_mod","name":"官方模块","summary":"x","authors":["A"],"tags":[],"metamodule":false,"kind":"module","version":"1.0","updatedAt":"2026-12-21T00:00:00Z","stars":1,"url":"zh-CN/modules/official_mod/"}]}
JSON
cat > "$T/org1.json" <<'JSON'
[{"name":"mmr_a","pushed_at":"2026-12-20T00:00:00Z","description":"desc | mmr"},
 {"name":"mmr_static","pushed_at":"2026-12-19T00:00:00Z","description":"static repo"},
 {"name":"mmr_dup","pushed_at":"2026-12-19T00:00:00Z","description":"dup"},
 {"name":"mmr_404","pushed_at":"2026-12-18T00:00:00Z","description":"missing release"}]
JSON
printf '[]\n' > "$T/org2.json"
cat > "$T/mmr_a_rel.json" <<'JSON'
{"tag_name":"v9.9","published_at":"2026-12-20T10:00:00Z","assets":[
 {"name":"mmr_a-v9.9.zip","browser_download_url":"https://github.com/Magisk-Modules-Repo/mmr_a/releases/download/v9.9/mmr_a-v9.9.zip"}]}
JSON
cat > "$T/mmr_static_rel.json" <<'JSON'
{"tag_name":"v2.0","published_at":"2026-12-20T11:00:00Z","assets":[
 {"name":"mmr_static-v2.0.zip","browser_download_url":"https://github.com/Magisk-Modules-Repo/mmr_static/releases/download/v2.0/mmr_static-v2.0.zip"}]}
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
  *search/zh-CN.json) emit "__T__/index.json" ;;
  *json/main/modules.json) emit "__T__/mma.json" ;;
  */old_mma/main/module.prop) emit "__T__/old.prop" ;;
  */old_mma/main/update.json) emit "__T__/old_update.json" ;;
  */new_mma/main/module.prop) emit "__T__/new.prop" ;;
  */new_mma/master/update.json) emit "__T__/new_update.json" ;;
  */noup_mma/main/module.prop) emit "__T__/noup.prop" ;;
  */bad_mma/main/module.prop) emit "__T__/bad.prop" ;;
  */bad_mma/main/update.json|*/bad_mma/master/update.json) emit "__T__/bad_update.json" ;;
  *api.github.com/orgs/Magisk-Modules-Repo/repos?per_page=100\&page=1*) emit "__T__/org1.json" ;;
  *api.github.com/orgs/Magisk-Modules-Repo/repos?per_page=100\&page=2*) emit "__T__/org2.json" ;;
  *api.github.com/repos/Magisk-Modules-Repo/mmr_a/releases/latest) emit "__T__/mmr_a_rel.json" ;;
  *api.github.com/repos/Magisk-Modules-Repo/mmr_static/releases/latest) emit "__T__/mmr_static_rel.json" ;;
  *) printf '\n__MU_PROBE__404 0.010000'; exit 0 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" CURL_LOG="$T/curl.log" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MU_REPO_AUTO="$T/repo-auto" \
  MU_REPO_AUTO_MMR="$T/repo-auto-mmr" \
  MU_ROOT="$T/root" MU_MODEL=TB322FC MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" \
  MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate" \
  MU_LOCK_DIR="$T/lock"

# 1) 冷启动：状态无记录 → 非阻塞调度（SYNC scheduled），后台子进程完成同步
OUT=$("$BIN" repo sync status)
[ "$OUT" = "SYNC fetched=0 count=0 mmr=0 mmr_err=0 running=0" ] || { echo "FAIL initial status: $OUT"; exit 1; }
OUT=$("$BIN" repo sync 43200)
[ "$OUT" = "SYNC scheduled" ] || { echo "FAIL cold sync should schedule: $OUT"; exit 1; }
i=0
while [ $i -lt 100 ]; do
  [ -f "$T/repo-auto.meta" ] && grep -q '^fetched=' "$T/repo-auto.meta" 2>/dev/null && break
  i=$((i+1)); sleep 0.1
done
[ -f "$T/repo-auto" ] || { echo "FAIL auto index not written"; exit 1; }
[ -f "$T/repo-auto.state" ] || { echo "FAIL auto state not written"; exit 1; }
grep -q '^old_mma|MMA 旧模块|v2.0|20|json=https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/old_mma/main/update.json|AuthorA|MMA 社区替代库收录：Updated / desc with pipe|2023-11-28$' "$T/repo-auto" \
  || { echo "FAIL old_mma auto line: $(cat "$T/repo-auto")"; exit 1; }
grep -q '^new_mma|MMA 新模块|v1.0|5|json=https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/new_mma/master/update.json|MMA|MMA 社区替代库收录：见仓库主页|2023-11-28$' "$T/repo-auto" \
  || { echo "FAIL new_mma auto line: $(cat "$T/repo-auto")"; exit 1; }
grep -q '^noup_mma|' "$T/repo-auto" && { echo "FAIL noup_mma should be skipped"; exit 1; }
grep -q '^dup_mma|' "$T/repo-auto" && { echo "FAIL dup_mma should be skipped"; exit 1; }
grep -q '^bad_mma|' "$T/repo-auto" && { echo "FAIL bad_mma should be skipped (invalid manifest)"; exit 1; }
grep -q 'dup_mma' "$T/curl.log" && { echo "FAIL dup_mma should not be fetched: $(cat "$T/curl.log")"; exit 1; }
# 官方索引同步刷新
grep -q 'official_mod' "$T/idx" || { echo "FAIL official index not refreshed"; exit 1; }
# 状态输出：fetched 写入 / MMA 收录 2 条 / 未配置 token 时 mmr=0
sleep 0.1
OUT=$("$BIN" repo sync status)
echo "$OUT" | grep -q ' count=2 mmr=0 mmr_err=0 running=0$' || { echo "FAIL status after cold sync: $OUT"; exit 1; }
echo "$OUT" | grep -q '^SYNC fetched=[1-9][0-9]* ' || { echo "FAIL status fetched missing: $OUT"; exit 1; }
# 列表：MMA 权威覆盖（静态 magisk-alt 整份隐藏）；new_mma 出现；noup/dup/bad/gone 不出现
"$BIN" repo list > "$T/list.out"
[ "$(grep -c '^old_mma	' "$T/list.out")" = "1" ] || { echo "FAIL old_mma should appear once: $(grep old_mma "$T/list.out")"; exit 1; }
grep -q '^old_mma	MMA 旧模块	v2.0	AuthorA' "$T/list.out" || { echo "FAIL list old_mma auto row: $(grep old_mma "$T/list.out")"; exit 1; }
grep -q 'MMA 旧名' "$T/list.out" && { echo "FAIL static magisk-alt row should be superseded"; exit 1; }
grep -q '^gone_mma	' "$T/list.out" && { echo "FAIL gone_mma static stale row should be hidden"; exit 1; }
grep -q '^new_mma	MMA 新模块	v1.0	MMA' "$T/list.out" || { echo "FAIL list new_mma missing"; exit 1; }
grep -q '^noup_mma	' "$T/list.out" && { echo "FAIL list should not contain noup_mma"; exit 1; }
grep -q '^dup_mma	社区模块' "$T/list.out" || { echo "FAIL list community dup_mma missing"; exit 1; }
grep -q '^official_mod	' "$T/list.out" || { echo "FAIL list official_mod missing"; exit 1; }
grep -q '^mmr_static	MMR 静态旧名' "$T/list.out" || { echo "FAIL static magisk-official should show without token"; exit 1; }

# 2) 新鲜期：直接 SYNC fresh
OUT=$("$BIN" repo sync 43200)
[ "$OUT" = "SYNC fresh" ] || { echo "FAIL fresh sync: $OUT"; exit 1; }

# 3) 增量：last_update 未变不重复请求（仅官方索引 + MMA 清单 2 个请求）
MD5_BEFORE=$(md5sum "$T/repo-auto" | cut -d' ' -f1)
: > "$T/curl.log"
"$BIN" repo sync --run 0
[ "$(wc -l < "$T/curl.log" | tr -d ' ')" = "2" ] || { echo "FAIL incremental should only fetch index+manifest: $(cat "$T/curl.log")"; exit 1; }
grep -q 'module.prop\|update.json' "$T/curl.log" && { echo "FAIL incremental refetched unchanged repo: $(cat "$T/curl.log")"; exit 1; }
[ "$(md5sum "$T/repo-auto" | cut -d' ' -f1)" = "$MD5_BEFORE" ] || { echo "FAIL auto index changed on incremental"; exit 1; }

# 4) 上游变化：仅变化的仓库重新拉取并更新自动索引
sed -i 's/"id":"old_mma","last_update":1701132905000/"id":"old_mma","last_update":1702000000000/' "$T/mma.json"
sed -i 's/^version=v2.0$/version=v3.0/; s/^versionCode=20$/versionCode=30/' "$T/old.prop"
printf '{"version":"v3.0","versionCode":30,"zipUrl":"https://github.com/x/y/releases/download/v3.0/old.zip"}\n' > "$T/old_update.json"
: > "$T/curl.log"
"$BIN" repo sync --run 0
grep -q '^old_mma|MMA 旧模块|v3.0|30|' "$T/repo-auto" || { echo "FAIL changed repo not updated: $(cat "$T/repo-auto")"; exit 1; }
grep -q 'old_mma/main/module.prop' "$T/curl.log" || { echo "FAIL changed repo not refetched"; exit 1; }
grep -q 'new_mma/main/module.prop' "$T/curl.log" && { echo "FAIL unchanged repo refetched: $(cat "$T/curl.log")"; exit 1; }

# 5) --run 在新鲜期内不请求网络；锁被占用时 --run 直接退出、非 run 返回 SYNC running
: > "$T/curl.log"
"$BIN" repo sync --run 43200
[ -s "$T/curl.log" ] && { echo "FAIL fresh --run should not fetch: $(cat "$T/curl.log")"; exit 1; }
mkdir -p "$T/lock.sync"
printf '%s %s\n' "$$" "$(date +%s)" > "$T/lock.sync/owner"
rm -f "$T/repo-auto.meta"
OUT=$("$BIN" repo sync 43200)
[ "$OUT" = "SYNC running" ] || { echo "FAIL held lock should report running: $OUT"; exit 1; }
: > "$T/curl.log"
"$BIN" repo sync --run 0
[ -s "$T/curl.log" ] && { echo "FAIL locked --run should not fetch: $(cat "$T/curl.log")"; exit 1; }
rm -rf "$T/lock.sync"

# 6) 可选 GitHub Token：未配置 → 配置校验/权限/不回显 → MMR 自动同步（增量按 pushed_at）
OUT=$("$BIN" repo token)
[ "$OUT" = "TOKEN none" ] || { echo "FAIL token initial status: $OUT"; exit 1; }
"$BIN" repo token set short >/dev/null 2>&1 && { echo "FAIL short token should be rejected"; exit 1; }
TOK="ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
OUT=$("$BIN" repo token set "$TOK")
[ "$OUT" = "TOKEN set" ] || { echo "FAIL token set output: $OUT"; exit 1; }
[ "$(stat -c %a "$T/root/github_token")" = "600" ] || { echo "FAIL token file mode not 600"; exit 1; }
OUT=$("$BIN" repo token)
[ "$OUT" = "TOKEN set" ] || { echo "FAIL token status after set: $OUT"; exit 1; }
echo "$OUT" | grep -q "$TOK" && { echo "FAIL token value leaked in status"; exit 1; }
: > "$T/curl.log"
"$BIN" repo sync --run 0
[ -f "$T/repo-auto-mmr" ] && [ -f "$T/repo-auto-mmr.state" ] || { echo "FAIL mmr auto files missing"; exit 1; }
grep -q '^mmr_a|mmr_a|v9.9||gh=Magisk-Modules-Repo/mmr_a|Magisk-Modules-Repo|Magisk 官方旧仓库：desc / mmr|2026-12-20$' "$T/repo-auto-mmr" \
  || { echo "FAIL mmr_a row: $(cat "$T/repo-auto-mmr")"; exit 1; }
grep -q '^mmr_static|mmr_static|v2.0||gh=Magisk-Modules-Repo/mmr_static|Magisk-Modules-Repo|旧静态|2026-12-20$' "$T/repo-auto-mmr" \
  || { echo "FAIL mmr_static row (curated summary): $(cat "$T/repo-auto-mmr")"; exit 1; }
grep -q '^mmr_404|' "$T/repo-auto-mmr" && { echo "FAIL mmr_404 should be skipped"; exit 1; }
grep -q '^mmr_dup|' "$T/repo-auto-mmr" && { echo "FAIL mmr_dup should be skipped (dup id)"; exit 1; }
grep -q 'mmr_dup/releases/latest' "$T/curl.log" && { echo "FAIL mmr_dup should not fetch release"; exit 1; }
grep -q 'mmr_404/releases/latest' "$T/curl.log" || { echo "FAIL mmr_404 should probe release once"; exit 1; }
grep -q "$TOK" "$T/curl.log" && { echo "FAIL token leaked into request log"; exit 1; }
grep -q '^mmr=2$' "$T/repo-auto.meta" && grep -q '^mmr_err=0$' "$T/repo-auto.meta" || { echo "FAIL meta mmr fields: $(cat "$T/repo-auto.meta")"; exit 1; }
OUT=$("$BIN" repo sync status)
echo "$OUT" | grep -q ' count=2 mmr=2 mmr_err=0 running=0$' || { echo "FAIL status with mmr: $OUT"; exit 1; }
"$BIN" repo list > "$T/list2.out"
grep -q '^mmr_a	mmr_a	v9.9	Magisk-Modules-Repo' "$T/list2.out" || { echo "FAIL list mmr_a missing"; exit 1; }
[ "$(grep -c '^mmr_static	' "$T/list2.out")" = "1" ] || { echo "FAIL list mmr_static should appear once"; exit 1; }
grep -q '^mmr_static	mmr_static	v2.0	Magisk-Modules-Repo' "$T/list2.out" || { echo "FAIL list mmr_static auto row: $(grep mmr_static "$T/list2.out")"; exit 1; }
grep -q 'MMR 静态旧名' "$T/list2.out" && { echo "FAIL static magisk-official row should be superseded"; exit 1; }
grep -q '^mmr_404	' "$T/list2.out" && { echo "FAIL list should not contain mmr_404"; exit 1; }

# MMR 增量：pushed_at 未变只拉组织清单，不重复拉 releases/latest
MD5_MMR=$(md5sum "$T/repo-auto-mmr" | cut -d' ' -f1)
: > "$T/curl.log"
"$BIN" repo sync --run 0
grep -q 'releases/latest' "$T/curl.log" && { echo "FAIL mmr incremental refetched release: $(cat "$T/curl.log")"; exit 1; }
grep -q 'orgs/Magisk-Modules-Repo/repos?per_page=100&page=1' "$T/curl.log" || { echo "FAIL mmr should still list org repos"; exit 1; }
[ "$(md5sum "$T/repo-auto-mmr" | cut -d' ' -f1)" = "$MD5_MMR" ] || { echo "FAIL mmr auto changed on incremental"; exit 1; }

# MMR 上游变化：仅变化仓库重拉 release
sed -i 's/"name":"mmr_a","pushed_at":"2026-12-20T00:00:00Z"/"name":"mmr_a","pushed_at":"2026-12-21T00:00:00Z"/' "$T/org1.json"
sed -i 's/"tag_name":"v9.9"/"tag_name":"v10.0"/; s/mmr_a-v9.9.zip/mmr_a-v10.0.zip/g' "$T/mmr_a_rel.json"
: > "$T/curl.log"
"$BIN" repo sync --run 0
grep -q '^mmr_a|mmr_a|v10.0||gh=Magisk-Modules-Repo/mmr_a|' "$T/repo-auto-mmr" || { echo "FAIL mmr changed repo not updated: $(cat "$T/repo-auto-mmr")"; exit 1; }
grep -q 'mmr_a/releases/latest' "$T/curl.log" || { echo "FAIL mmr changed repo not refetched"; exit 1; }
grep -q 'mmr_static/releases/latest' "$T/curl.log" && { echo "FAIL mmr unchanged repo refetched: $(cat "$T/curl.log")"; exit 1; }

# 清除 Token：删除 MMR 快照并回退静态 magisk-official 种子
OUT=$("$BIN" repo token clear)
[ "$OUT" = "TOKEN cleared" ] || { echo "FAIL token clear output: $OUT"; exit 1; }
[ -f "$T/repo-auto-mmr" ] || [ -f "$T/repo-auto-mmr.state" ] && { echo "FAIL mmr cache should be removed on clear"; exit 1; }
OUT=$("$BIN" repo token)
[ "$OUT" = "TOKEN none" ] || { echo "FAIL token status after clear: $OUT"; exit 1; }
"$BIN" repo list > "$T/list3.out"
grep -q '^mmr_static	MMR 静态旧名' "$T/list3.out" || { echo "FAIL static magisk-official not restored after clear"; exit 1; }
grep -q '^mmr_a	' "$T/list3.out" && { echo "FAIL mmr_a should vanish after clear"; exit 1; }

# 7) 网络失败（MMA 清单 404）：不写/不更新 meta，下次重试；旧自动索引保留
cp "$T/repo-auto" "$T/repo-auto.keep"
rm -f "$T/repo-auto.meta"
mv "$T/mma.json" "$T/mma.json.off"
: > "$T/curl.log"
OUT=$("$BIN" repo sync 43200)
[ "$OUT" = "SYNC scheduled" ] || { echo "FAIL missing meta should schedule: $OUT"; exit 1; }
i=0
while [ $i -lt 100 ]; do
  [ -d "$T/lock.sync" ] && break
  i=$((i+1)); sleep 0.1
done
sleep 0.4
[ -f "$T/repo-auto.meta" ] && { echo "FAIL failed sync should not write meta"; exit 1; }
cmp -s "$T/repo-auto" "$T/repo-auto.keep" || { echo "FAIL failed sync should keep old auto index"; exit 1; }
echo "PASS repo sync test"
