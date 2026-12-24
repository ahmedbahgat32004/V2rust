# Screens, one file per screen that changed

The rule this folder exists for: a cut that changes what the window looks like
commits a picture of what it looks like, in the same commit as the change.

## Naming

    <version>-<screen>.png

`1.226-servers.png`, `1.226-home.png`, `1.226-settings-dns.png`. The version is the
one the cut carries, so the file sorts next to the release it belongs to and a
later cut that changes the same screen adds a file instead of overwriting one.

`<screen>` is the page or dialog the picture is of: `home`, `servers`, `traffic`,
`settings`, `settings-dns`, `log`, `preflight`, `colours`, or a dialog's own name.
Two pictures of the same screen in one cut get a suffix that says what differs:
`1.226-home-idle.png`, `1.226-home-connected.png`.

## What a picture has to show

- The whole window, not a crop, at 100% scale, with the Arabic UI if the change is
  in the Arabic UI and the English one if it is not.
- The state the change is about, not the state before it. A badge that appears after
  a check is photographed after the check.
- Nothing personal: a server address, a subscription URL or a key is either hidden
  by the app's own lock or covered before the file is committed. A screenshot is a
  file he sends on, and it carries what is on the screen.

## Checklist for the cut

1. Did the window change at all? If no, this folder gets nothing and the cut says so.
2. For each screen that changed: one PNG, named as above, committed with the change.
3. The release note names the screens that were photographed, so a reader knows the
   picture exists and which build it is.
4. If a picture cannot be taken - no Windows machine to run the window on - the cut
   says that in its notes in one line, rather than leaving the folder looking
   complete when it is not.

## Why not a harness yet

Capturing the window from CI means running it on a Windows runner with a desktop
session, which GitHub's Windows runners have only for the length of a step and not
reliably with a GPU. Scoped in the harness document beside this one: what it would take, how flaky it is
likely to be, and what it would not cover. Until then the process is this folder
plus the pictures he already sends, and the honest line in the notes when neither
happened.
