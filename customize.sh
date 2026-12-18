#!/system/bin/sh
# KernelSU 热安装协议：本模块无 system 目录、无开机脚本、无守护进程，
# 新版本的文件、WebUI、action.sh、module.prop 都能立刻生效。
# 安装器识别这两个变量后直接替换模块目录，不留 update 标记，不要求重启。
export MODULE_HOT_INSTALL_REQUEST=true
export MODULE_HOT_RUN_SCRIPT=hotinstall.sh
