#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")" && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME}}
bt="$sdk/build-tools/34.0.0"
ndk="$sdk/ndk/26.3.11579264/toolchains/llvm/prebuilt/linux-x86_64/bin"
abi=${1:?Pass an ABI}
apk=$(realpath -m -- "${2:?Pass output APK}")
case "$abi" in
  arm64-v8a) target=aarch64-linux-android;;
  x86_64) target=x86_64-linux-android;;
  *) exit 2;;
esac
cd "$root"
targetdir=$(realpath -m -- "${CARGO_TARGET_DIR:-target}")
clang="$ndk/${target}24-clang"
case "$target" in
  aarch64-linux-android) export CC_aarch64_linux_android="$clang" CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang" AR_aarch64_linux_android="$ndk/llvm-ar";;
  x86_64-linux-android) export CC_x86_64_linux_android="$clang" CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$clang" AR_x86_64_linux_android="$ndk/llvm-ar";;
esac
features=()
manifest=AndroidManifest.xml
case "${3:-}" in
  '') ;;
  mobile-ui|ui-ci) features=(--features "$3"); manifest=MobileManifest.xml ;;
  *) exit 2 ;;
esac
cargo build --locked --release --target "$target" --target-dir "$targetdir" "${features[@]}"
lib="$targetdir/$target/release/libv2rust_ui.so"
"$ndk/llvm-nm" --dynamic --defined-only "$lib" | awk '$3=="android_main" {m=1} $3=="ANativeActivity_onCreate" {a=1} END {exit !(m && a)}'
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/stage/lib/$abi" "$(dirname -- "$apk")"
cp "$lib" "$work/stage/lib/$abi/"
"$bt/aapt2" link -o "$work/raw.apk" -I "$sdk/platforms/android-34/android.jar" --manifest "$manifest" --version-code 1 --version-name 0.1.0
if [[ $manifest == MobileManifest.xml ]]; then
  mkdir -p "$work/classes" "$work/dex"
  aj="$sdk/platforms/android-34/android.jar"
  javac --release 8 -classpath "$aj" -d "$work/classes" MobileActivity.java
  jar --create --file "$work/activity.jar" -C "$work/classes" .
  "$bt/d8" --lib "$aj" --min-api 24 --output "$work/dex" "$work/activity.jar"
  (cd "$work/dex" && zip -q "$work/raw.apk" classes.dex)
fi
(cd "$work/stage" && zip -qr "$work/raw.apk" lib)
"$bt/zipalign" -f 4 "$work/raw.apk" "$work/aligned.apk"
keytool -genkeypair -keystore "$work/test.jks" -storepass android -keypass android \
  -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 90 -dname 'CN=v2rust CI'
"$bt/apksigner" sign --ks "$work/test.jks" --ks-pass pass:android --key-pass pass:android \
  --v4-signing-enabled false --out "$apk" "$work/aligned.apk"
"$bt/apksigner" verify "$apk"
"$bt/aapt2" dump badging "$apk" > "$work/badging.txt"
grep -F "native-code: '$abi'" "$work/badging.txt"
if [[ $manifest == MobileManifest.xml ]]; then
  grep -F "launchable-activity: name='com.v2rust.client.phase3.MobileActivity'" "$work/badging.txt"
else
  grep -F "launchable-activity: name='android.app.NativeActivity'" "$work/badging.txt"
fi
sha256sum "$apk"
