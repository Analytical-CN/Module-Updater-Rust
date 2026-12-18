#!/system/bin/sh
# 兼容入口：卸载清理由 Rust 主程序完成（scripts/mu uninstall）。
MODDIR=${0%/*}
exec "$MODDIR/scripts/mu" uninstall
