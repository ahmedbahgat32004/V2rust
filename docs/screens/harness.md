# A screenshot harness: what it would take, and what it would not buy

Not built. This is the scope, so the decision is a decision and not a default.

## What it would take

1. A Windows runner with an interactive desktop session. GitHub's `windows-latest`
   runner does have a desktop, and a step can start a GUI process on it - the
   session exists while the job runs. What it does not have is a GPU: the window
   would draw through the software rasteriser, so every pixel-per-second number and
   every animation timing measured there is meaningless. Only the still picture is
   trustworthy.
2. A way to drive the window to the state to photograph. The app has no scripting
   surface. Either the harness adds one behind a feature flag - open this page, set
   this state, wait for this label - which is a product surface that has to be
   maintained and could leak into a release build if the flag is ever wrong, or the
   harness clicks coordinates, which breaks the first time a row moves.
3. A capture call: `PrintWindow` through the window's own handle, or egui's own
   framebuffer if the renderer can hand it over. The first is a Windows API call in
   test-only code; the second needs the renderer to expose a read-back path that
   does not exist today.
4. A comparison step, if the point is regression rather than evidence: a pixel diff
   against the previous cut's picture, with a tolerance, and a story for why a font
   hinting change is not a failure.

## How flaky it would be

The still picture itself is the stable part: the same build, the same state, the
same font, the same DPI gives the same bytes, and the app already snaps its layout
to whole pixels for exactly this kind of reason. What is flaky is everything before
it: the window's first frame arrives when the compositor is ready, which on a
loaded runner is not a fixed time, and a capture taken one frame early is a picture
of a half-drawn window. That is a retry loop with a timeout, and a timeout in CI is
how a red build stops meaning "the app is broken".

## What it would not cover

- Anything that moves. Animation, scroll physics, the traffic band's motion, the
  frame budget. A picture is one frame and the complaints are about sequences.
- Whether it looks right. A pixel diff proves the picture changed, not that the
  change is good; every picture still needs a person to look at it once.
- His machine: his DPI, his fonts, his GPU driver. The picture would be of a runner.

## The honest summary

It is a day or two of work, it buys a picture that nobody has asked for and that
still needs a person to look at it, and it cannot answer the questions he actually
asks - which are about smoothness, not about stills. The cheaper process is the one
in the convention beside this file: a picture per changed screen committed with the cut, taken where the
window runs, plus one line in the notes when that did not happen.
