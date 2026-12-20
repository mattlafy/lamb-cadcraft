#!/usr/bin/env bash
# Build the native Android app: the Rust library with cargo-ndk, then a debug APK around it.
#   build-android.sh             arm64 phones
#   build-android.sh --emulator  and x86_64, for an emulator
#   build-android.sh --check     clippy for arm64 only, no APK
# Needs JAVA_HOME, ANDROID_HOME, ANDROID_NDK_HOME (r28), cargo-ndk, and the Rust targets
# aarch64-linux-android and x86_64-linux-android.
set -euo pipefail

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$APP_DIR/../.." && pwd)"
ANDROID_DIR="$APP_DIR/android"
JNI_LIBS="$ANDROID_DIR/app/src/main/jniLibs"
# The manifest's minSdk.
PLATFORM=26

ABIS=(-t arm64-v8a)
case "${1:-}" in
    "") ;;
    --emulator) ABIS+=(-t x86_64) ;;
    --check)
        cd "$REPO_ROOT"
        cargo ndk "${ABIS[@]}" -P "$PLATFORM" clippy --release -p cadcraft-android -- -D warnings
        exit 0
        ;;
    *)
        echo "ERROR: unknown option $1 (--emulator or --check)" >&2
        exit 2
        ;;
esac

# versionCode = commits on this branch (only grows along lamb); versionName = <count>-<short sha>.
VERSION_CODE="$(git -C "$REPO_ROOT" rev-list --count HEAD)"
VERSION_NAME="$VERSION_CODE-$(git -C "$REPO_ROOT" rev-parse --short=7 HEAD)"
APK_DIR="$ANDROID_DIR/app/build/outputs/apk/debug"

echo "==> Building the Rust library"
# Emptied first, so an architecture not asked for this time is not packaged.
rm -rf "$JNI_LIBS"
cd "$REPO_ROOT"
cargo ndk "${ABIS[@]}" -P "$PLATFORM" -o "$JNI_LIBS" build --release -p cadcraft-android

echo "==> Building Android APK $VERSION_NAME"
cd "$ANDROID_DIR"
./gradlew assembleDebug -PlambVersionCode="$VERSION_CODE" -PlambVersionName="$VERSION_NAME"

# Read by the LAMB repo's scripts/deploy.sh --apk, which publishes the APK with a manifest.
printf '{"versionCode": %s, "versionName": "%s"}\n' "$VERSION_CODE" "$VERSION_NAME" > "$APK_DIR/version.json"

echo
echo "Build complete:"
echo "$APK_DIR/app-debug.apk ($VERSION_NAME)"
