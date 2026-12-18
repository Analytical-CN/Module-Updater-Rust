#!/system/bin/sh
# 兼容入口：卸载清理由 Rust 主程序完成（scripts/mu uninstall）。
MODDIR=${0%/*}
MU="$MODDIR/scripts/mu"
[ -x "$MU" ] || chmod 755 "$MU" 2>/dev/null
exec "$MU" uninstall
