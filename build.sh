#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")" && pwd)
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to the Android SDK}}
bt="$sdk/build-tools/34.0.0"
aj="$sdk/platforms/android-34/android.jar"
aar=$(realpath -- "${1:?Usage: build.sh LIBBOX_AAR ABI OUTPUT_APK}")
abi=${2:?Specify arm64-v8a or x86_64}
apk=$(realpath -m -- "${3:?Specify output APK}")
case "$abi" in arm64-v8a|x86_64) ;; *) exit 2 ;; esac
out=$(mktemp -d)
trap 'rm -rf -- "$out"' EXIT
mkdir -p "$out/"{dex,classes,gen} "$out/stage/lib/$abi" "$(dirname -- "$apk")"
unzip -q "$aar" -d "$out/aar"
cp "$out/aar/jni/$abi/libbox.so" "$out/stage/lib/$abi/"
"$bt/aapt2" compile --dir "$root/app/res" -o "$out/res.zip"
"$bt/aapt2" link -o "$out/base.apk" -I "$aj" --manifest "$root/app/AndroidManifest.xml" \
  "$out/res.zip" --java "$out/gen" --min-sdk-version 24 --target-sdk-version 33 \
  --version-code 1 --version-name 1.0
find "$root/app/src" "$out/gen" -name '*.java' -print0 | xargs -0 javac --release 8 -classpath "$aj:$out/aar/classes.jar" -d "$out/classes"
jar --create --file "$out/app.jar" -C "$out/classes" .
"$bt/d8" --min-api 24 --lib "$aj" --output "$out/dex" "$out/app.jar" "$out/aar/classes.jar"
cp "$out/base.apk" "$out/unsigned.apk"
(cd "$out/dex" && zip -q "$out/unsigned.apk" classes*.dex)
(cd "$out/stage" && zip -q -r "$out/unsigned.apk" lib)
"$bt/zipalign" -f 4 "$out/unsigned.apk" "$out/aligned.apk"
# Throwaway smoke-test key. No production or upgrade signing credentials belong in CI.
keytool -genkeypair -keystore "$out/ci.jks" -storepass android -keypass android \
  -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 90 -dname 'CN=v2rust CI'
"$bt/apksigner" sign --ks "$out/ci.jks" --ks-pass pass:android --key-pass pass:android \
  --v4-signing-enabled false --out "$apk" "$out/aligned.apk"
"$bt/apksigner" verify "$apk"
python3 "$root/ci/verify-apk.py" "$bt/dexdump" "$apk" "$abi"
sha256sum "$apk"
