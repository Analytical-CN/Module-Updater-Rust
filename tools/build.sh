#!/bin/sh
# 构建 Android arm64 的 scripts/mu；hook 源码比 APK 新（或传 --hook）时重建 LSPosed 小模块 APK。
# 不改变版本号，不触碰 Git / GitHub。
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

FORCE_HOOK=0
for a in "$@"; do
    case "$a" in
        --hook) FORCE_HOOK=1 ;;
        *) echo "用法: sh tools/build.sh [--hook]" >&2; exit 2 ;;
    esac
done

[ -f "$RUST_ENV" ] || { echo "缺少 Rust 环境文件: $RUST_ENV" >&2; exit 1; }
# shellcheck disable=SC1090
. "$RUST_ENV"
[ -x "$NDK_CLANG" ] || { echo "缺少 NDK 链接器: $NDK_CLANG" >&2; exit 1; }
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=${CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER:-$NDK_CLANG}

echo "[build] cargo build --release --target aarch64-linux-android" >&2
cargo build --release --manifest-path "$ROOT_DIR/rust/Cargo.toml" --target aarch64-linux-android >&2
cp "$ROOT_DIR/rust/target/aarch64-linux-android/release/mu" "$ROOT_DIR/scripts/mu"
chmod 755 "$ROOT_DIR/scripts/mu"

APK="$ROOT_DIR/hook/out/ModuleUpdaterHook.apk"
NEED_HOOK=$FORCE_HOOK
if [ "$NEED_HOOK" = 0 ]; then
    if [ ! -f "$APK" ]; then
        NEED_HOOK=1
    elif [ -n "$(find "$ROOT_DIR/hook/src" "$ROOT_DIR/hook/res" "$ROOT_DIR/hook/AndroidManifest.xml" \
        -type f -newer "$APK" 2>/dev/null | head -n 1)" ]; then
        NEED_HOOK=1
    fi
fi
if [ "$NEED_HOOK" = 1 ]; then
    echo "[build] hook/build.sh（重建 ModuleUpdaterHook.apk）" >&2
    sh "$ROOT_DIR/hook/build.sh" >&2
else
    echo "[build] Hook APK 无变更，跳过重建" >&2
fi

echo "[build] OK: scripts/mu $(wc -c < "$ROOT_DIR/scripts/mu" | tr -d ' ') bytes" >&2
