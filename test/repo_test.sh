#!/bin/sh
# 官方仓库索引：刷新/列表/详情页解析/缓存与错误（假 curl + 夹具）。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repotest"; rm -rf "$T"; mkdir -p "$T/modules/demo_mod"
printf 'id=demo_mod\nname=Demo\nversion=1.0\nversionCode=5\n' > "$T/modules/demo_mod/module.prop"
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
out=''; url=''
while [ $# -gt 0 ]; do
  case "$1" in -o) out=$2; shift 2;; -fLsS|-sS) shift;; -m) shift 2;;
    http*) url=$1; shift;; *) shift;; esac
done
case "$url" in
  *search/zh-CN.json) cp "__T__/index.json" "$out" ;;
  *modules/demo_mod/) cp "__T__/detail.html" "$out" ;;
  *) exit 22 ;;
esac
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
export CURL="$T/curl" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips" MODULES_DIR="$T/modules"
"$BIN" repo refresh
OUT=$("$BIN" repo list)
echo "$OUT" | grep -q "^demo_mod	演示模块	v2.0	A,B	42	2026-12-18T00:00:00Z	0	一行 简介<script>	1.0	5$"
echo "$OUT" | grep -q "^meta_x	Meta	1	C	1	2026-12-01T00:00:00Z	1	元"
U=$("$BIN" repo resolve demo_mod)
[ "$U" = "https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip" ] || { echo "FAIL resolve: $U"; exit 1; }
printf '{"schemaVersion":1,' > "$T/idx"
if "$BIN" repo list >/dev/null 2>"$T/err"; then echo FAIL bad cache; exit 1; fi
grep -q '损坏' "$T/err"
"$BIN" repo refresh
rm -f "$T/curl"; printf '#!/bin/sh\nexit 7\n' > "$T/curl"; chmod +x "$T/curl"
if "$BIN" repo refresh >/dev/null 2>&1; then echo FAIL offline refresh; exit 1; fi
"$BIN" repo list | grep -q "^demo_mod"
echo "PASS repo test"
