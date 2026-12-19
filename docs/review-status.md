# The 1.162 review: every item, and where it stands

Written for release 1.191, on branch `windows-1.99`. The eleven items come from the 1.162 review
(C1 to C5, S1 to S6). Each row names the state, the commit that closed it, and the test that holds
it closed. "Closed" means the acceptance in the 1.163 brief is met and something in the tree fails
if it is undone.

A stale row is worse than an open one: if an item is not closed, this file says why and whether it
is waiting on the user.

## Open risk, Android: the signing key changed once

Half right, half stale. Android 0.1.0 was signed by a 90-day throwaway key, subject `CN=v2rust CI`,
self-signed, valid 2026-12-15 to 2027-03-15, certificate sha256 `f058edcf…`. Every release from
0.1.1 onward, including 0.1.2 and 0.1.3, is signed by the stored project key, subject
`CN=v2rust O=v2rust C=EG`, valid to 2054, certificate sha256 `81bba93a…`. So 0.1.1 and later update
in place and keep servers and settings; only a device still on 0.1.0 has to uninstall once, and the
servers go with it.

`ci/verify-apk.py` already fails a build signed by the throwaway key or by any certificate other
than `81bba93a…`, and the release workflow hard-fails when the keystore secrets are absent. This is
not fixed in a Windows cut and does not need to be: it needs its own Android release with the four
signing secrets, `REQUIRE_RELEASE_KEY=1`, and a `BUILD.txt` carrying the core version.

S3 and S6 are split into their parts below, so the table has more rows than the eleven items.

## The eleven items

| # | Item | State | Closed by | Held closed by |
|---|---|---|---|---|
| C1 | A quit during a connect leaves an elevated core behind, holding the fixed ports | **closed** | `1928461` | `tests/quit_path.rs::hard_quit_stops_the_bring_up_before_it_tears_anything_down`; the core is in a job object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so a crash, a Task Manager kill and the watchdog cannot orphan it either |
| C2 | A minimised window spins like a hidden one | **closed** | `1928461` | `vendor/eframe/src/native/run.rs:178` treats minimised as not shown; `tests/vendored_eframe_patch.rs:37` fails if the clause is dropped |
| C3 | Cancel, `Brought::Failed` and `Brought::Cancelled` still killed and waited for the child inside the frame | **closed** | `8556f77` | `tests/window_thread.rs::the_frame_that_reads_a_worker_does_not_wait_on_a_process`; the cost is printed as `{what} took {} ms off the window thread` (`session.rs:1177`) |
| C4 | `session_started.claim()` waited on a mutex the sweep can hold for about a second | **closed** | `8556f77` | the claim is taken by the worker as its first step (`session.rs:1383-1389`), and the same source guard covers `apply_brought` |
| C5 | No guard against the work drifting back into the frame | **closed** | `8556f77` | `tests/window_thread.rs` reads `apply_brought` and fails on `release_network`, `child.wait()` or `child.kill()`; `a_failure_releases_on_a_worker_and_the_window_only_says_so` is the behavioural half |
| S1 | The package stated three different things about its own core | **closed** | `b0149b2` (the pin check), `78475ed` (the package's files), and the notice rewrite | the 1.190 artifact was measured from the zip, not from the tree: `sing-box.exe` 58,306,560 B, sha256 `02426fb2…a6c1`, `NOTICE.txt` naming v1.14.9, commit 45705f2, the build command, that size and that digest; `tests/package_files.rs` compares every packaged file against its recorded size and digest, and `src/coresrc.rs:139` refuses a file that is one byte off |
| S2 | Nothing proved the exe in the zip came from the commit that built it | **closed** | `992ffe1`, `0a6388d` | the packaging job assembles the zip from the exe built in the same run plus the core it checked, prints the zip's sha256 into the run summary, and the tagged run attaches it; the digest was re-downloaded and recomputed for 1.187, 1.188, 1.190 and 1.191 |
| S3a | The log never said that connections opened before the switch was armed keep going | **closed** | `6d417a1`, sentence replaced in `f476716` | the sentence is written when the switch arms, and it is in the user's own 16 December log: "The switch filters new connections from here on: connections that were already open keep going until they close." That sentence was true while the filters were at one layer; from 1.210 the packet layer holds those connections back too, so the line now reads "The switch filters every packet from here on: a connection that was already open is held back too, unless it is one the switch permits." A log that says the opposite of what the filters do is the defect S3a was about. |
| S3b | The LAN permit was any port, any protocol on every private range | **closed** | `6d417a1` | the permit is now DHCP (67/68), DNS to the local resolver, link-local and multicast/mDNS only (`src/killswitch.rs` `filters_for`); `the_plan_permits_the_server_first_and_nothing_else_outside_the_tunnel` pins the set |
| S4 | The fail-closed promise did not match what the filters really are | **closed** | `c43352a` | the sentence on the page says a crash takes the block with it (`src/ui/settings.rs:1245`), and the long tip says why (`:1269`) |
| S5 | A build that cannot seal secrets wrote them base64 with no word said | **closed** | `b4d4cc9` | one log line the first time a secret is stored under `plain:v1:`, naming the file (`src/session.rs:835`) |
| S6a | Workflow actions were pinned by tag | **closed** | `18ce333` | every action in `.github/workflows/ci.yml` is pinned by a 40-character commit sha |
| S6b | `Fix-Network.bat` killed xray and sing-box by name, so another client on the machine died too | **closed** | `b4d4cc9` | the repair kills the core next to this app by process id, not by name (`src/netfix.rs`) |
| S6c | The service pipe is reachable before service mode exists | **superseded** | n/a | it is left as it is by the 1.163 brief's own decision; the comment at `src/svcserve.rs:55-63` says why, and the pipe is not reachable from the window |

## What is not closed, and why

Nothing on the list is open. Two items carry a limit worth writing down rather than a gap:

- **S3b** narrows what the switch permits, but the four filters the review counted for the tunnel's
  own permits are unchanged on purpose: narrowing those would break the tunnel it is protecting.
- **S2** proves the zip came from the run; it does not prove the exe behaves, which is what the
  self-test job and the Windows job are for.

## The first gate in this repo that proves a behaviour, not a compile

Every other gate here reads the tree: a source guard, a golden config, a count
that may not grow. They catch a change that was made, and they cannot catch a
change that compiles, passes its guards and still does the wrong thing on the
wire. The ALPN defect was exactly that: a ws outbound offered `["h2","http/1.1"]`,
the server picked h2, our ws transport then spoke an HTTP/1.1 upgrade over an h2
connection, and the server closed every one. Nothing in the tree was wrong. The
client was.

So the gate runs both sides. `ci/stability-alpn.py` is a loopback TLS endpoint
that offers h2 and http/1.1, exactly as that server did, and writes down which
one the client negotiated. A test in the binary builds the config the way the app
builds it - from a link that names `h2,http/1.1`, with a chrome fingerprint - runs
the real pinned core against that endpoint, and asserts the answer is http/1.1.

Two measurements on the same endpoint, before the gate was committed:

| client config | what the endpoint negotiated |
|---|---|
| `alpn: ["h2","http/1.1"]`, utls chrome - what 1.212 emitted | `h2` |
| `alpn: ["http/1.1"]` - the fix | `http/1.1` |

Opposite answers from the same test is what makes it a gate rather than a
decoration: it turns red for the defect and green for the fix. A first attempt
gated against a sing-box server that merely *offered* h2, and that server answers
a ws client on h2 with 200, so it would have passed either way - which is why the
endpoint records the negotiated protocol and closes, instead of serving.

The windows job runs it, and the publish job needs that job, so a regression here
cannot be tagged.

## Closed since the review

| Item | Closed by | Held closed by |
|---|---|---|
| Reviewer B (7): a connection opened before the switch was armed survived arming, because the filters were only at the authorisation layer | `f476716` (1.210) | every permit that names an address has a twin at `FWPM_LAYER_OUTBOUND_TRANSPORT_V4/V6`, with a block-everything filter per family at that layer. An app id has no equivalent there, so the core's permit by path cannot be repeated: the two addresses the core dials before the tunnel carries anything are permitted by address instead. Held by `every_address_permit_has_a_packet_twin`, `the_packet_layer_blocks_both_families_and_names_no_app` and `the_tunnels_own_lookups_are_named_by_address` in `src/killswitch.rs` |
| Reviewer B, the other direction: 1.210 armed the packet layer for a server the app could not pin, which dropped the core's own dial | `1.212` | the packet layer is not armed at all when the plan has no server address, because nothing at that layer knows the process and the block would take the core's dial with it; the authorisation layer still arms, since it permits the core by path, and the window says the session is covered by one layer only. Held by `a_server_that_could_not_be_pinned_arms_one_layer_only`. The alternative the reviewer offered, permitting the server by port and protocol there, is not taken: it is a wider hole than the one it closes |
| Reviewer B: a retry to a different server while fail-closed was holding kept the old server's filters | `1.212` | an arm whose plan differs from the armed one closes the dynamic session, which takes every filter with it, and arms the new plan; the same plan still returns the count it already has. Held by `a_second_session_on_another_server_replaces_the_filters`. The arm stays all-or-nothing: an invalid condition still fails the whole arm rather than leaving a partial set |
| The cost of arming the switch had never been measured, so a reorder of arm and spawn was held open on a number nobody had | `9f71ad2` (1.209), measured | 7 runs on a Windows runner, 20 filters each: 4, 4, 4, 4, 4, 4, 5 ms. Median 4 ms, spread 4 to 5 ms, and the guard asserted the count back to zero after every run. **The reorder is dropped on that number**: trading "filters on before the core dials" for about 4 ms is not a trade, and it is not to be rebuilt. The test is `killswitch::bench::the_arm_costs_what_it_costs`, `#[ignore]`d so no routine run pays for it |

## Items that are open in this release, but were not in the review

| Item | State | Why |
|---|---|---|
| Trojan connection failures, about 44% of new outbound connections | **open, measuring** | the app can now toggle mux per server, log which way it went, and count dials at the moment of a timeout. `docs/trojan-evidence` names the three runs that separate a per-source cap from queueing. Waiting on the user's runs. |
| Android 0.1.0 signing | **open, Android only** | see the top of this file. Not a Windows cut. |
| Service mode | **open, waiting on the user** | the design proposal carries seven decisions; no code until they are answered. |
| Frames drawn while the window is minimised | **cause found, fixed in 1.217** | his 1.216 bundle read 8411. The vendored patch was intact and its test passed: it stops the loop *polling* when nothing is scheduled, and we kept scheduling. `self.hidden` was set only by the close-to-tray path, so a minimised window ran the whole page body every frame and armed a repaint at the shortest cadence any site asked for. The rule is now one function, `frames::unseen(closed_to_tray, minimised)`, used by the early return, the shown flag and the scheduler. The counter stays, so the number to want is still 0 and it now reports only the frames between the window minimising and the next frame noticing. |
| The renderer: egui_kittest | **deferred, with the numbers** | egui_kittest is the official snapshot harness the 1.191 brief asked to try first, and it cannot be used on this tree today. The tree is on egui 0.29 (`Cargo.toml`), and egui_kittest publishes no 0.29 release at all: cargo refuses the requirement and offers 0.38.1, 0.38.0, 0.37.0 and later. The newest declares `rust-version = 1.95` and pulls egui 0.38 plus wgpu behind its `wgpu` feature. This tree's MSRV is 1.88, and eframe 0.29 carries a three-line vendored patch that would have to be re-applied at the new version. So adopting it means a nine-minor egui jump, an MSRV raise, and a re-applied patch, on the tree that is being tested for a tunnel defect. It stays deferred, not rejected. When it is done, the harness is testable on the Linux build box: lavapipe is installed (`lvp_icd.x86_64.json`), so an offscreen wgpu render needs no GPU. |
| A renderer that draws the window's own pages | **parked, by decision** | The rasterizer is proved, not assumed: `tests/renderer_offscreen.rs` draws a frame with the window's own egui 0.29, renders it offscreen through egui-wgpu on lavapipe, reads the texture back, and asserts that glyphs landed on it. What it cannot do is draw the window's pages. `eframe` is a Windows-only dependency, and the pages call six library modules that are Windows-only too (`admin`, `core_proc`, `folder_guard`, `net`, `netfix`, `sysproxy`), plus `eframe::glow` in the entry point, so the pages do not compile on the machine that makes the pictures. Two ways past that wall, both parked tonight by decision rather than delay: **(a)** a `render` feature with no-op stubs for those six modules, which puts modules that do nothing into the same library the shipped binary links, and no source guard can prove a cfg is never reached; **(b)** moving the window into the library behind the existing `gui` feature, which refactors every page on a tree that is being tested for a defect that makes the app unusable. Neither trade buys pictures that anything is waiting on yet: the only customer is a preview tab that sits behind the tunnel work. The three reference screens are his own screenshots in `/downloads`: the Colours window (`image-cfa7edc9.jpg`, `image-e722fcb8.jpg`), the server form (`image-acbdc955.jpg`, `image-27754e3d.jpg`), and the notice banner (`image-7a8b6b36.jpg`, "Disconnect first to switch servers." over the Home list). They are portrait crops at three different widths, so there is no single window size to match; each picture has to be rendered at the size its own screenshot shows, with the font and scale stated beside it. |
| No poll loop | **guarded, not zero** | sixteen sites ask egui for a repaint outside `wakes.rs`, each a drag, an animation, a tray event or a frame that has to draw before the next idle tick. `tests/split_rules.rs::the_sites_that_ask_for_a_repaint_are_the_listed_ones` pins the count, so a seventeenth fails the build. The brief asks for zero; this is the honest number and the guard that stops it growing. |

## What the instruments found, and the one line worth keeping

The 13.2 s frame body was a three second socket in a frame body: the dial-source
probe ran on the window thread inside `tick()`, and his 1.216 bundle shows it
taking 2783 ms with a 2967.2 ms body around it. A three-second socket in a frame
body is what "Not Responding" looks like from the inside.

Two more from the same bundle, both the same shape: the counters read a dial the
server answered in plain text as nothing at all, and they read a connection this
machine aborted as nothing at all, because both lines say "open connection to"
and only one of the three failures carries a phrase the counter knew. A counter
that knows one failure phrase reports the failures it can see, not the ones that
happened.
