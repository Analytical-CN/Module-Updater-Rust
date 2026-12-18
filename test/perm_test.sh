#!/bin/sh
# 回归：模拟 KernelSU 安装器把解压文件设为 0644 后，customize.sh / 入口垫片能恢复执行位并正常调用 scripts/mu。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$HERE")
T="$HERE/out/permtest"
rm -rf "$T"
mkdir -p "$T"
HOST_BIN=${MU_BIN:-$ROOT/rust/target/release/mu}
[ -x "$HOST_BIN" ] || { echo "缺少宿主构建产物 $HOST_BIN；先 cargo build --release --manifest-path rust/Cargo.toml" >&2; exit 1; }
cp -a "$ROOT/scripts" "$ROOT/hook" "$ROOT/customize.sh" "$ROOT/action.sh" \
      "$ROOT/hotinstall.sh" "$ROOT/uninstall.sh" "$ROOT/mirrors.conf" "$ROOT/module.prop" "$T/"
cp "$HOST_BIN" "$T/scripts/mu"
find "$T" -type f -exec chmod 644 {} +
[ ! -x "$T/scripts/mu" ] || { echo FAIL fixture; exit 1; }

# 1) 安装器流程：以 0644 解压后 source customize.sh 应补回执行位
MODPATH="$T" . "$T/customize.sh"
[ -x "$T/scripts/mu" ] || { echo FAIL customize mu mode; exit 1; }
[ -x "$T/scripts/poll.sh" ] || { echo FAIL customize sh mode; exit 1; }
[ -x "$T/action.sh" ] || { echo FAIL customize action mode; exit 1; }

# 2) 垫片自愈：即使 mu 再次变回 0644，sh 调用垫片也能 chmod 后再执行
chmod 644 "$T/scripts/mu" "$T/action.sh"
OUT=$(MU_ROOT="$T" MU_STATE="$T/tmp/state" MU_STREAM="$T/tmp/stream" \
      MU_JOB_OUT="$T/tmp/job.out" MU_JOB_RC="$T/tmp/job.rc" \
      MU_JOB_ACTIVE="$T/tmp/job.active" MU_JOB_TOKEN="$T/tmp/job.token" \
      MU_APK_TMP="$T/tmp/hook.apk" KSUD="$T/none" \
      sh "$T/scripts/options.sh" get)
[ "$OUT" = "OPT=0" ] || { echo "FAIL options via shim: $OUT"; exit 1; }
[ -x "$T/scripts/mu" ] || { echo FAIL shim chmod mu; exit 1; }

# 3) 人为再置 0644，验证 action.sh 亦可自愈并输出人读结论（空模块目录，仅检查模式）
chmod 644 "$T/scripts/mu" "$T/action.sh"
mkdir -p "$T/emptymods"
printf 'version=2\nmode=1\n' > "$T/options.conf"
OUT=$(MODULES_DIR="$T/emptymods" MU_ROOT="$T" MU_TMP_BASE="$T/tmp/mu" \
      MU_STATE="$T/tmp/state" MU_RESULT="$T/tmp/result" MU_STREAM="$T/tmp/stream" \
      MU_LOCK_DIR="$T/tmp/lock" MU_HUMAN=1 KSUD="$T/none" CURL="$T/none" \
      sh "$T/action.sh")
echo "$OUT" | grep -q 'Module Updater：已检测 0 个模块' || { echo "FAIL action: $OUT"; exit 1; }

echo "PASS perm test"
