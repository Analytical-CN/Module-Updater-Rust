#!/usr/bin/env bash
# @behavior: rollback-git-sync
# @reads: none
# @writes: none
# @side-effect: no
# @idempotent: yes
# 回滚 git-sync：仅当远端 main 仍指向本次提交时恢复为同步前 sha；否则已被他人推进则不动。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
OLD=$(manifest_get remote_before)
HEAD=$(git -C "$PROJECT_ROOT" rev-parse HEAD 2>/dev/null || true)
if [ -z "$OLD" ] || [ "$OLD" = "$HEAD" ]; then
    log "无远端需回滚（remote_before=${OLD:-空}）"
    emit '{"rolled":"git-sync","skipped":true}'
    exit 0
fi
[ -s "$TOKEN_FILE" ] || { log "缺 token，跳过 git-sync 回滚"; emit '{"rolled":"git-sync","skipped":true}'; exit 0; }
TOK=$(cat "$TOKEN_FILE")
URL=$(github_repo_url)
AUTH=$(python3 -c 'import base64,sys; print(base64.b64encode(("x-access-token:"+sys.argv[1]).encode()).decode())' "$TOK")
if [ "${GIT_CONFIG_COUNT:-0}" -gt 0 ]; then g() { git "$@"; }; else g() { git -c "http.https://github.com/.extraheader=Authorization: Basic $AUTH" "$@"; }; fi
CUR=$(g ls-remote "$URL" refs/heads/main 2>/dev/null | awk '{print $1}' | head -n 1)
if [ "$CUR" != "$HEAD" ]; then
    log "远端 main ($CUR) 已非本次提交 ($HEAD)，不回滚"
    emit '{"rolled":"git-sync","skipped":true}'
    exit 0
fi
if g push --force "$URL" "$OLD:refs/heads/main" >/dev/null 2>&1; then
    manifest_set remote_before ""
    emit '{"rolled":"git-sync"}'
else
    die "回滚远端 main 失败" 30
fi
