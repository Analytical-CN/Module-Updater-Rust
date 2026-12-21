#!/usr/bin/env bash
# 上传链入口（release 通道）：一次调用跑到底，stdout 仅一行 JSON（§0）。
# 发布授权来自预配置凭据（adapters/config.sh 的 TOKEN_FILE / PUBLISH_REPO），不现场询问。
# 提醒：CHANGELOG、README 与仓库 About 请在调用前写好（已做过的忽略）。
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
FW_DIR=${FRAMEWORK_DIR:-/home/analytical-cn/Data/FrameWork/发版链规范及其框架runner}
# 发布链需要认证（git-sync 行为与框架 release tag push）：把 token 注入 git 子进程配置，不落盘、不打印。
FRAMEWORK_PROJECT="$HERE/release"
FRAMEWORK_CHANNEL=release
if [ -f "$HERE/release/adapters/config.sh" ]; then
    . "$HERE/release/adapters/config.sh"
    if [ -s "$TOKEN_FILE" ]; then
        AUTH=$(python3 -c 'import base64,sys;print(base64.b64encode(("x-access-token:"+sys.argv[1]).encode()).decode())' "$(cat "$TOKEN_FILE")")
        export GIT_CONFIG_COUNT=2
        export GIT_CONFIG_KEY_0="remote.origin.url"
        export GIT_CONFIG_VALUE_0="$(github_repo_url)"
        export GIT_CONFIG_KEY_1="http.https://github.com/.extraheader"
        export GIT_CONFIG_VALUE_1="Authorization: Basic $AUTH"
    fi
fi
exec bash "$FW_DIR/publish.sh" --project "$HERE/release" "$@"
