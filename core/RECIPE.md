# The core, built from this file

The app ships a sing-box binary. Since 1.148 that binary is built from this
recipe in CI, not downloaded from the vendor's release, because the vendor
builds everything sing-box can do - 82,610,688 bytes of it - and this app can
reach a fraction of that.

Everything here is pinned. A build that is not reproducible makes the digest
check theatre: the app checks a sha256 before it installs a core, and that only
means something if the same recipe produces the same bytes.

## Pinned inputs

| what | value |
| --- | --- |
| sing-box | `v1.14.9` (module `github.com/sagernet/sing-box`) |
| Go | `go1.26.11`, the toolchain the vendor's own v1.14.9 binary was built with |
| target | `GOOS=windows GOARCH=amd64`, `CGO_ENABLED=0` |
| flags | `-trimpath -buildvcs=false -ldflags "-X github.com/sagernet/sing-box/constant.Version=1.14.9"` |

The Go version is part of the recipe, not an accident of what is installed:
a different Go changes the binary and therefore the digest.

The version string is part of it too. `constant.Version` is `unknown` in the
source and the vendor sets it at link time, so a build without the `-X` above
answers `sing-box version unknown` - which is a binary the app cannot ask the
version of, and the self-test's second step says so.

## Components

`-tags with_gvisor,with_utls,with_clash_api`, and nothing else.

- **with_gvisor** - the tun's userspace network stack. It is the only tunnel
  stack the app offers, so without it the app has no tunnel at all.
- **with_utls** - the config this app writes sets `tls.utls.fingerprint:
  chrome` on every server. Without the tag the core cannot start on that config.
- **with_clash_api** - the connection table the per-app page and the tunnel
  measurement are built on comes from that API. Without it there are no per-app
  numbers.

What is left out and why it cannot be reached: `with_quic` (hysteria2, tuic,
DoQ and QUIC transports - the link parser refuses hysteria and tuic by name and
this app speaks vless, vmess, trojan and ss), `with_wireguard`, `with_dhcp`,
`with_acme`, `with_naive_outbound`, `with_tailscale`, `with_tor`,
`with_v2ray_api`, and the low-memory and embedded variants.

That list is the honest limit of the claim: this is what the app can reach, not
everything sing-box ships.

## Building it

    core/build-core.sh            # writes dist/sing-box.exe

The script refuses to run if `go` is not the pinned version, so a build on a
machine with another toolchain fails loudly instead of quietly producing
different bytes.

## What the app checks

The digest the release records is the sha256 of the built binary. The installer
fetches that asset, checks the digest, then asks the core to accept the config
the app generates before it is allowed anywhere near the app's folder - a
release can be the right bytes and still be built without the components above.

Since 1.148 the address, the size, the digest and the version the installer
checks are pinned in `src/coresrc.rs`, and the asset comes from this repository's
own `core-v1.14.9` release rather than from the sing-box project. A release can
be rewritten by whoever can reach it; a constant in the source cannot be changed
without a commit that says so.

## GOMAXPROCS: measured, not adopted

Karing's notes cap `GOMAXPROCS` at 8. Measured on a Windows runner by
`.github/workflows/core-bench.yml`, the same binary twice - once unset, once at
8 - with startup to the first request through the tunnel, CPU time per second
with no traffic, and the median of three 8 MB transfers through a socks inbound:

| run | startup | idle CPU | throughput |
|---|---|---|---|
| unset | 262 ms | 0.00 ms/s | 64.12 MB/s |
| GOMAXPROCS=8 | 171 ms | 0.00 ms/s | 66.40 MB/s |

A second run of the same workflow put throughput the other way (-12.7%) with the
same zero idle CPU, so the throughput difference is noise between runs and not a
gain. Idle CPU is unmeasurable in a one-minute window either way, and startup
happens once per connection. Left out: the app does not set `GOMAXPROCS`, and
nothing was taken from Karing except the question.
