# The vendored eframe, and the one behaviour it changes

`vendor/eframe` is eframe **0.29.1** as published, plus one guarded branch in the
native event loop. Same version as the registry dependency it replaces, so nothing
in the crate moved except that branch. `v2rayrust.patch` in this folder is the whole
difference against the published crate: two files, one behaviour change and one
lint attribute.

`Cargo.toml` at the repo root points at it:

```toml
[patch.crates-io]
eframe = { path = "vendor/eframe" }
```

## What the branch does

`src/native/run.rs`, `check_redraw_requests`. Upstream asks every window whose
repaint time has come for a redraw, and on the way it sets the loop to
`ControlFlow::Poll`. If no future repaint time is left in the map afterwards, it
leaves the loop on `Poll` and returns. `Poll` means "wake immediately, forever".

That is right when the redraw is about to arrive. A **hidden** window never answers
it: the OS does not paint a window nobody can see, so the redraw never comes back as
a frame, the frame that would have armed the next deadline never runs, the map stays
empty, and the loop spins on wakeups until some other thread asks for a frame. The
app is sitting in the tray and the machine is busy.

The patch adds the missing case: when the repaint it just dispatched went to a window
that is not visible and nothing else is scheduled, set `ControlFlow::Wait`. Nothing
is due and nothing will be painted, so the loop sleeps until an event actually
arrives (the tick thread's request, a tray click, the window being shown, the core
dying).

**It is scoped to windows nobody can see, on purpose.** The branch is only reached
when the window that was just asked to redraw is not visible, or is minimized: a
minimized Windows window is still `WS_VISIBLE`, so visibility alone answers the wrong
question and the loop keeps polling at full rate for a frame that never comes. A
window whose visibility cannot be read counts as visible. While the window is shown the branch is
unreachable and the loop runs upstream's code unchanged: same `Poll` after a due
repaint, same `WaitUntil` for a future one, same frame pacing, same timers, same
animations.

## What it measured

His machine, Windows, from the app's own log line and the CPU line it prints
(`cpu ui`, which is this process's kernel plus user time):

| build | window | frames | wall | cpu |
|---|---|---|---|---|
| 1.150 | shown | 81 | 74.9 s | 0.36 s |
| 1.150 | hidden in the tray | 165 | 94.4 s | 87.97 s (57.19 s kernel + 30.98 s user, since the last line) |
| 1.151 (pacing fixed, no patch) | hidden | 22 | 71.3 s | 70.44 s |

1.151 already removed the two wake sources we own (the frame-armed second and the
tick thread) and the hidden cost barely moved: 22 frames in 71 s, still about 99% of
a core. That is what named the loop itself as the source, and it is the number this
patch is aimed at.

## What a build runner cannot prove

A GitHub `windows-latest` runner has no OpenGL 2.0 context, so `examples/hidden_bench`
prints `hidden bench: no window` there and exits 2 rather than inventing a number.
The before/after pair in `.github/workflows/hidden-bench.yml` is there for a machine
that can create a window; on the runner it only proves the example compiles. **The
device is the judge**: the two log lines above, taken again on the same machine, are
the measurement that counts.

## Re-applying at the next egui upgrade

The function is unchanged in eframe 0.30.0, 0.31.1 and 0.32.0 (all three crates were
downloaded and read; `check_redraw_requests` is the same shape in each), so the hunk
should still apply. To move to a newer eframe:

1. Replace `vendor/eframe` with the new crate's contents (keep this file and
   `v2rayrust.patch`).
2. Re-apply the two hunks from `v2rayrust.patch` by hand, adjusting context if the
   surrounding code moved. The `#[allow(dead_code)]` on `DummyStorage` in `src/epi.rs`
   may no longer be needed: a path dependency is compiled with our lints, and that
   attribute only keeps one warning out of the release gate's count.
3. Regenerate the patch against the pristine crate so the diff stays readable:
   `diff -u <crate>/src/native/run.rs vendor/eframe/src/native/run.rs` and the same
   for `src/epi.rs`, with the headers rewritten to `upstream/...` and
   `vendor/eframe/...`.
4. `cargo test --test vendored_eframe_patch` must pass: it fails if the branch, its
   visibility guard, the pinned version or the patch file go missing.
5. Then the usual gates, and one measurement on a real machine with the window in the
   tray.

## Licence

eframe is `MIT OR Apache-2.0` (its `Cargo.toml`, unchanged, `repository =
https://github.com/emilk/egui/tree/master/crates/eframe`). The published crate ships
no licence files, so the vendored copy has none either; the declaration above is the
same one cargo already records for the registry dependency. Vendoring a crate does
not change its licence or ours.
