#!/bin/sh
# Build the sing-box binary this app ships, from the recipe in RECIPE.md.
#
# Pinned on purpose: the same recipe has to produce the same bytes, or the
# digest the app checks before installing a core proves nothing.
set -eu

VERSION=v1.14.9
GO_VERSION=go1.26.11
TAGS=with_gvisor,with_utls,with_clash_api
OUT=${1:-dist/sing-box.exe}

have=$(go env GOVERSION 2>/dev/null || true)
if [ "$have" != "$GO_VERSION" ]; then
    echo "the recipe pins $GO_VERSION and this machine has ${have:-no go}; refusing to build different bytes" >&2
    exit 1
fi

mkdir -p "$(dirname "$OUT")"
GOOS=windows GOARCH=amd64 CGO_ENABLED=0 \
    go build -trimpath -buildvcs=false -tags "$TAGS" \
    -o "$OUT" "github.com/sagernet/sing-box/cmd/sing-box@$VERSION"

echo "built $OUT"
sha256sum "$OUT" 2>/dev/null || shasum -a 256 "$OUT"
wc -c < "$OUT"
