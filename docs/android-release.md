# Android releases

## Version numbers

`versionCode` is derived from the version, never typed:

```
versionCode = major*10000 + minor*100 + patch
versionName = the version itself
```

| version | versionCode |
|---|---|
| 0.1.0 | 1 |
| 0.1.1 | 101 |
| 1.0.0 | 10000 |

`ci/version.sh` is the only place that mapping exists. It takes a version or a tag
(`android-v0.1.1`, `v0.1.0-release-ci4`) and prints `versionCode versionName`;
`phase2/build.sh` calls it, and `ci/test-version.sh` checks the table above on every
run.

0.1.0 is the one exception: it was published before this scheme existed, as
`versionCode 1`, and the formula would give it 100. The script keeps 1 for it so the
published build maps to itself.

Android will not install a build whose `versionCode` is not higher than the installed
one, so a release tag must always move forward.

## Signing

The release build is signed with the app's own key. It lives in four repository
secrets:

| secret | contents |
|---|---|
| `V2RUST_KEYSTORE` | the keystore file, base64 encoded, one line |
| `V2RUST_KEYSTORE_PASSWORD` | the store password |
| `V2RUST_KEY_ALIAS` | `v2rust` |
| `V2RUST_KEY_PASSWORD` | the key password (the same value) |

The key is RSA 4096, PKCS#12, alias `v2rust`, valid 10000 days. Its certificate
SHA-256 is:

```
81:BB:A9:3A:41:49:01:63:54:09:AD:CF:50:B2:6D:D6:FB:E3:6C:EA:15:EC:92:CE:AE:01:49:5A:02:30:C9:58
```

`release.yml` unlocks the keystore into `$RUNNER_TEMP`, signs with it, deletes it at the
end of the job, and fails before building anything if the secrets are missing. A
release is never signed with a throwaway key.

`phase2/build.sh` still mints a throwaway key for emulator images, because those are
installed on a fresh device every run. It refuses to sign a build for an `android-*`
tag without the real key.

Keep an offline copy of the keystore and its password somewhere the owner controls, not
in this repository. If the key is lost, every future build needs a new signature and
every installed copy must be uninstalled before it can be replaced.

## Release notes must carry

- version and `versionCode`
- core version and Go version
- APK sha256
- certificate SHA-256
- the measured numbers from the diagnostics run

and, whenever the signing key changes, a plain warning that the old build must be
uninstalled first.
