#!/usr/bin/env bash
set -euo pipefail

ANDROID_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$ANDROID_DIR/../.." && pwd)"

WEB_DIR="$REPO_ROOT/apps/cadcraft-web"
WEB_DIST="$REPO_ROOT/dist/web"
ANDROID_ASSETS="$ANDROID_DIR/app/src/main/assets/web"

echo "==> Building CADCraft WebAssembly frontend"
cd "$WEB_DIR"
trunk build --release

test -f "$WEB_DIST/index.html" || {
    echo "ERROR: Missing WebAssembly frontend build."
    exit 1
}

echo "==> Copying frontend to Android assets"
rm -rf "$ANDROID_ASSETS"
mkdir -p "$ANDROID_ASSETS"
cp -a "$WEB_DIST/." "$ANDROID_ASSETS/"

# versionCode = commits on this branch (only grows along lamb); versionName = <count>-<short sha>.
VERSION_CODE="$(git -C "$REPO_ROOT" rev-list --count HEAD)"
VERSION_NAME="$VERSION_CODE-$(git -C "$REPO_ROOT" rev-parse --short=7 HEAD)"
APK_DIR="$ANDROID_DIR/app/build/outputs/apk/debug"

echo "==> Building Android APK $VERSION_NAME"
cd "$ANDROID_DIR"
./gradlew assembleDebug -PlambVersionCode="$VERSION_CODE" -PlambVersionName="$VERSION_NAME"

# Read by the LAMB repo's scripts/deploy.sh --apk, which publishes the APK with a manifest.
printf '{"versionCode": %s, "versionName": "%s"}\n' "$VERSION_CODE" "$VERSION_NAME" > "$APK_DIR/version.json"

echo
echo "Build complete:"
echo "$APK_DIR/app-debug.apk ($VERSION_NAME)"
