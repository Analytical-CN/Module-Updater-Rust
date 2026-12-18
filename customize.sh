#!/system/bin/sh
# KernelSU 热安装协议：本模块无 system 目录、无开机脚本、无守护进程，
# 新版本的文件、WebUI、action.sh、module.prop 都能立刻生效。
# 安装器识别这两个变量后直接替换模块目录，不留 update 标记，不要求重启。
export MODULE_HOT_INSTALL_REQUEST=true
export MODULE_HOT_RUN_SCRIPT=hotinstall.sh

# KernelSU 安装器默认把解压文件设为 0644；给入口补执行位，
# 否则 hotinstall.sh / WebUI / LSPosed 直接 exec scripts/mu 会 Permission denied。
if [ -n "$MODPATH" ]; then
    chmod 755 "$MODPATH/scripts/mu" 2>/dev/null
    chmod 755 "$MODPATH"/*.sh "$MODPATH"/scripts/*.sh 2>/dev/null
fi
