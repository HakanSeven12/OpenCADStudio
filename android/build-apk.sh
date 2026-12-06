#!/usr/bin/env bash
# Build the release APK for one target (default aarch64-linux-android).
#
# cargo-apk packages the native code but has no Java step, so the activity's
# class (java/) is compiled here, added as classes.dex, and the APK aligned
# and signed again with cargo-apk's key: CARGO_APK_RELEASE_KEYSTORE and
# CARGO_APK_RELEASE_KEYSTORE_PASSWORD.
set -euo pipefail
target=${1:-aarch64-linux-android}
here=$(cd "$(dirname "$0")" && pwd)
sdk=${ANDROID_HOME:-$ANDROID_SDK_ROOT}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
jar=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)/android.jar
apk=${CARGO_TARGET_DIR:-$here/../target}/release/apk/OpenCADStudio.apk
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cargo apk build --release -p ocs-android --target "$target"

javac -nowarn -source 8 -target 8 -bootclasspath "$jar" -d "$work/classes" \
  "$here"/java/org/opencadstudio/app/*.java
"$tools/d8" --release --min-api 26 --lib "$jar" --output "$work" \
  $(find "$work/classes" -name '*.class')
(cd "$work" && "$tools/aapt" add "$apk" classes.dex >/dev/null)
"$tools/zipalign" -f 4 "$apk" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$CARGO_APK_RELEASE_KEYSTORE" \
  --ks-pass env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD --out "$apk" "$work/aligned.apk"
echo "$apk"
