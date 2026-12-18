#!/bin/sh
# 待重启脏状态：真实 modules_update/module.prop 才算；删除暂存内容后 status/缓存实时校正；安装前清理脏标记。
set -e
HERE=$(cd "$(dirname "$0")" && pwd); WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
T="$HERE/out/staletest"; rm -rf "$T"
mkdir -p "$T/modules/mod_a" "$T/modules/mod_b" "$T/modules_update/mod_b" "$T/modules_update/mod_a" "$T/modules_update/mod_c" "$T/root"
printf 'id=mod_a\nname=ModA\nversion=1.0\nversionCode=1\n' > "$T/modules/mod_a/module.prop"
: > "$T/modules/mod_a/update"
printf 'id=mod_b\nname=ModB\nversion=2.0\nversionCode=2\n' > "$T/modules/mod_b/module.prop"
: > "$T/modules/mod_b/update"
printf 'id=mod_b\nname=ModB\nversion=2.1\nversionCode=3\n' > "$T/modules_update/mod_b/module.prop"
cp "$WS/mirrors.conf" "$T/root/mirrors.conf"
printf '#!/bin/sh\nexit 0\n' > "$T/ksud"; chmod +x "$T/ksud"
export MODULES_DIR="$T/modules" MODULES_UPDATE_DIR="$T/modules_update" MU_STATE="$T/state" MU_RESULT="$T/result" \
  MU_STREAM="$T/stream" MU_TMP_BASE="$T/tmpmu" MU_LOCK_DIR="$T/lock" MU_ROOT="$T/root" KSUD="$T/ksud" CURL="$T/curl" \
  MU_INSTSTATE="$T/inststate"

# 初始：只有 mod_b 有真实 modules_update/module.prop；state 旧值 5 与 result 里 3 条 staged 都应实时校正
# mod_b 的 rver 故意写成过期的远端清单版本 1.5.2，应按暂存清单刷新为 2.1（3）
printf 'phase=done\ndone=3\ntotal=3\nupd=0\nerr=0\ninst=0\nfail=0\nstg=5\nts=123\n' > "$T/state"
printf 'mod_a\tModA\t1.0\t1\t2.0\t2\tdirect\tstaged\nmod_b\tModB\t2.0\t2\t1.5.2\t999\tdirect\tstaged\nmod_c\tModC\t1\t1\t2\t2\tdirect\tstaged\n' > "$T/result"
OUT=$("$BIN" status)
printf '%s\n' "$OUT" | grep -q '^stg=1$' || { echo "FAIL state stg: $OUT"; exit 1; }
grep -q '^stg=1$' "$T/state"
grep -q '^mod_a	ModA	1.0	1	2.0	2	direct	latest$' "$T/result"
grep -q '^mod_b	ModB	2.0	2	2.1	3	direct	staged$' "$T/result"
grep -q '^mod_c	ModC	1	1	2	2	direct	latest$' "$T/result"

# 模拟用户删掉 modules_update/mod_b 内容（留下空目录和 update 标记）：待重启应归零
rm -f "$T/modules_update/mod_b/module.prop"
OUT=$("$BIN" status)
printf '%s\n' "$OUT" | grep -q '^stg=0$' || { echo "FAIL clear stg: $OUT"; exit 1; }
grep -q '^stg=0$' "$T/state"
grep -q '^mod_b	ModB	2.0	2	2.1	3	direct	latest$' "$T/result"

# 安装同样会清理脏暂存：mod_a 有孤立 update 标记 + 空 modules_update 壳目录
printf 'PK\003\004' > "$T/mod_a.zip"
printf '1\t%s\tmod_a\tModA\t1.0\t1\t10\t100\t\t\n' "$T/mod_a.zip" > "$T/zips"
MU_ZIPS="$T/zips" "$BIN" install-zips 1 >/dev/null
[ ! -e "$T/modules/mod_a/update" ] || { echo "FAIL stale update flag kept"; exit 1; }
[ ! -e "$T/modules_update/mod_a" ] || { echo "FAIL stale modules_update dir kept"; exit 1; }
echo "PASS stale stage test"
