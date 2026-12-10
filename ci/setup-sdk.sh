#!/usr/bin/env bash
set -euo pipefail
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${RUNNER_TEMP:?Set ANDROID_HOME}/v2rust-android-sdk}}
if [[ -n ${GITHUB_ENV:-} ]]; then
  # Do not assume the hosted image exposes an SDK or that its shared SDK is writable.
  sdk="${RUNNER_TEMP:?}/v2rust-android-sdk"
  printf 'ANDROID_HOME=%s\nANDROID_SDK_ROOT=%s\n' "$sdk" "$sdk" >> "$GITHUB_ENV"
fi
export ANDROID_HOME="$sdk" ANDROID_SDK_ROOT="$sdk"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
bin="$sdk/cmdline-tools/latest/bin"
if [[ ! -x $bin/sdkmanager ]]; then
  curl -fsSL --retry 3 https://dl.google.com/android/repository/commandlinetools-linux-13114758_latest.zip -o "$work/tools.zip"
  printf '%s  %s\n' 7ec965280a073311c339e571cd5de778b9975026cfcbe79f2b1cdcb1e15317ee "$work/tools.zip" | sha256sum --check --strict
  unzip -q "$work/tools.zip" -d "$work"
  mkdir -p "$sdk/cmdline-tools"
  mv "$work/cmdline-tools" "$sdk/cmdline-tools/latest"
fi
export PATH="$bin:$sdk/platform-tools:$PATH"
"$bin/sdkmanager" --sdk_root="$sdk" --version
# sdkmanager exits after consuming the required answers; ignore only yes's SIGPIPE.
( set +o pipefail; yes | "$bin/sdkmanager" --sdk_root="$sdk" --licenses )
"$bin/sdkmanager" --sdk_root="$sdk" --install 'platform-tools' 'platforms;android-34' 'build-tools;34.0.0' 'ndk;26.3.11579264'
if [[ -n ${GITHUB_PATH:-} ]]; then
  printf '%s\n' "$sdk/platform-tools" "$bin" >> "$GITHUB_PATH"
fi
