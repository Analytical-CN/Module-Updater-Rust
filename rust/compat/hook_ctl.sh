#!/system/bin/sh
# 兼容垫片：原脚本入口名保留，转发到 Rust 主程序 `hook-ctl` 子命令（外部调用点无需改动）。
MODDIR=${0%/*}
[ -x "$MODDIR/mu" ] || chmod 755 "$MODDIR/mu" 2>/dev/null
exec "$MODDIR/mu" hook-ctl "$@"
