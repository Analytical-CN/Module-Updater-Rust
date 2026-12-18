#!/bin/sh
# 构建极简 LSPosed 模块 APK（纯 Java，无 Gradle）。
# 工具链来自 devkit；产物 hook/out/ModulesUpdaterHook.apk。
set -e
HERE=$(cd "$(dirname "$0")" && pwd)

SDK=${ANDROID_SDK_ROOT:-/home/analytical-cn/Data/devkit/toolchain/android-sdk}
BT="$SDK/build-tools/34.0.0"
AJ="$SDK/platforms/android-34/android.jar"
JDK=${JAVA_HOME:-/home/analytical-cn/Data/devkit/jdk/17}
JAVA="$JDK/bin/java"
JAVAC="$JDK/bin/javac"
KEYTOOL="$JDK/bin/keytool"
JFLAGS="-Xmx512m -XX:ActiveProcessorCount=1 -XX:+UseSerialGC"

[ -x "$JAVA" ] || { echo "缺 JDK: $JDK" >&2; exit 1; }
[ -f "$AJ" ] || { echo "缺 android.jar: $AJ" >&2; exit 1; }

B="$HERE/build"
KS="$HERE/keystore.jks"
OUT="$HERE/out"
rm -rf "$B"
mkdir -p "$B/stub" "$B/classes" "$B/dex" "$OUT"

echo "[1/6] 编译资源"
"$BT/aapt2" compile --dir "$HERE/res" -o "$B/res.zip"
"$BT/aapt2" link -o "$B/base.apk" -I "$AJ" \
    --manifest "$HERE/AndroidManifest.xml" -A "$HERE/assets" -R "$B/res.zip" \
    --auto-add-overlay \
    --min-sdk-version 26 --target-sdk-version 34

echo "[2/6] 编译 Xposed API 桩"
find "$HERE/api-src" -name '*.java' -print0 | xargs -0 "$JAVAC" \
    -J-Xmx512m -J-XX:ActiveProcessorCount=1 -J-XX:+UseSerialGC \
    --release 8 -cp "$AJ" -d "$B/stub"

echo "[3/6] 编译 Hook 模块"
find "$HERE/src" -name '*.java' -print0 | xargs -0 "$JAVAC" \
    -J-Xmx512m -J-XX:ActiveProcessorCount=1 -J-XX:+UseSerialGC \
    --release 8 -cp "$AJ:$B/stub" -d "$B/classes"

echo "[4/6] 转 dex"
find "$B/classes" -name '*.class' -print0 | xargs -0 "$JAVA" $JFLAGS \
    -cp "$BT/lib/d8.jar" com.android.tools.r8.D8 \
    --release --min-api 26 --lib "$AJ" --output "$B/dex"
ls -l "$B/dex/classes.dex" >/dev/null

echo "[5/6] 打包对齐"
cp "$B/base.apk" "$B/unsigned.apk"
(cd "$B/dex" && zip -q "$B/unsigned.apk" classes.dex)
"$BT/zipalign" -f 4 "$B/unsigned.apk" "$B/aligned.apk"

echo "[6/6] 签名"
if [ ! -f "$KS" ]; then
    "$KEYTOOL" -J-Xmx256m -J-XX:ActiveProcessorCount=1 -J-XX:+UseSerialGC \
        -genkeypair -keystore "$KS" -alias modulesupdater-hook \
        -keyalg RSA -keysize 2048 -validity 10000 \
        -storepass modulesupdater-hook -keypass modulesupdater-hook \
        -dname "CN=Modules Updater Hook, O=Analytical_CN, C=CN"
fi
"$JAVA" "-Xmx256m" -XX:ActiveProcessorCount=1 -XX:+UseSerialGC \
    -jar "$BT/lib/apksigner.jar" sign \
    --ks "$KS" --ks-key-alias modulesupdater-hook \
    --ks-pass pass:modulesupdater-hook --key-pass pass:modulesupdater-hook \
    --v4-signing-enabled false --out "$OUT/ModulesUpdaterHook.apk" "$B/aligned.apk"
echo "OK: $OUT/ModulesUpdaterHook.apk ($(stat -c %s "$OUT/ModulesUpdaterHook.apk") bytes)"
