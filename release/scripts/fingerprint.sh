#!/usr/bin/env bash
# @behavior: fingerprint
# @requires: resolve-version
# @reads: none
# @writes: fingerprint
# @side-effect: no
# @idempotent: yes
# 指纹输入 = 源码 + 依赖声明 + 工具链版本（§8），与上次记录比对产出需重编标记。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
FW_DIR="$FRAMEWORK_PROJECT/.framework"
mkdir -p "$FW_DIR"
FP_FILE="$FW_DIR/fingerprint-$FRAMEWORK_CHANNEL.txt"
NEW=$( {
    find "$PROJECT_ROOT/rust/src" "$PROJECT_ROOT/hook/src" "$PROJECT_ROOT/hook/res" \
        "$PROJECT_ROOT/hook/api-src" "$PROJECT_ROOT/hook/assets" -type f -print0 2>/dev/null \
        | sort -z | xargs -0 -r sha256sum || true
    sha256sum "$PROJECT_ROOT/hook/AndroidManifest.xml" "$PROJECT_ROOT/hook/build.sh" \
        "$PROJECT_ROOT/tools/build.sh" "$PROJECT_ROOT/rust/Cargo.lock" "$PROJECT_ROOT/rust/Cargo.toml" \
        2>/dev/null || true
    rustc --version 2>/dev/null || true
} | sha256sum | cut -d' ' -f1)
OLD=$(cat "$FP_FILE" 2>/dev/null || true)
if [ "$NEW" = "$OLD" ]; then NEED=no; else NEED=yes; fi
printf '%s\n' "$NEW" > "$FP_FILE"
manifest_set need_build "$NEED"
emit "{\"fingerprint\":\"$NEW\",\"need_build\":\"$NEED\"}"
