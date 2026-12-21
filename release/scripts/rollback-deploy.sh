#!/usr/bin/env bash
# @behavior: rollback-deploy
# @reads: device
# @writes: device
# @side-effect: no
# @idempotent: yes
# 回滚行为：禁用本次热安装的模块（不删数据），下次开机不加载。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
if [ "$(manifest_get deployed)" = yes ]; then
    sh "$PROJECT_ROOT/tools/device_release.sh" rollback "$MODULE_ID" >/dev/null || log "设备回滚未完全成功，请人工检查"
    manifest_set deployed "no"
fi
emit "{\"rolled\":\"deploy\"}"
