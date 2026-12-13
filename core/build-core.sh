#!/bin/sh
# Build the sing-box binary this app ships, from the recipe in RECIPE.md.
#
# Pinned on purpose: the same recipe has to produce the same bytes, or the
# digest the app checks before installing a core proves nothing.
set -eu

VERSION=v1.14.9
GO_VERSION=go1.26.11
TAGS=with_gvisor,with_utls,with_clash_api
OUT=${1:-$PWD/dist/sing-box.exe}

have=$(go env GOVERSION 2>/dev/null || true)
if [ "$have" != "$GO_VERSION" ]; then
    echo "the recipe pins $GO_VERSION and this machine has ${have:-no go}; refusing to build different bytes" >&2
    exit 1
fi

# an absolute output path: the build happens in a throwaway directory, and a
# relative path would put the binary there and take it with the directory
case "$OUT" in
    /*) ;;
    *) OUT="$PWD/$OUT" ;;
esac
mkdir -p "$(dirname "$OUT")"
# `go build pkg@version` is not allowed outside a module, so the build happens in
# a throwaway module that requires exactly this version: the version is resolved
# once, in the go.mod, and the build reads it from there.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
go mod init corebuild >/dev/null 2>&1
# -mod=mod on both, so the module graph and the checksums it needs are written
# while the build resolves them; without it the build refuses for a go.sum entry
# it was never allowed to add
GOFLAGS=-mod=mod go get "github.com/sagernet/sing-box/cmd/sing-box@$VERSION" >/dev/null
# constant.Version is "unknown" in the source and the vendor sets it at link
# time; a core that answers "sing-box version unknown" is a core the app cannot
# tell the version of, which is what the self-test's second step checks.
GOFLAGS=-mod=mod GOOS=windows GOARCH=amd64 CGO_ENABLED=0 \
    go build -trimpath -buildvcs=false -tags "$TAGS" \
    -ldflags "-X github.com/sagernet/sing-box/constant.Version=${VERSION#v}" \
    -o "$OUT" github.com/sagernet/sing-box/cmd/sing-box

echo "built $OUT"
sha256sum "$OUT" 2>/dev/null || shasum -a 256 "$OUT"
wc -c < "$OUT"
