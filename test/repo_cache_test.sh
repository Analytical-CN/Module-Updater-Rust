#!/bin/sh
# 统一解析缓存兼容：旧版裸 URL（json 源）key 的 5 列缓存读入时自动迁移为 json: 前缀，
# 列表直接读取缓存、零网络。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repocache"; rm -rf "$T"; mkdir -p "$T/root/repo-indexes" "$T/modules" "$T/modules_update"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cat > "$T/root/repo-indexes/author.conf" <<'IDX'
ext_json|扩展模块|1.2|12|json=https://raw.githubusercontent.com/test/ext/update.json|Tester|来自 json 清单|2026-12-19
IDX
cat > "$T/idx" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[{"id":"demo_mod","name":"Demo","summary":"演示","authors":["A"],"tags":[],"metamodule":false,"kind":"module","version":"v1","updatedAt":"2026-12-21T00:00:00Z","stars":1,"url":"zh-CN/modules/demo_mod/"}]}
JSON
# 旧格式：裸 URL key + 5 列（无 mirror 列）
printf 'https://raw.githubusercontent.com/test/ext/update.json\t1.3\t13\thttps://github.com/test/ext/releases/download/v1.3/ext.zip\t1700000000\n' > "$T/zips.manifests"
cat > "$T/curl" <<'EOF'
#!/bin/sh
exit 7
EOF
chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MU_ROOT="$T/root" MU_MODEL=TB322FC \
  MODULES_DIR="$T/modules" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" \
  MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" \
  MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"
OUT=$("$BIN" repo list)
printf '%s\n' "$OUT" | grep -q "^ext_json	扩展模块	1.3	Tester	0	2026-12-19	0	来自 json 清单					local	13		$" || { echo "FAIL legacy bare-url cache not migrated: $OUT"; exit 1; }
# 静态列被缓存覆盖，无缓存时才用静态 1.2/12
[ "$(printf '%s\n' "$OUT" | grep '^demo_mod	' | cut -f1)" = "demo_mod" ]
echo "PASS repo cache test"
