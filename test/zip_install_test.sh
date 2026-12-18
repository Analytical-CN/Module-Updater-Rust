#!/bin/sh
# 批量安装：逐项串行、单项失败不中断、锁占用提示、索引越界/空拒绝。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
[ -x "$BIN" ] || { echo "缺少宿主 mu: $BIN"; exit 1; }
T="$HERE/out/zitest"
rm -rf "$T"; mkdir -p "$T/modules" "$T/tmp"
printf 'PK\003\004one' > "$T/one.zip"; printf 'PK\003\004fail' > "$T/fail.zip"; printf 'PK\003\004two' > "$T/two.zip"
cat > "$T/ksud" <<EOF
#!/bin/sh
echo "\$3" >> "$T/ksud.log"
case "\$3" in *fail.zip) echo "simulated failure" >&2; exit 1;; esac
exit 0
EOF
chmod +x "$T/ksud"
printf '1\t%s\tm_one\tOne\t1.0\t10\t10\t100\t\t\n2\t%s\tm_fail\tFail\t1.0\t10\t10\t100\t\t\n3\t%s\tm_two\tTwo\t2.0\t20\t10\t100\tv1\t1\n' \
  "$T/one.zip" "$T/fail.zip" "$T/two.zip" > "$T/zips"
export MU_ZIPS="$T/zips" MU_INSTSTATE="$T/state" MU_RESULT="$T/result" MU_LOCK_DIR="$T/lock" MU_TMP_BASE="$T/tt" KSUD="$T/ksud"
OUT=$("$BIN" install-zips 1,2,3); echo "$OUT"
echo "$OUT" | grep -q 'ZIPINSTALL	1	m_one	OK'
echo "$OUT" | grep -q 'ZIPINSTALL	2	m_fail	FAIL'
echo "$OUT" | grep -q 'ZIPINSTALL	3	m_two	OK'
echo "$OUT" | grep -q 'ZIPDONE	2	1'
echo "$OUT" | grep -q 'simulated failure'
[ "$(wc -l < "$T/ksud.log")" = 3 ]
grep -q '^done=3$' "$T/state"

# 非法索引 / 空列表拒绝
if "$BIN" install-zips 999 >/dev/null 2>&1; then echo FAIL invalid idx; exit 1; fi
if "$BIN" install-zips "../1,1" >/dev/null 2>&1; then echo FAIL injection idx; exit 1; fi

# 锁占用：活 pid 占锁，3 秒后放弃并提示
mkdir -p "$T/lock"; printf '%s %s\n' "$$" "$(date +%s)" > "$T/lock/owner"
OUT=$("$BIN" install-zips 1 || true)
echo "$OUT" | grep -q '另一个安装链路' || { echo "FAIL lock msg: $OUT"; exit 1; }
echo "$OUT" | grep -q 'ZIPDONE	0	0'
rm -rf "$T/lock"
echo "PASS zip install test"
