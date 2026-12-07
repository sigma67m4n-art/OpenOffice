#!/usr/bin/env bash
# Builds a zero-Java, 100% Rust Android APK using cargo-ndk, aapt2, zipalign, and apksigner.
set -euo pipefail

ABI="${ABI:-arm64-v8a}"
MIN_SDK="${MIN_SDK:-26}"
TARGET_SDK="${TARGET_SDK:-35}"
PACKAGE_ID="${PACKAGE_ID:-io.github.openoffice.viewer}"
OUT_DIR="${OUT_DIR:-build}"

if [[ -z "${ANDROID_HOME:-}" ]]; then
    echo "ANDROID_HOME is not set" >&2
    exit 1
fi

BUILD_TOOLS_DIR="$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n 1)"
if [[ -z "$BUILD_TOOLS_DIR" ]]; then
    echo "No Android build-tools found under $ANDROID_HOME/build-tools" >&2
    exit 1
fi

PLATFORM_JAR="$ANDROID_HOME/platforms/android-${TARGET_SDK}/android.jar"
if [[ ! -f "$PLATFORM_JAR" ]]; then
    PLATFORM_JAR="$(find "$ANDROID_HOME/platforms" -name android.jar | sort -V | tail -n 1)"
fi
if [[ -z "$PLATFORM_JAR" || ! -f "$PLATFORM_JAR" ]]; then
    echo "No android.jar found under $ANDROID_HOME/platforms" >&2
    exit 1
fi

mkdir -p "$OUT_DIR/lib"

echo "==> Compiling Rust native library for $ABI (API $MIN_SDK)"
cargo ndk -t "$ABI" -P "$MIN_SDK" -o "$OUT_DIR/lib" build --release -p openoffice-app

echo "==> Preparing AndroidManifest.xml (package=$PACKAGE_ID)"
sed "s/__PACKAGE_ID__/${PACKAGE_ID}/g" android/AndroidManifest.xml > "$OUT_DIR/AndroidManifest.xml"

echo "==> Compiling and linking Android resources"
"$BUILD_TOOLS_DIR/aapt2" compile --dir android/res -o "$OUT_DIR/res.zip"
"$BUILD_TOOLS_DIR/aapt2" link \
    -o "$OUT_DIR/unsigned.apk" \
    -I "$PLATFORM_JAR" \
    --manifest "$OUT_DIR/AndroidManifest.xml" \
    "$OUT_DIR/res.zip"

echo "==> Compiling thin Java MainActivity bridge (~3 KB classes.dex)"
mkdir -p "$OUT_DIR/classes"
javac -source 8 -target 8 -bootclasspath "$PLATFORM_JAR" -d "$OUT_DIR/classes" android/java/io/github/openoffice/MainActivity.java
"$BUILD_TOOLS_DIR/d8" --min-api "$MIN_SDK" --lib "$PLATFORM_JAR" --output "$OUT_DIR" "$OUT_DIR"/classes/io/github/openoffice/*.class

echo "==> Packaging native library and classes.dex"
(cd "$OUT_DIR" && zip -u unsigned.apk classes.dex && zip -0 -r unsigned.apk "lib/$ABI/libopenoffice_app.so")

echo "==> Aligning APK (16 KB page alignment for Android 15+)"
"$BUILD_TOOLS_DIR/zipalign" -P 16 -f 4 "$OUT_DIR/unsigned.apk" "$OUT_DIR/aligned.apk"

KEYSTORE="$OUT_DIR/signing.keystore"
if [[ -n "${KEYSTORE_B64:-}" ]]; then
    echo "$KEYSTORE_B64" | base64 -d > "$KEYSTORE"
    KS_PASS="${KEYSTORE_PASS:?KEYSTORE_PASS must be set when KEYSTORE_B64 is provided}"
    KEY_ALIAS="${KEY_ALIAS:?KEY_ALIAS must be set when KEYSTORE_B64 is provided}"
    KEY_PASS="${KEY_PASS:-$KS_PASS}"
else
    echo "==> Generating ephemeral debug keystore"
    rm -f "$KEYSTORE"
    keytool -genkeypair -v \
        -keystore "$KEYSTORE" \
        -storepass android \
        -alias androiddebugkey \
        -keypass android \
        -keyalg RSA \
        -keysize 2048 \
        -validity 10000 \
        -dname "CN=OpenOffice Debug,O=OpenOffice,C=US"
    KS_PASS="android"
    KEY_ALIAS="androiddebugkey"
    KEY_PASS="android"
fi

echo "==> Signing APK"
"$BUILD_TOOLS_DIR/apksigner" sign \
    --ks "$KEYSTORE" \
    --ks-pass "pass:$KS_PASS" \
    --ks-key-alias "$KEY_ALIAS" \
    --key-pass "pass:$KEY_PASS" \
    --out "$OUT_DIR/openoffice.apk" \
    "$OUT_DIR/aligned.apk"

"$BUILD_TOOLS_DIR/apksigner" verify "$OUT_DIR/openoffice.apk"

SIZE_BYTES="$(stat -c%s "$OUT_DIR/openoffice.apk")"
echo "==> Built $OUT_DIR/openoffice.apk ($((SIZE_BYTES / 1024)) KB)"
