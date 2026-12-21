#!/usr/bin/env bash
# @behavior: verify-authorization
# @requires: resolve-version
# @reads: version-meta
# @writes: authorization
# @side-effect: no
# @idempotent: yes
# 发布授权来自预配置凭据（§0/§8）：静默校验 token/仓库配置，不现场询问。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
[ -f "$TOKEN_FILE" ] || die "缺少 token 文件" 20
[ -s "$TOKEN_FILE" ] || die "token 为空" 20
case "$PUBLISH_REPO" in */*) ;; *) die "仓库格式应为 owner/repo" 10 ;; esac
manifest_set publish_repo "$PUBLISH_REPO"
emit "{\"authorized\":true,\"repo\":\"$PUBLISH_REPO\"}"
