#!/bin/sh
# 本地仿真：假模块目录 + 假 curl/ksud，验证检测并行、提前取消慢镜像、
# 进度/最终描述回写、统计、缓存与更新流程。只读写工作空间 test/sim。
set -u
WS=$(cd "$(dirname "$0")/.." && pwd)
SIM="$WS/test/sim"
# 宿主测试使用本机构建的 mu（模块内 scripts/mu 为 Android arm64，宿主不可执行）
MU_BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$MU_BIN" ] || { echo "缺少宿主构建产物 $MU_BIN；先 cargo build --release --manifest-path rust/Cargo.toml" >&2; exit 1; }
rm -rf "$SIM"
mkdir -p "$SIM/bin" "$SIM/modules" "$SIM/root" "$SIM/tmp"
: > "$SIM/ksud.log"

cp "$WS/module.prop" "$SIM/root/module.prop"
cp "$WS/mirrors.conf" "$SIM/root/mirrors.conf"
printf 'auto\n' > "$SIM/root/mirror.mode"

mkmod() {
    d="$SIM/modules/$1"
    mkdir -p "$d"
    printf 'id=%s\nname=%s\nversion=%s\nversionCode=%s\n' "$1" "$2" "$3" "$4" > "$d/module.prop"
    [ -n "${5:-}" ] && printf 'updateJson=%s\n' "$5" >> "$d/module.prop"
}
mkmod mod_new NewMod 1.0 10 'https://raw.githubusercontent.com/test/mod_new/update.json'
mkmod mod_latest LatestMod 2.0 20 'https://example.com/mod_latest/update.json'
mkmod mod_missing MissingMod 1.0 10 'https://raw.githubusercontent.com/test/mod_missing/update.json'
mkmod mod_nozip NoZipMod 1.0 10 'https://raw.githubusercontent.com/test/mod_nozip/update.json'
mkmod mod_staged StagedMod 1.0 5 'https://raw.githubusercontent.com/test/mod_staged/update.json'
mkmod mod_slow SlowMod 1.0 1 'https://github.com/test/mod_slow/update.json'
mkmod mod_plain PlainMod 1.0 10 ''
: > "$SIM/modules/mod_staged/update"
# 合法 ZIP 夹具（更新下载会校验 ZIP 结构与 module.prop 的 id/versionCode）
mkdir -p "$SIM/fixtures"
python3 - "$SIM/fixtures" <<'PYZ'
import os, sys, zipfile
d = sys.argv[1]
for mid, ver, code in [("mod_new", "2.0", 20), ("mod_staged", "2.0", 9), ("mod_slow", "3.0", 30)]:
    with zipfile.ZipFile(os.path.join(d, mid + ".zip"), "w") as z:
        z.writestr("module.prop", f"id={mid}\nname={mid}\nversion={ver}\nversionCode={code}\n")
PYZ
SIM_FIX="$SIM/fixtures"
export SIM_FIX

cat > "$SIM/bin/curl" <<'EOF'
#!/bin/sh
out=''; url=''; hasw=0
while [ $# -gt 0 ]; do
    case "$1" in
        -o) out=$2; shift 2 ;;
        -w) hasw=1; shift 2 ;;
        -m|-r) shift 2 ;;
        -fLsS|-sS|-L|-f|-s|-S) shift ;;
        *) url=$1; shift ;;
    esac
done
case "$url" in
    https://github.com/test/mod_slow*)
        sleep 2
        [ "$hasw" = 1 ] && printf '200 2.000000\n'
        exit 0
        ;;
    *mod_new.zip*)
        cp "$SIM_FIX/mod_new.zip" "$out"
        exit 0
        ;;
    *staged.zip*)
        cp "$SIM_FIX/mod_staged.zip" "$out"
        exit 0
        ;;
    *slow.zip*)
        cp "$SIM_FIX/mod_slow.zip" "$out"
        exit 0
        ;;
    *.zip)
        sleep 0.05
        printf 'PK\003\004fakezip' > "$out"
        exit 0
        ;;
esac
sleep 0.05
code=200
case "$url" in
    *mod_new*) printf '{"version":"2.0","versionCode":20,"zipUrl":"https:\\/\\/raw.githubusercontent.com\\/test\\/mod_new.zip"}' > "$out" ;;
    *mod_latest*) printf '{"version":"2.0","versionCode":20}' > "$out" ;;
    *mod_missing*) printf '<html>404</html>' > "$out"; code=404 ;;
    *mod_nozip*) printf '{"version":"9.0","versionCode":99}' > "$out" ;;
    *mod_staged*) printf '{"version":"2.0","versionCode":9,"zipUrl":"https://x/staged.zip"}' > "$out" ;;
    *mod_slow*) printf '{"version":"3.0","versionCode":30,"zipUrl":"https://x/slow.zip"}' > "$out" ;;
    *) printf '<html>404</html>' > "$out"; code=404 ;;
esac
[ "$hasw" = 1 ] && printf '%s 0.050000\n' "$code"
exit 0
EOF

cat > "$SIM/bin/ksud" <<'EOF'
#!/bin/sh
printf '%s|%s\n' "${KSU_MODULE:-}" "$*" >> "$KSU_LOG"
[ "$1" = module ] && [ "$2" = install ] && exit 0
exit 0
EOF
chmod +x "$SIM/bin/curl" "$SIM/bin/ksud"

export MODULES_DIR="$SIM/modules" MU_ROOT="$SIM/root"
export MU_TMP_BASE="$SIM/tmp/mu" MU_STATE="$SIM/tmp/state" MU_RESULT="$SIM/tmp/result" MU_STREAM="$SIM/tmp/stream"
export MU_LOCK_DIR="$SIM/tmp/lock" KSUD="$SIM/bin/ksud" CURL="$SIM/bin/curl" KSU_LOG="$SIM/ksud.log"

t0=$(date +%s%N 2>/dev/null || date +%s)
"$MU_BIN" check > "$SIM/check.out" 2> "$SIM/check.err"
rc=$?
t1=$(date +%s%N 2>/dev/null || date +%s)

echo "== check rc=$rc stderr=$(cat "$SIM/check.err") =="
cat "$SIM/check.out"
echo "== state =="
cat "$MU_STATE"
echo "== result =="
cat "$MU_RESULT" 2>/dev/null || true
echo "== stream lines =="
wc -l < "$MU_STREAM" 2>/dev/null || echo 0
echo "== ksud calls =="
cat "$KSU_LOG"
echo "== module.prop desc =="
grep '^description=' "$MU_ROOT/module.prop"
if [ -n "${t0:-}" ] && [ "${#t0}" -ge 16 ]; then
    echo "elapsed_ms=$(( (t1 - t0) / 1000000 ))"
fi

echo "== update run =="
"$MU_BIN" update > "$SIM/update.out" 2> "$SIM/update.err"
echo "update rc=$? stderr=$(cat "$SIM/update.err")"
cat "$SIM/update.out"
echo "== state after update =="
cat "$MU_STATE"
echo "== result cache exists? =="
[ -e "$MU_RESULT" ] && echo "yes(unexpected)" || echo "no(expected)"
grep -q '^INSTALL	mod_new	OK$' "$SIM/update.out" || { echo "FAIL sim update did not install mod_new: $(cat "$SIM/update.out")"; exit 1; }
grep -q '^INSTALL	mod_staged	OK$' "$SIM/update.out" || { echo "FAIL sim update did not install mod_staged"; exit 1; }
grep -q '^INSTALL	mod_slow	OK$' "$SIM/update.out" || { echo "FAIL sim update did not install mod_slow"; exit 1; }
echo PASS_SIM_UPDATE
