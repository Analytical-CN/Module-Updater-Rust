#!/bin/sh
# 仓库同 id 多变体（zygisksu：官方 Zygisk Next vs 本地 NeoZygisk）：
# 身份 = (id, 归一 name)——同 id 不同名视为两个模块并存；同名同 id 才合并（本地覆盖官方）。
# 已装/待重启按名称归因；仓库安装按 <id>~l~/<id>~o~ 精确选择来源，不装错变体。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/repovariant"; rm -rf "$T"; mkdir -p "$T/modules/zygisksu" "$T/modules_update" "$T/root/repo-indexes" "$T/zips"
cp "$WS/module.prop" "$T/root/module.prop"
printf 'direct|{URL}|3\n' > "$T/root/mirrors.conf"
printf 'auto\n' > "$T/root/mirror.mode"
cat > "$T/root/repo-indexes/community.conf" <<'IDX'
zygisksu|NeoZygisk|v2.4|289|zip=https://example.com/neo-zygisk.zip|JingMatrix|基于 ptrace 的 Zygote 注入实现|2026-12-21
merge_mod|合并模块|v2.0|200|zip=https://example.com/merge.zip|Local|本地同名覆盖官方|2026-12-21
IDX
cat > "$T/idx" <<'JSON'
{"schemaVersion":1,"locale":"zh-CN","modules":[
{"id":"zygisksu","name":"Zygisk Next","summary":"官方 Zygisk 实现","authors":["5ec1cff"],"tags":[],"metamodule":false,"kind":"module","version":"v1.0.0","updatedAt":"2026-12-20T00:00:00Z","stars":99,"url":"zh-CN/modules/zygisksu/"},
{"id":"merge_mod","name":"合并模块","summary":"官方说明","authors":["Up"],"tags":[],"metamodule":false,"kind":"module","version":"v1.0","updatedAt":"2026-12-20T00:00:00Z","stars":1,"url":"zh-CN/modules/merge_mod/"}]}
JSON
printf 'id=zygisksu\nname=Zygisk Next\nversion=v1.0.0\nversionCode=100\n' > "$T/modules/zygisksu/module.prop"
cat > "$T/detail.html" <<'HTML'
<a href="https://github.com/5ec1cff/ZygiskNext/releases/download/v1.0.0/zygisk-next.zip">下载</a>
HTML
cat > "$T/curl.tpl" <<'TPL'
#!/bin/sh
out=''; url=''; head=0; hasw=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -w|-m|--connect-timeout|--speed-limit|--speed-time) shift 2 ;;
    -I) head=1; shift ;;
    -4|-sS|-L|-fLsS|-sS) shift ;;
    http*) url=$1; shift ;;
    *) shift ;;
  esac
done
if [ "$head" = 1 ]; then printf '200 0.010000'; exit 0; fi
case "$url" in
  *modules.kernelsu.org/zh-CN/modules/zygisksu/*) if [ -n "$out" ]; then cp "__T__/detail.html" "$out"; else cat "__T__/detail.html"; fi ;;
  *.zip) if [ -n "$out" ]; then printf 'PK\003\004' > "$out"; else printf 'PK\003\004'; fi ;;
  *) exit 22 ;;
esac
printf '\n__MU_PROBE__200 0.010000'
TPL
sed "s|__T__|$T|g" "$T/curl.tpl" > "$T/curl"; chmod +x "$T/curl"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export CURL="$T/curl" MU_REPO_INDEX="$T/idx" MU_REPO_ZIP="$T/zips/repo-zips" MU_ROOT="$T/root" MU_MODEL=TB322FC \
  MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" KSUD="$T/ksud" MU_TMP_BASE="$T/tmpmu" \
  MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  MU_STREAM="$T/stream" MU_ZIPS="$T/scan.zips" MU_ZIPSTATE="$T/zipstate" MU_INSTSTATE="$T/inststate"

# 1) 已装官方 Zygisk Next：官方 Zygisk Next 与本地 NeoZygisk 两行并存，状态按名称归因
OUT=$("$BIN" repo list)
printf '%s\n' "$OUT" | grep -q '^merge_mod	合并模块	v2.0	Local' || { echo "FAIL same id+name merge local override: $OUT"; exit 1; }
[ "$(printf '%s\n' "$OUT" | grep -c '^merge_mod	')" = "1" ] || { echo "FAIL merged module duplicated official: $OUT"; exit 1; }
[ "$(printf '%s\n' "$OUT" | grep -c '^zygisksu	')" = "2" ] || { echo "FAIL zygisksu variants should both show: $OUT"; exit 1; }
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="Zygisk Next" { if ($9!="v1.0.0" || $10!="100" || $11!="" || $13!="" || $15!="") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL official Zygisk Next installed attribution: $OUT"; exit 1; }
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="NeoZygisk" { if ($9!="" || $10!="" || $11!="" || $13!="local" || $14!="289" || $15!="Zygisk Next" || $16!="") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL local NeoZygisk conflict attribution: $OUT"; exit 1; }

# 2) 暂存 NeoZygisk：本地行显示待重启，官方行保留已装并提示同 id 待重启
mkdir -p "$T/modules_update/zygisksu"
printf 'id=zygisksu\nname=NeoZygisk\nversion=v2.4\nversionCode=289\n' > "$T/modules_update/zygisksu/module.prop"
OUT=$("$BIN" repo list)
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="NeoZygisk" { if ($11!="v2.4" || $12!="289" || $9!="" || $15!="Zygisk Next") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL staged NeoZygisk row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="Zygisk Next" { if ($9!="v1.0.0" || $10!="100" || $11!="" || $16!="NeoZygisk") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL official row otherStaged attribution: $OUT"; exit 1; }

# 3) 已换成 NeoZygisk：本地行已装、官方行标注同 id 已装 NeoZygisk
printf 'id=zygisksu\nname=NeoZygisk\nversion=v2.4\nversionCode=289\n' > "$T/modules/zygisksu/module.prop"
rm -rf "$T/modules_update/zygisksu"
OUT=$("$BIN" repo list)
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="NeoZygisk" { if ($9!="v2.4" || $10!="289" || $15!="") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL installed NeoZygisk row: $OUT"; exit 1; }
printf '%s\n' "$OUT" | awk -F'\t' '$1=="zygisksu" && $2=="Zygisk Next" { if ($9!="" || $15!="NeoZygisk") exit 1; found++ } END { if (found!=1) exit 1 }' || { echo "FAIL official row otherInst after swap: $OUT"; exit 1; }

# 4) 选择解析：旧 CLI Auto 本地优先；带名称/来源选择精确到变体
[ "$("$BIN" repo resolve zygisksu)" = "https://example.com/neo-zygisk.zip" ] || { echo "FAIL auto resolve should pick local"; exit 1; }
[ "$("$BIN" repo resolve merge_mod)" = "https://example.com/merge.zip" ] || { echo "FAIL merged resolve should pick local"; exit 1; }

# 5) 仓库安装变体选择：~l~ 本地 NeoZygisk / ~o~ 官方 Zygisk Next / 缺失本地名拒绝
run_install(){
  "$BIN" spawn repo-install "$1" "$2" >/dev/null
  JOB_OUT=""; i=0
  while [ $i -lt 100 ]; do
    sleep 0.05
    JOB_OUT=$("$BIN" poll "$2")
    case "$JOB_OUT" in *"JOB done"*) break ;; esac
    i=$((i+1))
  done
}
run_install 'zygisksu~l~TmVvWnlnaXNr' 901
printf '%s\n' "$JOB_OUT" | grep -q '下载地址：https://example.com/neo-zygisk.zip' || { echo "FAIL local variant zip url: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	zygisksu	OK' || { echo "FAIL local variant install: $JOB_OUT"; exit 1; }
run_install 'zygisksu~o~WnlnaXNrIE5leHQ=' 902
printf '%s\n' "$JOB_OUT" | grep -q '下载地址：https://github.com/5ec1cff/ZygiskNext/releases/download/v1.0.0/zygisk-next.zip' || { echo "FAIL official variant zip url: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	zygisksu	OK' || { echo "FAIL official variant install: $JOB_OUT"; exit 1; }
run_install 'zygisksu~l~TWlzc2luZ05hbWU=' 903
printf '%s\n' "$JOB_OUT" | grep -q 'ZIPINSTALL	0	zygisksu	DLFAIL' || { echo "FAIL missing local variant should DLFAIL: $JOB_OUT"; exit 1; }
printf '%s\n' "$JOB_OUT" | grep -q '本地索引未找到模块' || { echo "FAIL missing local variant reason: $JOB_OUT"; exit 1; }
# 6) 旧参数形式兼容（自动本地优先）
run_install zygisksu 904
printf '%s\n' "$JOB_OUT" | grep -q '下载地址：https://example.com/neo-zygisk.zip' || { echo "FAIL legacy param auto local: $JOB_OUT"; exit 1; }
echo "PASS repo variant test"
