#!/system/bin/sh
# 模块根目录 action.sh 的兼容版本：原版 source core.sh 后调 shell 函数，
# Rust 版改为直接调用 mu 的 action 子命令（行为完全一致：读选项，自动安装模式走更新，否则只检测）。
MODDIR=${0%/*}
exec "$MODDIR/scripts/mu" action
