#!/usr/bin/env bash
# @behavior: git-sync
# @requires: verify-provenance
# @reads: package, authorization
# @writes: git-remote
# @side-effect: yes
# @rollback: rollback-git-sync
# @idempotent: yes
# 同步代码与提交到远端 main（不推 tag；tag 由框架在链条成功后创建 §2）。
# 非快进/凭据/网络失败直接报错，不强制覆盖远端历史；记录同步前远端 sha 供回滚。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
[ -s "$TOKEN_FILE" ] || die "缺少发布凭据 token" 20
TOK=$(cat "$TOKEN_FILE")
URL=$(github_repo_url)
HEAD=$(git -C "$PROJECT_ROOT" rev-parse HEAD)
[ -n "$HEAD" ] || die "无法读取本地 HEAD" 20
AUTH=$(python3 -c 'import base64,sys; print(base64.b64encode(("x-access-token:"+sys.argv[1]).encode()).decode())' "$TOK")
if [ "${GIT_CONFIG_COUNT:-0}" -gt 0 ]; then g() { git "$@"; }; else g() { git -c "http.https://github.com/.extraheader=Authorization: Basic $AUTH" "$@"; }; fi
REMOTE=$(g ls-remote "$URL" refs/heads/main 2>/dev/null | awk '{print $1}' | head -n 1)
manifest_set remote_before "$REMOTE"
if [ "$REMOTE" = "$HEAD" ]; then
    log "远端 main 已是本地提交 $HEAD"
    manifest_set git_commit "$HEAD"
    emit "{\"commit\":\"$HEAD\",\"synced\":\"already\"}"
    exit 0
fi
if g push "$URL" "$HEAD:refs/heads/main" >/dev/null 2>&1; then
    log "已推送 $HEAD 到远端 main（原 $REMOTE）"
else
    die "同步远端 main 失败（非快进/凭据/网络）：$HEAD" 30
fi
manifest_set git_commit "$HEAD"
emit "{\"commit\":\"$HEAD\",\"synced\":\"pushed\"}"
