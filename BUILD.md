# Building V2RayRust

A Windows 11 x64 desktop client for v2ray-style servers (vmess, vless, trojan,
shadowsocks over tcp/ws/grpc/h2), written in Rust with egui.

This archive is the complete source of the client. It builds `V2RayRust.exe`.
The release zip additionally carries two third-party binaries the app runs but
does not contain: `sing-box.exe` (v1.14.9, see below and `NOTICE.txt`, which is
in the release zip) and `wintun.dll`. Put both next to the built exe. Neither is
in the source archive, because the source archive is the tree that built the exe
and nothing else.

## What you need

- Rust stable with the `x86_64-pc-windows-gnu` target (`rustup target add
  x86_64-pc-windows-gnu`).
- llvm-mingw, which supplies the linker and `windres`. The build script uses
  `x86_64-w64-mingw32-windres` to compile `app.rc`; the build stops with an
  error if it is missing.
- Building on Linux for Windows is what this tree is developed against. Building
  on Windows itself works the same way with a GNU toolchain on PATH.

## Build

    cargo build --release --features gui --target x86_64-pc-windows-gnu

The binary lands at `target/x86_64-pc-windows-gnu/release/V2RayRust.exe`.

Tests (host platform, no Windows needed):

    cargo test --release

## The gate

A claim of "all green" in this project means **three consecutive clean runs of
the same command**, and a report that says so in those words. One run that
happened to pass is not a gate: the library suite carried a test that failed
about one run in three for fifteen releases, and every "all green" in that
period rested on whichever run happened to be quoted.

```
cargo test --lib            # three times, three green
cargo test --test core_tests --test config_golden --test migration \
           --test transports --test crash_log --test split_rules \
           --test hosts --test release_doc
```

A test that receives a cross-thread message and then asserts on shared state
(a static, an atomic, a temp file) is racy by construction: the assertion can
run before the other thread has finished the work it is asserting about. Make
the assertion wait on that thread's own completion, or move it inside the
thread.

## Layout

    src/main.rs        the window, the pages, the state machine
    src/vpn.rs         the sing-box config for full-tunnel mode
    src/vpn.rs         also the proxy-mode config; there is no src/config.rs
    src/link.rs        vmess/vless/trojan/ss link parsing
    src/dns.rs         the DNS resolver choice and its sing-box entry
    src/store.rs       the state file in %APPDATA%
    src/core_proc.rs   starting, watching and stopping the cores
    src/netfix.rs      "Restore my network": what to undo when a run dies
    src/tray.rs        tray icon and menu
    src/theme.rs       the palettes and the widgets
    build.rs           embeds app.rc (manifest + icon) on Windows targets
    app.rc             the resource script: the manifest and res/icon.ico
    res/icon.ico       the app icon, 16/24/32/48/256
    assets/            embedded fonts, the icon set, the window icon bytes

## Notes

- `panic = "unwind"` and `strip = true` are deliberate: a panic is caught and
  written to a crash log instead of leaving a dead process, and the binary
  carries no symbol table.
- The app never writes a server, a uuid or a password into the source tree. User
  servers and settings live in the state file under `%APPDATA%\V2RayRust\`.
- `examples/gencfg.rs` prints the exact core configs the app writes, for any
  server link, which is the quickest way to compare behaviour with another
  client.

## The core in the release zip

`sing-box.exe` is the **upstream v1.14.9 Windows 64-bit release binary**,
unmodified, from the project's own release:

- release: https://github.com/SagerNet/sing-box/releases/tag/v1.14.9
- asset: `sing-box-1.14.9-windows-amd64.zip`, 33,253,213 bytes,
  sha256 `51fe912f6b357aca1863a747e9e521603c922fdc1557eecbef5f1271186c76f1`
  (the digest GitHub publishes for that asset)
- `sing-box.exe` inside it,
  sha256 `3b05bed4dcbfcaf2cea3de786486d8bcc0354582b104a31db67c3a7c27ff9b2c`

`go version -m sing-box.exe` on it reports
`mod github.com/sagernet/sing-box v1.14.9`, `vcs.revision 45705f2fd5aaece9b64ee55802b5ec04e658c6a0`,
`vcs.modified false`, and build tags that include the two this app needs:
`with_gvisor` (the tunnel stack switch) and `with_clash_api` (per-app traffic).

```
with_gvisor,with_quic,with_dhcp,with_wireguard,with_utls,with_acme,with_clash_api,
with_tailscale,with_ccm,with_ocm,with_cloudflared,with_naive_outbound,with_purego,
with_usbip,with_openvpn,with_openconnect,badlinkname,tfogo_checklinkname0
```

It was checked against the config this app generates - a TUN inbound with
`"stack": "gvisor"` and the `clash_api` section - with `sing-box check -c`, and
accepted it. The Windows and Linux assets of one release are built by the same
workflow with the same tags, so the Linux asset of v1.14.9 was the one run for
that check on a machine that can execute it; the tags above are read from the
Windows binary itself.

### Why an earlier package carried a local build

1.14 shipped a core built here, because the core it replaced had been built
without the clash API and refused the app's config outright. That build is
recorded for the record, not shipped any more:

- source: `github.com/sagernet/sing-box` v1.14.8
- command: `CGO_ENABLED=0 GOOS=windows GOARCH=amd64 go build -trimpath -tags with_gvisor,with_utls,with_clash_api ./cmd/sing-box`
- toolchain: Go 1.26.6
- result: sha256 `64ba85ad2df81e37ea97973cb6625f9758c5fb805c2bb3a32aff775d6cea8112`
- `go version -m` on it says `mod github.com/sagernet/sing-box (devel)` with no
  `vcs.*` lines, which is what a build from an untagged tree looks like; that is
  why its version reads `(devel)` and why its hash matches no release asset.

`-trimpath` was on for that build, but bit-for-bit reproducibility was never
tested and is not claimed: Go embeds module metadata and build paths that can
change with the toolchain patch level.

## A version number

A version number is spent only by a published asset. The release workflow
creates the tag itself, after the whole matrix is green, at the commit it
built, so a red run leaves no tag behind. Run `make release-dry` before asking
for one: it runs the gates a runner would run and says which ones it cannot.
