#!/bin/sh
# 构建 Android arm64 的 scripts/mu；hook 源码比 APK 新（或传 --hook）时重建 LSPosed 小模块 APK。
# cargo 与 hook 构建互不依赖，并行执行；成功各留一句结论，失败整份输出供上层分级。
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

mkdir -p "$ROOT_DIR/temp"
CARGO_LOG=$(mktemp "$ROOT_DIR/temp/build-cargo.XXXXXX")
HOOK_LOG=$(mktemp "$ROOT_DIR/temp/build-hook.XXXXXX")

# 两路并行：各写各的产物（rust/target 与 hook/build），无冲突。
cargo build --release --manifest-path "$ROOT_DIR/rust/Cargo.toml" --target aarch64-linux-android \
    >"$CARGO_LOG" 2>&1 &
CARGO_PID=$!
if [ "$NEED_HOOK" = 1 ]; then
    sh "$ROOT_DIR/hook/build.sh" >"$HOOK_LOG" 2>&1 &
    HOOK_PID=$!
fi

CARGO_RC=0
wait "$CARGO_PID" || CARGO_RC=$?
HOOK_RC=0
if [ -n "${HOOK_PID:-}" ]; then
    wait "$HOOK_PID" || HOOK_RC=$?
fi

if [ "$CARGO_RC" -ne 0 ] || [ "$HOOK_RC" -ne 0 ]; then
    if [ "$CARGO_RC" -ne 0 ]; then
        echo "[build] cargo 失败 rc=$CARGO_RC，完整输出：" >&2
        cat "$CARGO_LOG" >&2
    fi
    if [ "$HOOK_RC" -ne 0 ]; then
        echo "[build] hook 失败 rc=$HOOK_RC，完整输出：" >&2
        cat "$HOOK_LOG" >&2
    fi
    rm -f "$CARGO_LOG" "$HOOK_LOG"
    exit 1
fi

cp "$ROOT_DIR/rust/target/aarch64-linux-android/release/mu" "$ROOT_DIR/scripts/mu"
chmod 755 "$ROOT_DIR/scripts/mu"
rm -f "$CARGO_LOG" "$HOOK_LOG"

if [ "$NEED_HOOK" = 1 ]; then
    echo "[build] OK: mu $(wc -c < "$ROOT_DIR/scripts/mu" | tr -d ' ') bytes；Hook APK 已重建" >&2
else
    echo "[build] OK: mu $(wc -c < "$ROOT_DIR/scripts/mu" | tr -d ' ') bytes；Hook APK 无变更，跳过" >&2
fi
