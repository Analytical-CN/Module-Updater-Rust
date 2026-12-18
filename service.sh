#!/system/bin/sh
# 开机一次性检查（仅当 boot_check 开启时生效）：由 KernelSU 在开机阶段执行一次后退出，非常驻。
MODDIR=${0%/*}
MU="$MODDIR/scripts/mu"
[ -x "$MU" ] || chmod 755 "$MU" 2>/dev/null
exec "$MU" bootcheck-run
