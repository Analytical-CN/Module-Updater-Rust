#!/bin/sh
# 发版主流程（多工具脚本串行）：
#   [1/5] 发版：更新版本号 → 构建 Android/Hook 产物 → 本地 git commit + tag
#   [2/5] 打包：build/pack.py 生成 Module-Updater-<version>.zip
#   [3/5] 推送：校验平板型号并推到 /data/local/tmp/
#   [4/5] 安装：ksud module install 热安装并校验
#   [5/5] 上传 GitHub：仅在显式 --publish-github <owner/repo> 且确认后执行（需用户明确允许）
#
# 用法:
#   sh tools/release_chain.sh <version> <versionCode> [--publish-github owner/repo [--yes-publish]] [--deprecate-old]
#   sh tools/release_chain.sh <version> <versionCode> --dry-run
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

usage() {
    echo "用法: sh tools/release_chain.sh <version> <versionCode> [--publish-github owner/repo [--yes-publish]] [--deprecate-old] [--dry-run]" >&2
}

[ $# -ge 2 ] || { usage; exit 2; }
VER=$1
CODE=$2
shift 2
PUB_REPO=""
YES_PUBLISH=0
DRY=0
DEPRECATE_OLD=0
while [ $# -gt 0 ]; do
    case "$1" in
        --publish-github)
            [ $# -ge 2 ] || { usage; exit 2; }
            PUB_REPO=$2
            shift 2
            ;;
        --yes-publish) YES_PUBLISH=1; shift ;;
        --deprecate-old) DEPRECATE_OLD=1; shift ;;
        --dry-run) DRY=1; shift ;;
        *) echo "未知参数: $1" >&2; usage; exit 2 ;;
    esac
done

case "$VER" in ''|*[!A-Za-z0-9._-]*) echo "版本号只允许字母数字 . _ -" >&2; exit 2 ;; esac
case "$CODE" in ''|*[!0-9]*) echo "versionCode 必须是数字" >&2; exit 2 ;; esac
if [ -n "$PUB_REPO" ]; then
    case "$PUB_REPO" in */*/*|/*|*/|"") echo "仓库格式应为 owner/repo" >&2; exit 2 ;; esac
fi
if [ "$YES_PUBLISH" = 1 ] && [ -z "$PUB_REPO" ]; then
    echo "--yes-publish 必须与 --publish-github owner/repo 同时使用" >&2; exit 2
fi
if [ "$DEPRECATE_OLD" = 1 ] && [ -z "$PUB_REPO" ]; then
    echo "--deprecate-old 必须与 --publish-github owner/repo 同时使用" >&2; exit 2
fi

if [ "$DRY" = 1 ]; then
    echo "[dry-run] 发版计划: $VER ($CODE)"
    echo "  1/5 release_bump.sh + build.sh + git commit/tag"
    echo "  2/5 package.sh -> $(printf '%s/Module-Updater-%s.zip' "$ROOT_DIR" "$VER")"
    echo "  3/5 device_push.sh -> $MU_DEVICE"
    echo "  4/5 device_install.sh -> adaptive_module_hub"
    if [ -n "$PUB_REPO" ]; then
        if [ "$DEPRECATE_OLD" = 1 ]; then
            echo "  5/5 github_publish.py -> $PUB_REPO（需确认；发布后把旧 Release 标记废弃并移除旧附件）"
        else
            echo "  5/5 github_publish.py -> $PUB_REPO（需确认）"
        fi
    else
        echo "  5/5 跳过 GitHub 上传（未指定 --publish-github）"
    fi
    exit 0
fi

if [ -n "$(git -C "$ROOT_DIR" status --porcelain)" ]; then
    echo "工作区不干净，请先提交或清理后再发版：" >&2
    git -C "$ROOT_DIR" status --short >&2
    exit 1
fi
if git -C "$ROOT_DIR" rev-parse -q --verify "refs/tags/$VER" >/dev/null 2>&1; then
    echo "本地 tag 已存在: $VER" >&2
    exit 1
fi
require_device
echo "[preflight] 设备 $MU_DEVICE ($MODEL) 在线" >&2

echo "[1/5] 发版：版本号 + 构建产物 + 提交 + tag" >&2
sh "$TOOLS_DIR/release_bump.sh" "$VER" "$CODE"
sh "$TOOLS_DIR/build.sh"
git -C "$ROOT_DIR" add -A
git -C "$ROOT_DIR" commit -q -m "release: $VER (versionCode $CODE)"
git -C "$ROOT_DIR" tag "$VER"
echo "[1/5] commit $(git -C "$ROOT_DIR" rev-parse --short HEAD), tag $VER" >&2

echo "[2/5] 打包" >&2
ZIP=$(sh "$TOOLS_DIR/package.sh" | tail -n 1)
echo "[2/5] $(basename "$ZIP") ($(wc -c < "$ZIP" | tr -d ' ') bytes)" >&2

echo "[3/5] 推送平板" >&2
REMOTE=$(sh "$TOOLS_DIR/device_push.sh" "$ZIP" | tail -n 1)
echo "[3/5] $REMOTE" >&2

echo "[4/5] 安装到平板" >&2
sh "$TOOLS_DIR/device_install.sh" "$ZIP"

if [ -n "$PUB_REPO" ]; then
    echo "[5/5] 上传 GitHub: $PUB_REPO" >&2
    if [ "$YES_PUBLISH" != 1 ]; then
        printf '将推送 main 与 tag %s 并发布 Release 附件 %s。用户已明确允许则输入 yes 确认: ' "$VER" "$(basename "$ZIP")" >&2
        ANS=""
        read -r ANS 2>/dev/null || true
        if [ "$ANS" != "yes" ]; then
            echo "[5/5] 未确认，已跳过 GitHub 上传（前 4 步已完成）" >&2
            exit 0
        fi
    fi
    PUB_ARGS=""
    if [ "$DEPRECATE_OLD" = 1 ]; then PUB_ARGS="--deprecate-old"; fi
    python3 "$TOOLS_DIR/github_publish.py" "$ZIP" "$VER" "$CODE" --repo "$PUB_REPO" --confirm $PUB_ARGS
else
    echo "[5/5] 跳过 GitHub 上传（未指定 --publish-github；未经用户允许不得上传）" >&2
fi
