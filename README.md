# V2rust

This is the Phase 1 Android baseline for v2rust, not the Rust UI port. It uses the Android VPN service and sing-box libbox. The Windows client is separate and unchanged.

## Build and smoke test

In GitHub, open **Actions > Android APK and launch smoke test > Run workflow**. The workflow also runs on pushes of `v*` release tags. Ordinary branch pushes do not run it. It uses a standard Ubuntu runner and retains artifacts for seven days.

The job builds separate APKs from the same Android source:

| ABI | Evidence |
| --- | --- |
| `arm64-v8a` | Signature, DEX definitions and native ELF architecture are verified. This APK is not executed on the x86_64 emulator. |
| `x86_64` | The same packaging checks, then Android 14 emulator install, cold launch, JNI initialization, visible app content and a screenshot. The original process must still be in the foreground after 30 seconds. |

`x86_64-android-launch-evidence` contains the screenshot, the tested APK's hash and launch logs. The screenshot is taken after app-specific content is visible, not during the system splash screen. APK artifacts are uploaded only after the x86_64 smoke test passes. The test does not connect a VPN or prove ARM64 runtime behavior. CI APKs use a throwaway test key and are not release-signed or compatible with upgrades from prior signed builds.

The packaging check requires actual DEX class definitions for libbox and `go.Seq`, not just that the classes appear on the Java compiler's classpath. This guards against a previous launch crash caused by omitting the binding library from DEX.

## Local reproduction

Use Linux x86_64, JDK 17, Go 1.26.6, Python 3, Git, zip/unzip, and Android SDK platform 34, build-tools 34.0.0 and NDK 26.3.11579264. Set `ANDROID_HOME` to the SDK directory. No vault item or GitHub token is used by the workflow.

```sh
./ci/build-libbox.sh build/libbox-arm64.aar android/arm64
./build.sh build/libbox-arm64.aar arm64-v8a build/v2rust-arm64-v8a.apk
./ci/build-libbox.sh build/libbox-x86_64.aar android/amd64
./build.sh build/libbox-x86_64.aar x86_64 build/v2rust-x86_64.apk
# With a running Android 14 x86_64 emulator:
ANDROID_SERIAL=emulator-5554 ./ci/smoke.sh build/v2rust-x86_64.apk evidence
```

## Phase 2: Rust launch gate

`phase2/` packages a separate test-only NativeActivity (`com.v2rust.client.phase2`) without a Java activity, VPN service or core. Android calls `ANativeActivity_onCreate`, android-activity enters `android_main`, and winit/eframe renders with OpenGL ES. The test checks native startup logs, takes screenshots, and verifies that the same process is still in the foreground after 30 seconds. The frame counter in the screenshots is a rendering check, not part of the finished design.

The **Android Rust and OpenGL smoke test** workflow runs on `v*-phase2-ci*` tags; those tags do not trigger the Phase 1 build. It builds both ABI variants but only the x86_64 variant executes in CI. Screenshots and logs are in the `phase2-rust-gl-evidence` artifact. This does not test a VPN connection or the final mobile UI.

## Phase 3: mobile UI

The **Android mobile UI smoke test** workflow runs on `v*-phase3-ci*` tags. Its x86_64 emulator build seeds clearly marked sample servers with illustrative latency values. It captures the dark default and light option and verifies the same process remains in the foreground after 30 seconds. The ARM64 build has no sample fixtures and is checked for packaging only.

This phase covers the single-screen layout, theme switch and link entry. The app can store VLESS and VMess entries locally, but does not connect or measure latency in this preview.

## Core license

sing-box is GPL-3.0-or-later. Its upstream notice is in `SING-BOX-LICENSE` and the GPL text is in `COPYING`. The exact upstream source is pinned in `ci/build-libbox.sh`, which builds the core without local changes. The APK About section identifies the core. This project is not affiliated with the upstream project.
