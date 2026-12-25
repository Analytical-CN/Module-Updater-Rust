#!/bin/bash
# 统一测试入口：串行/并发关系说明——
# - 所有宿主测试（Shell / Node / Python）相互独立：各自使用 test/out/<名字>（或 test/sim）
#   独立目录与假 curl/ksud 桩，只读取 rust/target/release/mu（只读），可安全受限并发；
# - 并发度默认 4（-j N 可调），既避免大量并发子进程/临时文件争抢磁盘，也让等待型
#   Node UI 测试（含 setTimeout）与 Shell 测试重叠执行，缩短总时长；
# - 真机只读冒烟 smoke_device.sh 依赖在线设备与 adb，默认不跑；传 --device 时在全部
#   宿主测试结束后单独串行执行，避免与其它测试抢 adb/设备状态。
#
# 用法：bash test/run_all.sh [-j N] [--device] [--list]
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
WS=$(dirname "$HERE")
BIN=${MU_BIN:-$WS/rust/target/release/mu}
JOBS=4
RUN_DEVICE=0
LIST_ONLY=0

usage() {
  echo "用法: bash test/run_all.sh [-j N] [--device] [--list]" >&2
  echo "  -j N      并发任务数（默认 4；宿主测试间独立，可并发）" >&2
  echo "  --device  宿主测试后串行追加真机只读冒烟（test/smoke_device.sh）" >&2
  echo "  --list    仅列出将运行的测试" >&2
}

while [ $# -gt 0 ]; do
  case "$1" in
    -j|--jobs)
      [ $# -ge 2 ] || { usage; exit 2; }
      case "$2" in ''|*[!0-9]*) echo "FAIL -j 需要正整数: $2" >&2; exit 2 ;; esac
      JOBS=$2; [ "$JOBS" -gt 0 ] || { echo "FAIL -j 需要正整数" >&2; exit 2; }
      shift 2 ;;
    --device) RUN_DEVICE=1; shift ;;
    --list) LIST_ONLY=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "FAIL 未知参数: $1" >&2; usage; exit 2 ;;
  esac
done

# 顺序执行不重要；按测试类别稳定列出，便于 --list 阅读与日志命名
TESTS=(
  # 仓库 / 索引 / 安装管线
  repo_test.sh
  repo_gh_test.sh
  repo_cache_test.sh
  repo_warm_test.sh
  repo_sync_test.sh
  repo_refresh_test.sh
  repo_variant_test.sh
  no_downgrade_test.sh
  stale_stage_test.sh
  update_pipeline_test.sh
  self_update_test.sh
  zip_install_test.sh
  install_net_shim_test.sh
  # 进度 / 选项 / Hook / 重启 / 支持开发
  interactive_mode_test.sh
  bootcheck_test.sh
  mirrors_conf_test.sh
  mirror_open_test.sh
  reboot_test.sh
  persist_test.sh
  perm_test.sh
  support_test.sh
  hook_sim.sh
  # 端到端仿真 / 扫描 / 协议
  sim.sh
  scan_fixtures.py
  protocol_contract_test.js
  # WebUI 行为（Node 无浏览器）
  ui_features_test.js
  ui_options_test.js
  ui_group_test.js
)

if [ "$LIST_ONLY" = 1 ]; then
  printf '%s\n' "${TESTS[@]}"
  [ "$RUN_DEVICE" = 1 ] && echo "smoke_device.sh (--device，宿主测试后串行)"
  exit 0
fi

[ -x "$BIN" ] || {
  echo "FAIL 缺少宿主构建产物: $BIN" >&2
  echo "     先运行： . /home/analytical-cn/Data/devkit/env/rust.env && cargo build --release --manifest-path rust/Cargo.toml" >&2
  exit 1
}
export MU_BIN="$BIN"

for t in "${TESTS[@]}"; do
  [ -f "$HERE/$t" ] || { echo "FAIL 测试文件不存在: $t" >&2; exit 1; }
done

OUTDIR="$HERE/out/run_all"
rm -rf "$OUTDIR"
mkdir -p "$OUTDIR"

TIMEOUT=${TEST_TIMEOUT:-180}
T0=$(date +%s)

# 运行单个测试：输出写独立日志 + rc/dur 文件，父进程只做汇总（无共享状态写入竞争）
run_one() {
  local name=$1 log rc t_start t_end dur
  log="$OUTDIR/$name.log"
  t_start=$(date +%s)
  case "$name" in
    *.js) timeout "$TIMEOUT" node "$HERE/$name" >"$log" 2>&1 ;;
    *.py) timeout "$TIMEOUT" python3 "$HERE/$name" >"$log" 2>&1 ;;
    *.sh) timeout "$TIMEOUT" sh "$HERE/$name" >"$log" 2>&1 ;;
  esac
  rc=$?
  t_end=$(date +%s)
  dur=$((t_end - t_start))
  printf '%s\n' "$rc" > "$OUTDIR/$name.rc"
  printf '%s\n' "$dur" > "$OUTDIR/$name.dur"
  if [ "$rc" = 0 ]; then
    printf '[PASS] %-28s %ss\n' "$name" "$dur"
  else
    printf '[FAIL] %-28s rc=%s %ss  log=%s\n' "$name" "$rc" "$dur" "$log"
  fi
}

# 受限并发调度：最多 JOBS 个测试同时在跑
for t in "${TESTS[@]}"; do
  while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do
    sleep 0.2
  done
  run_one "$t" &
done
wait

PASS=0
FAIL=0
FAILED=()
for t in "${TESTS[@]}"; do
  rc=$(cat "$OUTDIR/$t.rc" 2>/dev/null || echo 99)
  if [ "$rc" = 0 ]; then
    PASS=$((PASS + 1))
  else
    FAIL=$((FAIL + 1))
    FAILED+=("$t")
    echo "----- $t (tail) -----"
    tail -n 25 "$OUTDIR/$t.log" 2>/dev/null
    echo "----------------------"
  fi
done

# 真机冒烟串行执行（不与宿主并发测试混跑）
if [ "$RUN_DEVICE" = 1 ]; then
  if [ -f "$HERE/smoke_device.sh" ]; then
    run_one smoke_device.sh
    rc=$(cat "$OUTDIR/smoke_device.sh.rc" 2>/dev/null || echo 99)
    if [ "$rc" = 0 ]; then
      PASS=$((PASS + 1))
    else
      FAIL=$((FAIL + 1))
      FAILED+=("smoke_device.sh")
      echo "----- smoke_device.sh (tail) -----"
      tail -n 25 "$OUTDIR/smoke_device.sh.log" 2>/dev/null
      echo "----------------------------------"
    fi
  else
    echo "[SKIP] smoke_device.sh（文件不存在）"
  fi
fi

T1=$(date +%s)
TOTAL=$((PASS + FAIL))
echo "汇总: $PASS/$TOTAL 通过，$FAIL 失败，并发 $JOBS，耗时 $((T1 - T0))s"
if [ "$FAIL" -gt 0 ]; then
  echo "失败项: ${FAILED[*]}"
  exit 1
fi
exit 0
