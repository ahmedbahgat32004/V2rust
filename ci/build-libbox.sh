#!/usr/bin/env bash
set -euo pipefail
output=$(realpath -m -- "${1:?Specify output AAR}")
target=${2:?Specify Gomobile target}
case "$target" in android/arm64|android/amd64) ;; *) exit 2 ;; esac
export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to the Android SDK}}
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/26.3.11579264"
export PATH="$(go env GOPATH)/bin:$PATH"
export GOTOOLCHAIN=local
commit=b5576563db0e9cd475f2140d40c269e99dab0085
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$(dirname -- "$output")"
if [[ -n ${LIBBOX_SOURCE_DIR:-} ]]; then
  cd -- "$LIBBOX_SOURCE_DIR"
else
  git init -q "$work/sing-box"
  git -C "$work/sing-box" fetch --depth 1 https://github.com/SagerNet/sing-box.git "$commit"
  git -C "$work/sing-box" checkout -q --detach FETCH_HEAD
  cd "$work/sing-box"
fi
[[ $(git rev-parse HEAD) == "$commit" && -z $(git status --porcelain) ]]
go install github.com/sagernet/gomobile/cmd/gomobile@v0.1.12 github.com/sagernet/gomobile/cmd/gobind@v0.1.12
gomobile bind -o "$output" -target "$target" -androidapi 24 \
  -javapkg=io.nekohasekai -libname=box -trimpath -buildvcs=false \
  -tags with_gvisor,with_utls,badlinkname,tfogo_checklinkname0 \
  -ldflags '-checklinkname=0 -X github.com/sagernet/sing-box/constant.Version=v1.14.8 -X runtime.godebugDefault=multipathtcp=0,tlssha1=1 -s -w -buildid=' \
  ./experimental/libbox
