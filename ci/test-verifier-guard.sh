#!/usr/bin/env bash
# Proves the release verifier's signing guard actually fires.
#
# A guard that has never fired is a guess, and this one stands between a throwaway
# key and a release that nobody can install over: a build signed with the wrong
# certificate cannot update an installed app, so the person has to uninstall and loses
# their servers and settings. The test takes a real deliverable APK, re-signs a copy of
# it with a freshly minted throwaway key (CN=v2rust CI, the name the guard looks for),
# and asserts the verifier refuses it twice: once by the certificate it does not expect,
# and once by name when the throwaway certificate is passed as the expected one.
set -euo pipefail
apk=${1:?Pass the deliverable APK to re-sign}
bt=${2:-${ANDROID_HOME:-/home/sandbox/opt/android-sdk}/build-tools/34.0.0}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
[[ -f $apk ]] || { echo "no APK at $apk" >&2; exit 2; }
jdk_bin=$(dirname "$(command -v keytool 2>/dev/null || echo /home/sandbox/opt/jdk-17.0.21.1+2/bin/keytool)")

# A throwaway key with the name the guard refuses, valid for ninety days: the same shape
# as the key that signed 0.1.0.
"$jdk_bin/keytool" -genkeypair -keystore "$work/throwaway.p12" -storetype PKCS12 \
  -storepass throwaway -keypass throwaway -alias throwaway -keyalg RSA -keysize 2048 \
  -validity 90 -dname "CN=v2rust CI" > /dev/null 2>&1
cp "$apk" "$work/throwaway.apk"
"$bt/apksigner" sign --ks "$work/throwaway.p12" --ks-pass pass:throwaway \
  --key-pass pass:throwaway --ks-key-alias throwaway "$work/throwaway.apk" > /dev/null

throwaway_cert=$("$bt/apksigner" verify --print-certs "$work/throwaway.apk" \
  | sed -n 's/^Signer #1 certificate SHA-256 digest: //p')
[[ -n $throwaway_cert ]] || { echo 'the throwaway APK has no certificate' >&2; exit 1; }

# 1. The default run refuses it on the certificate it does not expect.
if out=$(python3 "$root/ci/verify-apk.py" --apk "$work/throwaway.apk" --build-tools "$bt" --abi arm64-v8a 2>&1); then
  echo "the verifier accepted a throwaway-signed APK: $out" >&2
  exit 1
fi
grep -Fq "signed by $throwaway_cert, expected" <<< "$out" \
  || { echo "the verifier refused for another reason: $out" >&2; exit 1; }
echo "PASS: the verifier refuses a throwaway signature on the certificate it does not expect"

# 2. Told to expect the throwaway certificate, it still refuses, by name.
if out=$(python3 "$root/ci/verify-apk.py" --apk "$work/throwaway.apk" --build-tools "$bt" \
    --abi arm64-v8a --expect-cert "$throwaway_cert" 2>&1); then
  echo "the verifier accepted a certificate named CN=v2rust CI: $out" >&2
  exit 1
fi
grep -Fq 'signed with the throwaway CI key' <<< "$out" \
  || { echo "the guard did not name the throwaway key: $out" >&2; exit 1; }
echo "PASS: the verifier refuses the throwaway key by name even when it is the expected certificate"

# 3. The deliverable itself still passes, so the guard did not simply break everything.
python3 "$root/ci/verify-apk.py" --apk "$apk" --build-tools "$bt" --abi arm64-v8a \
  | grep -F 'is the shipped app' > /dev/null
echo "PASS: the real deliverable still passes the same verifier"
