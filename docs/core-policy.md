# One core, one version, one place

Both platforms ship the same sing-box. Windows ships it as `sing-box.exe`; Android
ships it as `libbox.so` inside the APK. The version lives in `core/VERSION` and nowhere
else - `ci/build-libbox.sh` reads it instead of carrying a second copy, which is how the
APK came to ship 1.14.8 while Windows shipped 1.14.9.

## A core bump is an APK release

`libbox.so` cannot be swapped at runtime: it is linked into the APK's dex through
gomobile and loaded by the VPN service. So on Android a core bump is a whole APK
release, version code included, not a file the app downloads. On Windows the app
installs a core file and checks its sha256 first; that option does not exist on
Android, and pretending it does is how the two platforms drifted apart.

What a core bump therefore requires, in this order:

1. `core/VERSION` gets the new version and the upstream commit.
2. `ci/check-core-parity.sh` passes: the Windows branch's `core/build-core.sh` and the
   Android branch's `core/VERSION` name the same version.
3. `ci/build-libbox.sh` builds the AAR from that commit, and the APK is built from it.
4. `assets/BUILD.txt` in the APK carries `core.version`, `core.commit` and `core.digest`
   - the digest of the `libbox.so` actually inside the APK.
5. `ci/verify-apk.py --expect-core <core/VERSION>` passes: the APK says the version it
   was built against, and the licences of the binary it redistributes are inside it.

## The licences travel with the binary

`libbox.so` is GPL-3. A build whose `assets/` is missing `NOTICE.txt`,
`LICENSE-singbox.txt`, `LICENSE-GPL-3.0.txt` or `SOURCE-OFFER.txt` fails in
`ci/verify-apk.py`, by name. The 0.1.6 APK had 22 entries and no licence in it at all;
the gate exists so that cannot be true again.
