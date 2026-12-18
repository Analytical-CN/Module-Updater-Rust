#!/system/bin/sh
# 兼容入口：热安装回执由 Rust 主程序完成（scripts/mu hotinstall）。
MODDIR=${0%/*}
exec "$MODDIR/scripts/mu" hotinstall
