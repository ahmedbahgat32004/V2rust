# V2rust

v2rust for Android: the phone client for the same VPN servers as the Windows app. The interface is
Rust (egui) over a small Java/C platform layer that owns Android's VPN service and the sing-box
libbox core. The Windows client is separate and unchanged.

Download the APK from the [android-v0.1.0 release](https://github.com/ahmedbahgat32004/V2rust/releases/tag/android-v0.1.0).
arm64 phones only, Android 7.0 or later.

## What it does

- Imports a VLESS or VMess share link (WebSocket, TLS, path, host, SNI, fingerprint, ALPN), or takes
  a server typed in by hand, and keeps the list on the device.
- Connects through Android's own VPN service. The tunnel runs in a foreground service, and its
  ongoing notification carries the session totals.
- One screen: the connect circle with the state word and latency, download and upload now plus the
  session totals, and the server row that opens the server list.
- Arabic throughout, right to left, shaped by the app itself; dark by default, light optional.
- Settings for theme, UI scale, IPv6 (off by default) and colours: twenty palette keys in four
  groups, a live preview, and a reset. A picked colour is saved and comes back after a restart.

Limits: arm64 only. The colour picker popup is a stock widget and reads in English; everything
around it is Arabic.

## What CI proves

The **Release APK build and launch smoke test** workflow runs on `v*-release-ci*` tags and by hand.
Before anything is built it checks the generated core config against the share-link cases, the
Arabic shaper, the palette keys and saved overrides, and that no source file writes a colour of its
own. It then builds both APKs and checks the deliverable's packaging: package name, launchable
activity, `classes.dex`, both native libraries, arm64 only, no x86_64 slice.

The x86_64 build then runs on an Android 14 emulator: install, cold launch, the home screen,
Settings, the colour editor, the server list, and back from each; a colour changed through the
picker; then the app restarted to show the saved colour. Every tap has to produce a marker the
screen itself writes, so a tap that lands nowhere fails the run. Screenshots, markers and logs are in
the `v2rust-arm64-release` artifact.

The emulator run does not prove a connection to a real server, and it cannot exercise arm64 at
runtime: the arm64 APK is verified for packaging only.

## Build locally

Linux x86_64, JDK 17, Go 1.26.6, Rust 1.100.1 with the `aarch64-linux-android` and
`x86_64-linux-android` targets, Python 3, zip/unzip, and Android SDK platform 34, build-tools 34.0.0
and NDK 26.3.11579264. Set `ANDROID_HOME` to the SDK directory.

```sh
./ci/build-libbox.sh build/libbox-arm64.aar android/arm64
LIBBOX_AAR=build/libbox-arm64.aar bash phase2/build.sh arm64-v8a build/v2rust-arm64.apk release
./ci/build-libbox.sh build/libbox-x86_64.aar android/amd64
LIBBOX_AAR=build/libbox-x86_64.aar bash phase2/build.sh x86_64 build/v2rust-x86_64.apk release
# With a running Android 14 x86_64 emulator:
bash phase2/smoke-tabs.sh build/v2rust-x86_64.apk evidence-release
```

CI APKs are built with a throwaway key, so they are not upgrade-compatible with a build signed by a
different key.

## Licence

sing-box is GPL-3.0-or-later. Its upstream notice is in `SING-BOX-LICENSE`, the GPL text is in
`COPYING`, and the exact upstream source is pinned in `ci/build-libbox.sh`, which builds the core
without local changes. The APK's About block names the core. This project is not affiliated with the
upstream project.
