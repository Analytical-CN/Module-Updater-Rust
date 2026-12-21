#!/usr/bin/env bash
# 工程配置（规范 §5.7）：路径、包名、远端地址、版本映射集中在这里，行为脚本不硬编码。
# 由行为脚本 source；FRAMEWORK_PROJECT 指向 release/ 工程根，PROJECT_ROOT 是模块仓库根（工程上一级）。

PROJECT_ROOT=$(cd "${FRAMEWORK_PROJECT:?}/.." && pwd)
MODULE_ID=adaptive_module_hub
MODULE_NAME=$(sed -n 's/^name=//p' "$PROJECT_ROOT/module.prop" | head -n 1 | tr -d '\r')
ZIP_PREFIX=Module-Updater
REMOTE_DIR_BASE=/sdcard/Download/magisk
DEVKIT=/home/analytical-cn/Data/devkit
ADB=$DEVKIT/bin/adb
TOKEN_FILE=$DEVKIT/github-update/token.txt
PUBLISH_REPO=${PUBLISH_REPO:-Analytical-CN/Module-Updater-Rust}

# 框架版本 -> 项目版本（module.prop version / versionCode）。
# 框架版本为适配器前缀版 Beta<N>/Release<N>；项目版本统一 beta<N>，versionCode=N（与产物内 module.prop 一致）。
project_version() {
    _pv=${1:?}
    case "$_pv" in
        Beta*) _pv=${_pv#Beta} ;;
        Release*) _pv=${_pv#Release} ;;
        *) return 1 ;;
    esac
    case "$_pv" in ''|*[!0-9]*) return 1 ;; esac
    printf 'beta%s\n' "$_pv"
}

project_code() {
    _pc=${1:?}
    case "$_pc" in
        Beta*) _pc=${_pc#Beta} ;;
        Release*) _pc=${_pc#Release} ;;
        *) return 1 ;;
    esac
    case "$_pc" in ''|*[!0-9]*) return 1 ;; esac
    printf '%s\n' "$_pc"
}

# 框架 tag 命名空间（规范 §2：dev -> dev-v<version>，release -> v<version>）。
framework_tag() {
    case "$1" in
        release) printf 'v%s\n' "$2" ;;
        dev) printf 'dev-v%s\n' "$2" ;;
        *) return 1 ;;
    esac
}

github_repo_url() {
    printf 'https://github.com/%s.git\n' "${PUBLISH_REPO:?}"
}

# 行为间传递状态：manifest 存 .framework（规范 §4；version-state 只放基线与游标）。
MANIFEST="${FRAMEWORK_PROJECT:?}/.framework/manifest-${FRAMEWORK_CHANNEL:?}.json"

manifest_reset() {
    mkdir -p "$(dirname "$MANIFEST")"
    printf '{}\n' > "$MANIFEST"
}

manifest_set() {
    mkdir -p "$(dirname "$MANIFEST")"
    python3 - "$MANIFEST" "$1" "$2" <<'PY'
import json, os, sys
p, k, v = sys.argv[1:4]
d = json.load(open(p, encoding="utf-8")) if os.path.isfile(p) else {}
d[k] = v
tmp = p + ".tmp"
with open(tmp, "w", encoding="utf-8") as f:
    json.dump(d, f, ensure_ascii=False)
os.replace(tmp, p)
PY
}

manifest_get() {
    python3 - "$MANIFEST" "$1" <<'PY'
import json, os, sys
p, k = sys.argv[1:3]
if os.path.isfile(p):
    print(json.load(open(p, encoding="utf-8")).get(k, ""))
PY
}
