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
[ "\$2" = "install" ] && echo "\$3" >> "$T/ksud.log"
[ "\$1" = "module" ] && [ "\$2" = "config" ] && exit 0
case "\$3" in *fail.zip) echo "simulated failure" >&2; exit 1;; esac
exit 0
EOF
chmod +x "$T/ksud"
printf '1\t%s\tm_one\tOne\t1.0\t10\t10\t100\t\t\n2\t%s\tm_fail\tFail\t1.0\t10\t10\t100\t\t\n3\t%s\tm_two\tTwo\t2.0\t20\t10\t100\tv1\t1\n' \
  "$T/one.zip" "$T/fail.zip" "$T/two.zip" > "$T/zips"
mkdir -p "$T/root"
export MU_ZIPS="$T/zips" MU_INSTSTATE="$T/state" MU_RESULT="$T/result" MU_LOCK_DIR="$T/lock" MU_TMP_BASE="$T/tt" KSUD="$T/ksud" \
  MU_ROOT="$T/root" MU_JOB_OUT="$T/job.out" MU_JOB_RC="$T/job.rc" MU_JOB_ACTIVE="$T/job.active" MU_JOB_TOKEN="$T/job.token" \
  MU_STREAM="$T/stream" MU_STATE="$T/state2" MU_ZIPSTATE="$T/zipstate"
OUT=$("$BIN" install-zips 1,2,3); echo "$OUT"
echo "$OUT" | grep -q 'ZIPINSTALL	1	m_one	OK'
echo "$OUT" | grep -q 'ZIPINSTALL	2	m_fail	FAIL'
echo "$OUT" | grep -q 'ZIPINSTALL	3	m_two	OK'
echo "$OUT" | grep -q 'ZIPDONE	2	1'
echo "$OUT" | grep -q 'simulated failure'
[ "$(wc -l < "$T/ksud.log")" = 3 ]
grep -q '^done=3$' "$T/state"
# 本地安装成功 2 个其他模块（失败项不计）：支持开发累计计数 +2
"$BIN" support get | grep -q '^SUPPORT_COUNT=2$' || { echo "FAIL local install support count: $("$BIN" support get)"; exit 1; }
# 本地安装成功 2 个其他模块（失败项不计）：支持开发累计计数 +2
"$BIN" support get | grep -q '^SUPPORT_COUNT=2$' || { echo "FAIL local install support count: $("$BIN" support get)"; exit 1; }

# 非法索引 / 空列表拒绝
if "$BIN" install-zips 999 >/dev/null 2>&1; then echo FAIL invalid idx; exit 1; fi
if "$BIN" install-zips "../1,1" >/dev/null 2>&1; then echo FAIL injection idx; exit 1; fi

# 锁占用：活 pid 占锁，3 秒后放弃并提示
mkdir -p "$T/lock"; printf '%s %s\n' "$$" "$(date +%s)" > "$T/lock/owner"
OUT=$("$BIN" install-zips 1 || true)
echo "$OUT" | grep -q '另一个安装链路' || { echo "FAIL lock msg: $OUT"; exit 1; }
echo "$OUT" | grep -q 'ZIPDONE	0	0'
rm -rf "$T/lock"

# 交互脚本检测 / 无交互默认分支 / 超时与运行中实时日志
python3 - "$T/inter.zip" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("module.prop", "id=m_inter\nname=Inter\n")
    z.writestr("install.sh", "#!/system/bin/sh\ngetevent -qlc 1\n")
PY
printf '4\t%s\tm_inter\tInter\t1.0\t10\t10\t100\t\t\t0\t1\n' "$T/inter.zip" >> "$T/zips"
mkdir -p "$T/fakebin"; printf '#!/bin/sh\nexit 1\n' > "$T/fakebin/getevent"; chmod +x "$T/fakebin/getevent"
cat > "$T/ksud_probe" <<'PROBE'
#!/bin/sh
[ "$1" = "module" ] && [ "$2" = "config" ] && exit 1
if command -v getevent >/dev/null 2>&1; then echo "HAS_GETEVENT"; else echo "NO_GETEVENT"; fi
echo "prompt-line"
exit 0
PROBE
chmod +x "$T/ksud_probe"
OUT=$(KSUD="$T/ksud_probe" PATH="$T/fakebin:$PATH" "$BIN" install-zips 4)
echo "$OUT" | grep -q '检测到音量键交互脚本' || { echo "FAIL missing interactive warning: $OUT"; exit 1; }
echo "$OUT" | grep -q 'HAS_GETEVENT' || { echo "FAIL default should keep getevent: $OUT"; exit 1; }
echo "$OUT" | grep -q 'prompt-line' || { echo "FAIL streaming missed output: $OUT"; exit 1; }
printf '1\n' > "$T/root/no_interactive"
OUT=$(KSUD="$T/ksud_probe" PATH="$T/fakebin:$PATH" "$BIN" install-zips 4)
echo "$OUT" | grep -q '无交互安装' || { echo "FAIL missing no-interactive note: $OUT"; exit 1; }
echo "$OUT" | grep -q '界面安装' || { echo "FAIL WebUI install should be marked interactive: $OUT"; exit 1; }
echo "$OUT" | grep -q 'HAS_GETEVENT' || { echo "FAIL WebUI install must not hide getevent: $OUT"; exit 1; }
if echo "$OUT" | grep -q 'NO_GETEVENT'; then echo "FAIL WebUI install applied no-interactive: $OUT"; exit 1; fi
rm -f "$T/root/no_interactive"

cat > "$T/ksud_slow" <<'SLOW'
#!/bin/sh
[ "$1" = "module" ] && [ "$2" = "config" ] && exit 1
echo ">> [1/4] 是否开启测试？"
echo "  按音量键选择"
sleep 30
exit 0
SLOW
chmod +x "$T/ksud_slow"
T0=$(date +%s)
MU_INSTALL_TIMEOUT=1 KSUD="$T/ksud_slow" "$BIN" spawn install-zips 4 424242 >/dev/null
SAW_RUNNING=0; SAW_LIVE=0; JOB=""
i=0
while [ $i -lt 120 ]; do
  sleep 0.05
  JOB=$("$BIN" poll 424242)
  case "$JOB" in *"JOB running"*) SAW_RUNNING=1 ;; esac
  case "$JOB" in *"[1/4]"*) SAW_LIVE=1 ;; esac
  case "$JOB" in *"JOB done"*) break ;; esac
  i=$((i+1))
done
T1=$(date +%s)
[ "$SAW_RUNNING" = "1" ] || { echo "FAIL never saw JOB running: $JOB"; exit 1; }
[ "$SAW_LIVE" = "1" ] || { echo "FAIL running poll missing live OUT: $JOB"; exit 1; }
echo "$JOB" | grep -q '安装超时（1 秒' || { echo "FAIL missing timeout message: $JOB"; exit 1; }
[ $((T1 - T0)) -le 6 ] || { echo "FAIL timeout took too long: $((T1 - T0))s"; exit 1; }
echo "PASS zip install test"
