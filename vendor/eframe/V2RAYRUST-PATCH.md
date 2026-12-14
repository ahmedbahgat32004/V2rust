# Why eframe is vendored here

One file is changed: `src/native/run.rs`, in `check_redraw_requests`. The change
is the `else` branch that sets `ControlFlow::Wait` when no future repaint time
remains, and it is the whole of `v2rayrust.patch` beside this file.

## What upstream does, and why it costs us a core

`check_redraw_requests` holds one repaint time per window. When a time comes due
it sets `ControlFlow::Poll`, asks the window for a redraw, and removes the time.
It sets `WaitUntil` again only if a *future* time is left in the map.

A window that has been hidden to the tray does not paint on that redraw. So the
frame that would have armed the next deadline never runs, nothing sets
`WaitUntil` again, and the event loop spins on wakeups until another thread asks
for a frame. On the user's machine, with the window in the tray, the log read:

    22 frames in 71.3 s (0.3/s), our frame 0.4 ms, cpu ui 70.44 s
    frames drawn: 22, requested: 22, delta: +0, window hidden

70 seconds of CPU for 71 seconds of wall clock, two thirds of it in the kernel:
a wakeup spin, not drawing.

## What the patch does

When the map is empty after dispatching, it waits. Nothing is due, so there is
nothing to spin for; the operating system hands the loop the next event - a tray
click, a second instance, a quit - and the app's own one-second tick asks for a
frame when the state machine needs one.

## Why not a newer eframe

`check_redraw_requests` is byte for byte identical in eframe 0.30.0, 0.31.1 and
0.32.0. An upgrade does not fix this and would cost an egui migration on top.

## Re-applying at the next egui upgrade

1. `cargo update -p eframe --precise <new version>` after removing the
   `[patch.crates-io]` entry from the workspace `Cargo.toml`.
2. Read the new `src/native/run.rs::check_redraw_requests`. If it now sets a
   control flow in every path, delete this vendor directory and the patch entry
   and say so in the release note. If it does not, copy the new crate source over
   `vendor/eframe`, re-apply the same `else` branch, and regenerate
   `v2rayrust.patch` with `diff -u`.
3. Build for Windows and run the app with the window in the tray for a minute:
   the frames line must say `window hidden` and the CPU must stay near zero.

## Licence

eframe is MIT OR Apache-2.0, the same as upstream. `Cargo.toml.orig` is the
manifest as published, kept so the diff against upstream stays readable.
