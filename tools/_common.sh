#!/bin/sh
# 工具脚本共享配置（由 tools/*.sh source，不单独执行）。
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
ROOT_DIR=$(cd "$TOOLS_DIR/.." && pwd)

DEVKIT=${DEVKIT:-/home/analytical-cn/Data/devkit}
RUST_ENV=${RUST_ENV:-$DEVKIT/env/rust.env}
ADB=${ADB:-$DEVKIT/bin/adb}
# 未设置 MU_DEVICE 时自动从在线设备中挑选型号匹配者（USB/无线序列号均可）；
# 也可显式 MU_DEVICE=<序列号> 指定。
MU_DEVICE_MODEL=${MU_DEVICE_MODEL:-TB322FC}
DEVICE=${MU_DEVICE:-}
MODEL=""
NDK_CLANG=${NDK_CLANG:-$DEVKIT/toolchain/android-sdk/ndk/27.1.12297006/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang}
GITHUB_TOKEN_FILE=${GITHUB_TOKEN_FILE:-$DEVKIT/github-update/token.txt}

module_id() {
    sed -n 's/^id=//p' "$ROOT_DIR/module.prop" | head -n 1 | tr -d '\r'
}

module_version() {
    sed -n 's/^version=//p' "$ROOT_DIR/module.prop" | head -n 1 | tr -d '\r'
}

module_code() {
    sed -n 's/^versionCode=//p' "$ROOT_DIR/module.prop" | head -n 1 | tr -d '\r'
}

zip_path() {
    printf '%s/Module-Updater-%s.zip\n' "$ROOT_DIR" "$(module_version)"
}

# 校验目标平板在线且型号匹配，避免误操作其它设备；成功后设置 MU_DEVICE/MODEL。
require_device() {
    [ -x "$ADB" ] || { echo "缺少 adb: $ADB" >&2; exit 1; }
    DEVICE=""
    MODEL=""
    if [ -n "${MU_DEVICE:-}" ]; then
        DEVICE=$MU_DEVICE
        STATE=$("$ADB" -s "$DEVICE" get-state 2>/dev/null | tr -d '\r' || true)
        [ "$STATE" = "device" ] || { echo "设备未连接: $DEVICE (state=${STATE:-none})" >&2; exit 1; }
        MODEL=$("$ADB" -s "$DEVICE" shell getprop ro.product.model 2>/dev/null | tr -d '\r\n')
    else
        for s in $("$ADB" devices 2>/dev/null | tail -n +2 | awk '$2=="device"{print $1}'); do
            m=$("$ADB" -s "$s" shell getprop ro.product.model 2>/dev/null | tr -d '\r\n')
            if [ "$m" = "$MU_DEVICE_MODEL" ]; then
                DEVICE=$s
                MODEL=$m
                break
            fi
        done
        [ -n "$DEVICE" ] || {
            echo "没有在线且型号为 $MU_DEVICE_MODEL 的设备（可用 MU_DEVICE=<序列号> 指定）" >&2
            exit 1
        }
    fi
    [ "$MODEL" = "$MU_DEVICE_MODEL" ] || {
        echo "设备型号不符: 期望 $MU_DEVICE_MODEL，实际 $MODEL（$DEVICE）；中止（不执行任何设备写入）" >&2
        exit 1
    }
    MU_DEVICE=$DEVICE
}

# 失败日志分级输出：仍一次性吐出全部内容，但把错误/警告行按级别置顶标注，便于快速定位。
# 用法: dump_failed_log <标签> <日志文件>
dump_failed_log() {
    LABEL=$1
    LOG=$2
    printf '===== %s 报错分级 =====\n' "$LABEL" >&2
    awk '
    {
        line = $0
        low = tolower(line)
        if (low ~ /失败|错误|拒绝|不存在|未找到|未连接|没有在线|型号不符|缺少|缺失|不符|不一致|未变化|找不到|无 root|不可|中止|异常|inaccessible|not found|no such file|permission denied|denied|error|failed|abort|rc=[1-9]/ || line ~ /失败|错误|拒绝|不存在|未找到|未连接|没有在线|型号不符|缺少|缺失|不符|不一致|未变化|找不到|无 root|不可|中止|异常/) {
            err = err sprintf("[ERROR] %4d  %s\n", NR, line)
        } else if (low ~ /warn|注意|跳过|未匹配到|missing/ || line ~ /警告|注意|跳过|未匹配到/) {
            wrn = wrn sprintf("[WARN]  %4d  %s\n", NR, line)
        }
    }
    END {
        if (err != "") printf "%s", err
        if (wrn != "") printf "%s", wrn
        if (err == "" && wrn == "") print "(无显式错误行，详见下方完整日志)"
    }
    ' "$LOG" >&2
    printf '===== %s 完整日志 =====\n' "$LABEL" >&2
    cat "$LOG" >&2
}
