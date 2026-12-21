#!/usr/bin/env bash
# @behavior: bump-version
# @requires: build
# @reads: version-meta
# @writes: version-sources
# @side-effect: no
# @idempotent: yes
# 同步项目版本到全部工程文件（版本来自 manifest，不自行读取 current 版本）；幂等跳过。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
PV=$(manifest_get project_version)
PC=$(manifest_get project_code)
[ -n "$PV" ] && [ -n "$PC" ] || die "manifest 缺项目版本" 10
if [ "$(grep -m1 '^version=' "$PROJECT_ROOT/module.prop" | tr -d '\r')" = "version=$PV" ] \
   && [ "$(grep -m1 '^versionCode=' "$PROJECT_ROOT/module.prop" | tr -d '\r')" = "versionCode=$PC" ]; then
    log "版本已是 $PV ($PC)，跳过 bump"
    emit "{\"bumped\":false,\"version\":\"$PV\",\"code\":$PC}"
    exit 0
fi
OUT=$(sh "$PROJECT_ROOT/tools/release_bump.sh" "$PV" "$PC" 2>&1) || die "版本同步失败: $OUT" 20
log "$OUT"
emit "{\"bumped\":true,\"version\":\"$PV\",\"code\":$PC}"
