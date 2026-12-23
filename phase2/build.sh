#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")" && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME}}
bt="$sdk/build-tools/34.0.0"
ndk="$sdk/ndk/26.3.11579264/toolchains/llvm/prebuilt/linux-x86_64/bin"
abi=${1:?Pass an ABI}
apk=$(realpath -m -- "${2:?Pass output APK}")
aar=
[[ -z ${LIBBOX_AAR:-} ]] || aar=$(realpath -m -- "$LIBBOX_AAR")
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
  vpn-ci) features=(--features vpn-ci); manifest=Phase4Manifest.xml ;;
  net-ci) features=(--features net-ci); manifest=ReleaseManifest.xml ;;
  release) features=(--features release); manifest=ReleaseManifest.xml ;;
  # The release shape plus the hook reader, for the tab smoke only: the deliverable
  # itself is built with release and is checked to carry no hook at all.
  smoke-hook) features=(--features smoke-hook); manifest=ReleaseManifest.xml ;;
  *) exit 2 ;;
esac
# The version the About card shows comes from the same place the APK's versionName does,
# so the two cannot drift apart.
read -r version_code version_name < <(bash "$root/../ci/version.sh" "${V2RUST_VERSION:-0.1.1}")
export V2RUST_VERSION_NAME="$version_name"
cargo build --locked --release --target "$target" --target-dir "$targetdir" "${features[@]}"
lib="$targetdir/$target/release/libv2rust_ui.so"
"$ndk/llvm-nm" --dynamic --defined-only "$lib" | awk '$3=="android_main" {m=1} $3=="ANativeActivity_onCreate" {a=1} END {exit !(m && a)}'
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/stage/lib/$abi" "$(dirname -- "$apk")"
if [[ $manifest == Phase4Manifest.xml || $manifest == ReleaseManifest.xml ]]; then
  [[ -n ${LIBBOX_AAR:-} ]] || { echo "Pass LIBBOX_AAR with the libbox AAR for $abi" >&2; exit 1; }
  mkdir -p "$work/aar"
  unzip -q -o "$aar" -d "$work/aar"
  [[ -f "$work/aar/jni/$abi/libbox.so" ]] || { echo "The AAR has no $abi libbox.so" >&2; exit 1; }
  cp "$work/aar/jni/$abi/libbox.so" "$work/stage/lib/$abi/"
fi
cp "$lib" "$work/stage/lib/$abi/"
# The version comes from the tag, never from this file: see ci/version.sh. It was read
# before the build so the About card could be stamped with it.
# The icon, the label and the theme are resources: without them the launcher draws the
# framework's default and resources.arsc stays empty.
# extractNativeLibs=false keeps the libraries compressed-free inside the APK and maps
# them from it, so an install does not unpack a second copy on the device. zipalign -p
# is what makes that mapping possible, and it only applies to stored entries.
zip_opts=(-r)
align_opts=(-f 4)
link_manifest="$manifest"
# The network gate fetches a subscription from the relay on the host, and the emulator
# reaches it over plain HTTP. Android refuses cleartext to anything by default from API
# 28, so the gate's own build says yes; a release build never gets this line, and
# ci/verify-apk.py fails the shipped APK if the attribute survives into it.
if [[ $manifest == ReleaseManifest.xml && ${features[*]:-} == *net-ci* ]]; then
  sed 's/android:allowBackup="false"/android:allowBackup="false" android:usesCleartextTraffic="true"/' \
    "$manifest" > "$work/net-manifest.xml"
  link_manifest="$work/net-manifest.xml"
fi
if [[ ${EXTRACT_NATIVE_LIBS:-true} == false ]]; then
  sed 's/android:extractNativeLibs="true"/android:extractNativeLibs="false"/' "$manifest" > "$work/unpacked-manifest.xml"
  link_manifest="$work/unpacked-manifest.xml"
  zip_opts=(-0 -r)
  align_opts=(-p -f 4)
fi
res_zip=()
if [[ -d "$root/res" ]]; then
  "$bt/aapt2" compile --dir "$root/res" -o "$work/res.zip"
  res_zip=( "$work/res.zip" )
fi
"$bt/aapt2" link -o "$work/raw.apk" -I "$sdk/platforms/android-34/android.jar" --manifest "$link_manifest" \
  --version-code "$version_code" --version-name "$version_name" ${res_zip[@]+"${res_zip[@]}"}
if [[ $manifest == MobileManifest.xml ]]; then
  mkdir -p "$work/classes" "$work/dex"
  aj="$sdk/platforms/android-34/android.jar"
  javac --release 8 -classpath "$aj" -d "$work/classes" MobileActivity.java Vault.java
  jar --create --file "$work/activity.jar" -C "$work/classes" .
  "$bt/d8" --lib "$aj" --min-api 24 --output "$work/dex" "$work/activity.jar"
  (cd "$work/dex" && zip -q "$work/raw.apk" classes.dex)
fi
if [[ $manifest == Phase4Manifest.xml || $manifest == ReleaseManifest.xml ]]; then
  mkdir -p "$work/classes" "$work/dex"
  aj="$sdk/platforms/android-34/android.jar"
  libjars="$work/aar/classes.jar"
  # The CI gates drive the app through a test hook in ConnectedActivity. A release build
  # carries none of it: everything between the markers is removed before javac sees it, and
  # ci/verify-apk.py fails the release if any of it survives into the APK.
  # The smoke-hook build is the release build plus the Rust reader the tab smoke asks its
  # screens through, so the Java test hook is removed from it exactly as it is from the
  # deliverable: the second shape has to differ by that reader and nothing else.
  activity=ConnectedActivity.java
  if [[ $manifest == ReleaseManifest.xml && ( ${features[*]:-} == *release* || ${features[*]:-} == *smoke-hook* ) ]]; then
    sed '/<test-hook>/,/<\/test-hook>/d' ConnectedActivity.java > "$work/ConnectedActivity.java"
    activity="$work/ConnectedActivity.java"
  fi
  javac --release 8 -classpath "$aj:$libjars" -d "$work/classes" \
    MobileActivity.java "$activity" MobileVpn.java LatencyProbe.java AppUsage.java Vault.java \
    Tunnel.java V2rustTile.java \
    "$root/../app/src/com/v2rust/client/Config.java" \
    "$root/../app/src/com/v2rust/client/Builder.java" \
    "$root/../app/src/com/v2rust/client/Platform.java" \
    "$root/../app/src/com/v2rust/client/AppList.java"
  jar --create --file "$work/activity.jar" -C "$work/classes" .
  # The library classes must be inside the dex: Android has no libbox on the device.
  "$bt/d8" --lib "$aj" --min-api 24 --output "$work/dex" "$work/activity.jar" "$libjars"
  (cd "$work/dex" && zip -q "$work/raw.apk" classes*.dex)
fi
mkdir -p "$work/stage/assets"
# The APK redistributes a GPL-3 sing-box binary, so the licence, the notice and the
# source offer travel inside it, under the same names the Windows package uses. A
# build whose assets/ is missing any of them fails in ci/verify-apk.py, so this
# cannot drift back to a 22-entry APK with no licence in it.
cp "$root/../COPYING" "$work/stage/assets/LICENSE-GPL-3.0.txt"
cp "$root/../SING-BOX-LICENSE" "$work/stage/assets/LICENSE-singbox.txt"
cp "$root/../NOTICE.txt" "$work/stage/assets/NOTICE.txt"
cp "$root/../SOURCE-OFFER.txt" "$work/stage/assets/SOURCE-OFFER.txt"
{
  echo "version=$version_name"
  echo "versionCode=$version_code"
  echo "commit=$(git -C "$root" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "tag=${V2RUST_VERSION:-unknown}"
  echo "built=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  for line in version commit go; do
    value=$(grep -E "^$line=" "$root/../core/VERSION" | cut -d= -f2-)
    echo "core.$line=${value:-unknown}"
  done
  # Both halves of "one core, one digest": the version above is the one Windows
  # ships, and the digest is of the libbox.so actually inside this APK, so the
  # next bundle can tell a stale APK from a current one without trusting a note.
  if [[ -f "$work/stage/lib/$abi/libbox.so" ]]; then
    echo "core.digest=sha256:$(sha256sum "$work/stage/lib/$abi/libbox.so" | cut -d' ' -f1)"
  else
    echo "core.digest=unknown"
  fi
} > "$work/stage/assets/BUILD.txt"
cat "$work/stage/assets/BUILD.txt"
(cd "$work/stage" && zip -q ${zip_opts[@]+"${zip_opts[@]}"} "$work/raw.apk" lib assets)
"$bt/zipalign" ${align_opts[@]+"${align_opts[@]}"} "$work/raw.apk" "$work/aligned.apk"
# A release build is signed with the app's own key, so an install can update in place.
# Anything built for the emulator is signed with a throwaway key: it is installed on a
# fresh image every run and must never look like the app he runs.
if [[ -n ${SIGN_KEYSTORE:-} ]]; then
  : "${SIGN_STOREPASS:?Set SIGN_STOREPASS with SIGN_KEYSTORE}"
  : "${SIGN_KEYALIAS:?Set SIGN_KEYALIAS with SIGN_KEYSTORE}"
  : "${SIGN_KEYPASS:?Set SIGN_KEYPASS with SIGN_KEYSTORE}"
  "$bt/apksigner" sign --ks "$SIGN_KEYSTORE" --ks-pass "pass:$SIGN_STOREPASS" \
    --ks-key-alias "$SIGN_KEYALIAS" --key-pass "pass:$SIGN_KEYPASS" \
    --v1-signing-enabled true --v2-signing-enabled true --v4-signing-enabled false \
    --out "$apk" "$work/aligned.apk"
elif [[ ${REQUIRE_RELEASE_KEY:-} == 1 ]]; then
  echo 'This build must be signed with the app key: set SIGN_KEYSTORE, SIGN_STOREPASS, SIGN_KEYALIAS and SIGN_KEYPASS.' >&2
  exit 1
elif [[ ${V2RUST_VERSION:-} == android-* ]]; then
  echo 'A build for a release tag is never signed with a throwaway key.' >&2
  exit 1
else
  keytool -genkeypair -keystore "$work/test.jks" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 90 -dname 'CN=v2rust CI'
  "$bt/apksigner" sign --ks "$work/test.jks" --ks-pass pass:android --key-pass pass:android \
    --v4-signing-enabled false --out "$apk" "$work/aligned.apk"
fi
"$bt/apksigner" verify "$apk"
"$bt/apksigner" verify --print-certs "$apk" | grep -E 'Signer #1 certificate (DN|SHA-256)' | tee "$(dirname -- "$apk")/signer.txt"
"$bt/aapt2" dump badging "$apk" > "$work/badging.txt"
grep -F "native-code: '$abi'" "$work/badging.txt"
if [[ $manifest == MobileManifest.xml ]]; then
  grep -F "launchable-activity: name='com.v2rust.client.phase3.MobileActivity'" "$work/badging.txt"
elif [[ $manifest == Phase4Manifest.xml ]]; then
  grep -F "launchable-activity: name='com.v2rust.client.ConnectedActivity'" "$work/badging.txt"
  grep -F "package: name='com.v2rust.client.phase4'" "$work/badging.txt"
elif [[ $manifest == ReleaseManifest.xml ]]; then
  grep -F "launchable-activity: name='com.v2rust.client.ConnectedActivity'" "$work/badging.txt"
  grep -F "package: name='com.v2rust.client' " "$work/badging.txt"
else
  grep -F "launchable-activity: name='android.app.NativeActivity'" "$work/badging.txt"
fi
sha256sum "$apk"
