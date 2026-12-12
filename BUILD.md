# Building V2RayRust

A Windows 11 x64 desktop client for v2ray-style servers (vmess, vless, trojan,
shadowsocks over tcp/ws/grpc/h2), written in Rust with egui.

This archive is the complete source of the client. It builds `V2RayRust.exe`.
The release zip additionally carries two third-party binaries the app runs but
does not contain: `sing-box.exe` (v1.14.8, see `NOTICE.txt`, which is in the
release zip) and `wintun.dll`. Put both next to the built exe. Neither is in the
source archive, because the source archive is the tree that built the exe and
nothing else.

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
