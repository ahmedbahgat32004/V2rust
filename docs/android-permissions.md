# Android permissions, and why each one is declared

The manifest is small on purpose. Every entry below is a decision, and
`ci/verify-apk.py` fails the build when the APK declares a permission that is not on
its allowlist, so a new one cannot slip in without this file changing with it.

## `INTERNET`

A VPN needs it to reach the outbound. Nothing else uses the network.

## `ACCESS_NETWORK_STATE`

The core is told which network to leave by, and the app shows whether a tunnel is
carried over Wi-Fi or mobile. Without it the core is never given a default interface
and nothing it sends can leave.

## `FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_SPECIAL_USE`

`MobileVpn` is a foreground service: a tunnel that the system may kill while the screen
is off is not a tunnel. The type is `specialUse` with the subtype property `vpn`, which
is what a normal app may declare; `systemExempted` is `signature|privileged` and would
fail with a `SecurityException`. From `targetSdk` 34 a foreground start that names no
type throws, so the type is both in the manifest and in the `startForeground()` call,
and a refusal becomes a failed state the screen shows rather than a service that is
quietly not there.

## `POST_NOTIFICATIONS`

The foreground notification is how the user sees and stops a running tunnel from
outside the app. On Android 13 and up it is a runtime permission.

- It is requested once, before the first `startForegroundService()`.
- A denial does not block connecting. The tunnel runs, the notification is invisible,
  and Home carries a line that says so (`الـVPN شغال من غير إشعار`) which the user can
  hide. The app does not ask again: it remembers that it asked, so a refusal is a
  decision rather than a prompt on every connect.
- The notification itself carries the stop action, so granting the permission gives
  the user a way to stop the tunnel from outside the app.

## `QUERY_ALL_PACKAGES` — kept

`AppUsage` snapshots every installed app's traffic counters when the tunnel comes up and
diffs them while it runs, which is what the per-app numbers on Home are. From API 30,
`PackageManager.getInstalledApplications()` returns only packages the caller can
already see, so without this permission those numbers would silently cover a handful of
apps and label the rest as one anonymous lump — the worst kind of wrong, because it
looks complete.

It stays for that reason. If per-app usage is ever dropped, this permission goes in the
same commit. Block C's per-app proxy needs the same visibility, either through this
permission or through the narrower query APIs, and that choice is recorded when C2 is
built.
