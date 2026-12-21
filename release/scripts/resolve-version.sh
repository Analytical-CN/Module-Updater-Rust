#!/usr/bin/env bash
# @behavior: resolve-version
# @reads: none
# @writes: version-meta
# @side-effect: no
# @idempotent: yes
# 版本由 runner 计算并注入 FRAMEWORK_VERSION（§5.3）；本行为映射项目版本/versionCode 并重置任务 manifest。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
manifest_reset
[ -n "${FRAMEWORK_VERSION:-}" ] || die "缺少 FRAMEWORK_VERSION" 10
PV=$(project_version "$FRAMEWORK_VERSION") || die "框架版本无法映射项目版本: $FRAMEWORK_VERSION" 10
PC=$(project_code "$FRAMEWORK_VERSION") || die "框架版本无法映射 versionCode: $FRAMEWORK_VERSION" 10
manifest_set project_version "$PV"
manifest_set project_code "$PC"
manifest_set channel "$FRAMEWORK_CHANNEL"
manifest_set framework_version "$FRAMEWORK_VERSION"
manifest_set baseline "${FRAMEWORK_BASELINE:-}"
emit "{\"version\":\"$FRAMEWORK_VERSION\",\"channel\":\"$FRAMEWORK_CHANNEL\",\"seq\":$PC,\"project_version\":\"$PV\",\"project_code\":\"$PC\"}"
