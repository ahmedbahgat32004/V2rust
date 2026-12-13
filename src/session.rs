//! The connection: bring it up, take it down, and the rollback that has to happen on every failure path.

use crate::ui::{clock, style, unix_now};
use crate::*;

use eframe::egui;
use egui::FontFamily;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use v2rayrust::admin;
use v2rayrust::diag;
use v2rayrust::core_proc::{self};
use v2rayrust::folder_guard;
use v2rayrust::lockdir;
use v2rayrust::crash;
use v2rayrust::instance;
use v2rayrust::link::Server;
use v2rayrust::net;
use v2rayrust::netfix;
use v2rayrust::store::{self};
use v2rayrust::sysproxy::{self};
use v2rayrust::theme::Pal;
use v2rayrust::vpn::{self, Mode};

/// What the core update's worker sends back: how much has arrived, then the
/// answer. A download with no number in it is a button that looks dead for a
/// minute on a slow line.
pub(crate) enum CoreUpdate {
    Bytes(u64, u64),
    Done(Result<(PathBuf, String), String>),
}

impl App {

    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        listener: Option<std::net::TcpListener>,
        instance_key: Option<String>,
        restore_max: bool,
        dpi_awareness: String,
    ) -> Self {
        style(&cc.egui_ctx, &Pal::dark());
        // What is actually drawing the window. A frame that costs tens of
        // milliseconds on a window with eight cards on it is either our drawing
        // or a renderer that is not the GPU, and this is the line that tells the
        // two apart without a profiler on his machine.
        let renderer_line = cc.gl.as_ref().map(|gl| {
            use eframe::glow::HasContext as _;
            let s = |name: u32| unsafe { gl.get_parameter_string(name) };
            (
                s(eframe::glow::VENDOR),
                s(eframe::glow::RENDERER),
                s(eframe::glow::VERSION),
            )
        });
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "icons".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/icons.ttf")),
        );
        fonts.font_data.insert(
            "nf".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/nf.ttf")),
        );
        fonts.font_data.insert(
            "mono".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/mono.ttf")),
        );
        // Arabic, and only Arabic: the last font in the chain, so a Latin
        // string keeps the font it always had and only a glyph the others do
        // not have falls through to this one. Subset to the Arabic blocks, the
        // presentation forms the shaper emits, and ASCII.
        fonts.font_data.insert(
            "arabic".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/arabic.ttf")),
        );
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(fam)
                .or_default()
                .push("arabic".to_owned());
        }
        fonts.families.insert(
            FontFamily::Name("icons".into()),
            vec!["icons".to_owned()],
        );
        fonts.families.insert(
            FontFamily::Name("nf".into()),
            vec!["nf".to_owned(), "icons".to_owned()],
        );
        // every monospace number and address in the app is JetBrains Mono
        // The Arabic font is in the monospace chain too, because a monospace
        // box can hold a sentence: the rule-set address field's hint is Arabic,
        // and a family without an Arabic font draws it as a row of empty boxes.
        // Latin still comes from JetBrains Mono, so nothing about a path, a host
        // or a number changes.
        fonts.families.insert(
            FontFamily::Monospace,
            vec!["mono".to_owned(), "Hack".to_owned(), "arabic".to_owned()],
        );
        cc.egui_ctx.set_fonts(fonts);
        // Keep ticking with the window hidden, so the tray stays responsive and
        // the counters keep counting while there is nothing on screen. The
        // period is the app's to set: a quarter of a second while a connection
        // is up or a dialog is open, a full second when the app is idle and
        // there is nothing to redraw. Every tick is a whole frame, so the idle
        // rate is the difference between a quiet process and a busy one.
        let tick_ms = Arc::new(std::sync::atomic::AtomicU64::new(1000));
        let ctx_tick = cc.egui_ctx.clone();
        let tick_read = tick_ms.clone();
        v2rayrust::cpuprof::spawn_named("tick", move || loop {
            let ms = tick_read.load(Ordering::Relaxed).max(100);
            std::thread::sleep(Duration::from_millis(ms));
            ctx_tick.request_repaint();
        });
        let (st, load_warning) = store::load_checked(&store::state_path());
        // before the first frame: the window's language comes from the file
        v2rayrust::lang::set(st.lang);
        let logs = core_proc::new_logs();
        // a stored stack that no longer exists: said once, and saved here so the
        // file stops holding a value the window cannot show - the same shape as
        // the rules upgrade and the credential scrub below
        let tun_stack_removed = st.tun_stack_removed;
        crash::attach_logs(logs.clone());
        // the renderer, said once per run: a window that costs tens of
        // milliseconds a frame with eight cards on it is either our drawing or a
        // renderer that is not the graphics card, and this line is the one that
        // tells the two apart
        match &renderer_line {
            Some((vendor, renderer, version)) => {
                core_proc::push(
                    &logs,
                    format!("Render: {vendor} | {renderer} | {version}"),
                );
                if v2rayrust::render::is_software(renderer) {
                    core_proc::push(
                        &logs,
                        "warning: this window is being drawn on the processor, not the graphics card. Every frame is painted in software, which is what makes a repaint cost what it does here.",
                    );
                }
            }
            None => core_proc::push(&logs, "Render: no OpenGL context was reported."),
        }
        // read once: the sweep decision below and the line about how the last
        // run ended both come from it
        let last_run_clean = crash::previous_run_was_clean();
        if !last_run_clean {
            core_proc::push(
                &logs,
                "The last run ended without closing itself. The details are in crash.log in this folder.",
            );
        }
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        // one core for both modes, so the mode can never pick the wrong engine
        let core_path = core_proc::find_vpn_core(&exe_dir);
        // The version is a whole core process, and nothing on the first screen
        // needs it: it is read on a thread while the window comes up, and the
        // line and the antivirus warning land when the answer does.
        let (tx_cv, rx_cv) = channel();
        if let Some(p) = core_path.clone() {
            std::thread::spawn(move || {
                let _ = tx_cv.send(core_proc::core_version(&p));
            });
        }
        let core_version: Option<String> = None;
        let elevated = admin::is_elevated();
        let mode = if st.mode == "proxy" { Mode::Proxy } else { Mode::Vpn };

        // Only when this launch is the one instance: if another copy is
        // running, its core is not stale and must not be touched. And only when
        // the last run left something behind: a run that closed itself killed
        // its core and removed the tunnel marker before it wrote the clean-exit
        // line, so a launch after one has nothing to look for - and sweeping
        // anyway made a connection started in that first second wait on the
        // gate while PowerShell looked.
        let session_started = v2rayrust::startup::Gate::new();
        let tun_marker = store::data_dir().join("tunnel-active");
        let leftovers = v2rayrust::startup::Leftovers::of(last_run_clean, tun_marker.exists());
        let rx_cleanup = if listener.is_some() && leftovers.sweep_needed() {
            Some(v2rayrust::startup::begin(
                &exe_dir,
                vpn::TUN_NAME,
                session_started.clone(),
            ))
        } else {
            None
        };
        if sysproxy::repair_leftover() {
            core_proc::push(&logs, "Restored your Windows proxy settings from the last run.");
        }
        if tun_marker.exists() {
            let _ = netfix::cleanup_tunnel(vpn::TUN_NAME);
            let _ = std::fs::remove_file(&tun_marker);
            core_proc::push(&logs, "Cleaned up the VPN routes left by the last run.");
        }
        // The kill switch's filters belong to the process that made them, so a
        // run that was killed cannot leave any behind: nothing on this machine
        // is still blocked. This sweep is for the one case that cannot happen
        // yet but might one day (a filter added persistently), and the marker
        // is what tells the user the switch was on when the app went away.
        let ks_swept = v2rayrust::killswitch::sweep();
        let ks_marker = store::data_dir().join("killswitch-active");
        if ks_marker.exists() {
            let _ = std::fs::remove_file(&ks_marker);
            core_proc::push(
                &logs,
                "The kill switch was on when the last run ended. Its filters went away with that process, so nothing is blocked now.",
            );
        }
        if ks_swept > 0 {
            core_proc::push(
                &logs,
                "Removed kill-switch filters an earlier run had left in the firewall.",
            );
        }
        let wintun = core_proc::find_wintun(&exe_dir);
        // anything that would stop the app from working says so at the top of
        // the window, in a sentence, not only in the log
        let notice = if let Some(w) = &load_warning {
            Some(w.clone())
        } else if core_path.is_none() {
            Some(
                "sing-box.exe is not in this folder, so the app cannot connect. Unzip the whole \
                 package again and run V2RayRust.exe from inside it."
                    .to_string(),
            )
        } else if wintun.is_none() {
            Some(
                "wintun.dll is missing, so VPN mode cannot create the tunnel adapter. Put \
                 wintun.dll back next to V2RayRust.exe, or switch to Proxy mode."
                    .to_string(),
            )
        } else {
            None
        };
        match &core_path {
            Some(_) => {}
            None => core_proc::push(&logs, "sing-box.exe was not found next to the app."),
        }
        if let Some(n) = &notice {
            core_proc::push(&logs, format!("warning: {n}"));
        }
        if !elevated {
            core_proc::push(&logs, "Not running as administrator: VPN mode is unavailable until you restart elevated.");
        }
        // A file that gave back less than it holds is the one thing that must
        // stop the app from writing: the missing records would be gone for good
        // on the next save. It is said in the window and in the log, and the
        // copy taken before this build is named so he knows what to send.
        if let Some(w) = &load_warning {
            core_proc::push(&logs, w);
        }

        // Start with Windows: when the switch is on, make sure the entry it
        // needs is still there. On its own thread, because asking about a
        // scheduled task costs a few hundred milliseconds and the window must
        // not wait for it.
        if st.start_with_windows {
            let plan = v2rayrust::autostart::plan(mode == Mode::Vpn, elevated, &v2rayrust::autostart::this_exe());
            v2rayrust::autostart::ensure_in_background(plan, logs.clone());
        }
        // read before the state moves into the app
        let autoconnect = st.connect_on_launch;
        let sort_by = v2rayrust::design::servers::sort_from(&st.list_sort);
        let win_last = window_from_state(&st.window);
        let mut app = Self {
            st,
            mode,
            elevated,
            core_path,
            core_version,
            phase: Phase::Idle,
            child: None,
            logs,
            deadline: None,
            proxy_backup: None,
            auto_reconnect: true,
            reconnect_at: None,
            attempts: 0,
            ks_filters: 0,
            last_error: None,
            config_error: false,
            tun_stuck: false,
            attempt_from: 0,
            dialog: Dialog::None,
            add_text: String::new(),
            sub_url: String::new(),
            sub_pending: None,
            next_sub_check: Some(Instant::now() + Duration::from_secs(20)),
            icons: Default::default(),
            name_paths: Default::default(),
            qr_open: false,
            qr_tex: None,
            dialog_error: None,
            busy: None,
            rx_sub: None,
            rx_lat: None,
            latency: None,
            edit_idx: 0,
            edit_name: String::new(),
            edit_addr: String::new(),
            edit_port: String::new(),
            edit_uuid: String::new(),
            edit_path: String::new(),
            edit_host: String::new(),
            edit_network: String::new(),
            edit_service: String::new(),
            edit_security: String::new(),
            edit_sni: String::new(),
            edit_fp: String::new(),
            edit_alpn: String::new(),
            edit_mux: false,
            edit_fragment: false,
            pal: Pal::dark(),
            page: Page::Home,
            to_copy: None,
            dns_custom: String::new(),
            dns_error: None,
            rx_probe: None,
            probed: false,
            lat: std::collections::HashMap::new(),
            ping_keys: Vec::new(),
            rx_cleanup,
            rx_ping: None,
            ping_left: 0,
            ping_since: None,
            ping_cap: None,
            ping_disc: false,
            frames_drawn: 0,
            cpu_prev: Vec::new(),
            proc_prev: None,
            frames_since: Instant::now(),
            session_start: None,
            connect_started: None,
                        search: String::new(),
            drag_srv: None,
            drag_target: None,
            row_rects: Vec::new(),
                        sort_by,
                        logo: None,
                        apps_rules_only: false,
            usage_in: 0,
            usage_out: 0,
            last_counters: None,
            last_poll: Instant::now(),
            tray: None,
            traffic: Arc::new(Mutex::new(apps::Snapshot::default())),
            traffic_stop: None,
            stats_pending: None,
            traffic_visible: Arc::new(AtomicBool::new(false)),
            ctx: None,
            period: Period::Week,
            rollup: None,
            day_cache: apps::DayCache::new(),
            picked_day: None,
            picked_rows: Vec::new(),
            sel: v2rayrust::select::Selection::new(),
            dpi_awareness,
            dpi_logged: false,
            stat_port: 0,
            stat_secret: String::new(),
            check_rx: None,
            stack_rx: None,
            stack_busy: None,
            save_due: None,
            ping_offer: false,
            running_stack: None,
            core_update_rx: None,
            core_update: None,
            core_dl: None,
            share_copied: None,
            accounting: None,
            row_hit: false,
            quitting: false,
            torn_down: false,
            hidden: false,
            page_anim: None,
            shown_in: 0.0,
            shown_out: 0.0,
            pub_ip: None,
            real_ip: None,
            rx_real: None,
            real_next: None,
            ip_due: None,
            ip_tries: 0,
            ping_at: None,
            handshake_probe_at: None,
            handshake_probe_len: 0,
            route_warned: false,
            resolver_input: String::new(),
            resolver_rx: None,
            resolver_answers: None,
            session_logged: false,
            rx_core_version: Some(rx_cv),
            rx_update: None,
            rx_ruleset: None,
            ruleset_msg: None,
            holding: false,
            checked_cfg: None,
            check_ok_key: None,
            order_cache: std::cell::RefCell::new(None),
            row_h: std::cell::RefCell::new(Vec::new()),
            frame_build_ms: 0.0,
            frame_after_ms: 0.0,
            frame_after_n: 0,
            last_frame_end: None,
            last_frame_start: None,
            log_rows: v2rayrust::refcache::RefCache::new(),
            tick_ms,
            tunnel_bad: None,
            ip_note: None,
            rx_ip: None,
            restore_max,
            win_last,
            win_saved_at: Instant::now(),
            notice,
            // only on a first run, or after the saved position was unusable
            fit_screen: win_last.is_none(),
            autoconnect,
            launch_wait: None,
            launch_wait_at: None,
            session_started,
            settings_query: String::new(),
            protect_state: load_warning.is_some(),
            protect_logged: false,
            refusals: v2rayrust::probe::Refusals::new(),
            ks_skip_logged: false,
            probe_hold: None,
            knob: None,
            styled: None,
        };
        app.st.clamp_selection();
        app.tray = tray::create();
        tray::spawn_event_thread(cc.egui_ctx.clone());
        if let Some(l) = listener {
            if instance_key.is_none() {
                app.log(
                    "warning: the system's random generator would not provide a key for the single-instance hand-shake, so another local program can ask this window to come forward.",
                );
            }
            let ctx = cc.egui_ctx.clone();
            instance::serve(l, instance_key.as_deref(), move || {
                tray::request_show();
                ctx.request_repaint();
            });
        }
        // a rule from an older build is upgraded once, and saved back, so the
        // next launch has nothing to do
        if let Some(line) = store::rules_upgraded_line(app.st.rules_upgraded) {
            app.log(line);
            app.save();
        }
        if tun_stack_removed {
            app.log(
                "The tunnel stack setting said system or mixed, which are no longer offered: the setting is gvisor now, and the connection uses gvisor.",
            );
            app.save();
        }
        // the same for a state file that held credentials in clear: the scrub
        // happened in memory on load, and this is the save that takes it off the
        // disk - so a machine that never connects again still stops holding it
        // Only the raw-key drops are announced: a pruned entry for a deleted
        // server is not a leak, and announcing it would cry wolf on a machine
        // that never held one.
        if let Some(line) = store::last_used_scrubbed_line(app.st.last_used_raw) {
            app.log(line);
            // and once in the window, for the person rather than the log - but
            // never over a notice that is already there: a machine with no core
            // and a pre-fix file must still say why it cannot connect
            // appended rather than dropped: the window's bar wraps, and the
            // sentence he needs to act on must reach him even when something
            // else is already being said
            let security = store::last_used_scrub_notice(app.st.last_used_raw);
            if let Some(sentence) = security {
                app.notice = Some(match app.notice.take() {
                    Some(existing) => format!("{existing} {sentence}"),
                    None => sentence,
                });
            }
            app.save();
        } else if app.st.last_used_scrubbed > 0 {
            // stale entries only: the file still has to be written again
            app.save();
        }
        if app.tray.is_none() {
            app.log("No tray icon on this machine, so closing the window exits the app.");
        }
        // No core anywhere: fetch one now, on the same verified path the update
        // button takes, into the locked folder - and say so when it lands. He
        // asked for this to be automatic with no dialog, and for it not to be
        // silent, so the notice is the whole of the interaction.
        if app.core_path.is_none() {
            app.update_core();
        }
        app
    }
    /// Remember where the window is, so a relaunch opens where it was left.
    /// While the window is maximised the reported rectangle is the maximised
    /// one, so the last normal size is kept and only the flag changes.

    /// A config or core failure: the exact text goes to the log, a sentence the
    /// user can act on goes to the window.
    pub(crate) fn fail_core(&mut self, raw: String) {
        self.log(format!("error: {raw}"));
        let plain = diag::core_failure(&raw).unwrap_or_else(|| diag::plain(&raw));
        self.last_error = Some(plain);
        // a config the core will not accept never becomes acceptable by
        // waiting, so this never enters the retry loop
        self.config_error = diag::config_refused(&raw);
        // the switch may already be armed by the time the core refuses: the
        // machine has to be released here, not only in rollback
        let f = if self.config_error {
            v2rayrust::teardown::Failure::Config
        } else {
            v2rayrust::teardown::Failure::Core
        };
        self.release_network(f);
        self.attempts = 0;
        self.reconnect_at = None;
        if self.config_error {
            self.log("Not retrying: the core refused this config.");
        }
    }

    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        if self.phase != Phase::Idle {
            self.attempts = 0;
            self.reconnect_at = None;
            self.disconnect(true);
        }
        self.mode = m;
        self.st.mode = match m {
            Mode::Proxy => "proxy".to_string(),
            Mode::Vpn => "vpn".to_string(),
        };
        self.save();
        self.log(format!("Mode switched to {}.", m.label()));
    }

    /// Everything that can go wrong before the core is started. Nothing has
    /// touched the network at this point.

    /// Everything that can go wrong before the core is started. Nothing has
    /// touched the network at this point.
    pub(crate) fn fail_connect(&mut self, msg: String) {
        self.log(format!("error: {msg}"));
        self.last_error = Some(msg);
        self.release_network(v2rayrust::teardown::Failure::Connect);
    }

    /// Every connection counts from zero. The box on Home is this session, not
    /// the day and not the run, and the Traffic page opens on the same session
    /// so a day total cannot be left on screen from last time.

    /// Undo everything a failed or dropped connection may have changed.
    /// Everything a session can leave behind, in one place, so no failure path
    /// can forget a step. A failure that leaves the kill switch armed is a
    /// machine with no internet and a window that says Idle.
    pub(crate) fn release_network(&mut self, f: v2rayrust::teardown::Failure) {
        let live = self.phase != Phase::Idle;
        // Fail closed, when the user asked for it, keeps the filters armed for
        // the one case they exist for: the core died while a tunnel was up.
        // Everything else - stopping, quitting, a refused config - releases
        // them, because in none of those is there a tunnel to protect.
        let hold = v2rayrust::teardown::holds_filters(f, live, self.st.fail_closed);
        let s = v2rayrust::teardown::steps_with(f, live, self.mode == Mode::Vpn, self.st.fail_closed);
        if hold {
            self.holding = true;
            self.notice = Some(
                "The tunnel is down and the kill switch is still blocking: nothing leaves this machine until you retry or disconnect."
                    .to_string(),
            );
            self.log(
                "Fail closed: the tunnel is down and the kill switch is still blocking, so nothing leaves this machine until you retry or disconnect.",
            );
        }
        // the sampler asks a port that is about to disappear; stop it first so
        // no "stats port: connection timed out" warning can follow the failure
        if s.stop_traffic {
            self.stop_traffic();
            self.stats_pending = None;
        }
        if s.stop_core {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        if s.restore_proxy {
            if let Some(b) = self.proxy_backup.take() {
                if let Err(e) = sysproxy::restore(&b) {
                    self.log(format!("warning: could not restore the system proxy: {e}"));
                }
            }
        }
        if s.cleanup_tunnel {
            self.cleanup_tunnel();
        }
        if s.remove_markers {
            for m in ["tunnel-active", "killswitch-active"] {
                let _ = std::fs::remove_file(store::data_dir().join(m));
            }
        }
        // The config the core was running is the server's credentials in clear.
        // It is not needed once the core is gone, so it does not stay in a
        // folder any process running as this user can read. Both modes' files:
        // a run that connected in VPN mode and then in Proxy mode would leave
        // the first one behind.
        for mode in [lockdir::Mode::Vpn, lockdir::Mode::Proxy] {
            let _ = std::fs::remove_file(lockdir::config_path(&store::data_dir(), mode));
        }
        if s.disarm {
            self.disarm_kill_switch();
            self.holding = false;
        }
        self.phase = Phase::Idle;
        self.deadline = None;
        self.running_stack = None;
    }

    pub(crate) fn rollback(&mut self, reason: String) {
        let was_live = self.phase != Phase::Idle;
        // every step of the teardown is decided in teardown::steps, and tested
        self.release_network(v2rayrust::teardown::Failure::Core);
        self.log(format!("error: {reason}"));
        self.log(v2rayrust::teardown::done_line(
            v2rayrust::teardown::Failure::Core,
        ));
        // the window shows a sentence the user can act on, never the raw core
        // line, and never the previous attempt's text
        let plain = diag::tun_blocked(&reason)
            .or_else(|| diag::core_failure(&reason))
            .unwrap_or_else(|| diag::plain(&reason));
        self.last_error = Some(plain);
        if self.config_error {
            // the core rejected the config itself: the same config fails the
            // same way every five seconds, and the loop only buries the reason
            self.attempts = 0;
            self.reconnect_at = None;
            self.log("Not retrying: the core refused this config. Fix the server or the link, then press Retry.");
            return;
        }
        if was_live && self.auto_reconnect && self.attempts < 10 {
            self.attempts += 1;
            let wait = retry_wait(self.attempts);
            self.reconnect_at = Some(Instant::now() + wait);
            self.log(format!("Retrying in {}s (attempt {})", wait.as_secs(), self.attempts));
        }
    }

    pub(crate) fn connect(&mut self) {
        if self.phase != Phase::Idle {
            return;
        }
        // From here on this run has claimed the tunnel, so the launch-time
        // sweep of a dead run's leftovers cannot remove the adapter the core is
        // about to create. The claim and the removal share one lock, so the two
        // cannot interleave: a sweep already removing finishes first, and one
        // that arrives later stands down. The check-then-remove version of this
        // killed a live tunnel at 14:30:30 on his machine.
        let waited = self.session_started.claim();
        // What a connection costs the window before the core is asked for. The
        // review called this path a place where the UI thread blocks through a
        // name lookup, a config check and the firewall arm; the parts are timed
        // here so the answer is a number rather than a reading of the code.
        let mut phases: Vec<(&'static str, f64)> = Vec::new();
        let mut mark = std::time::Instant::now();
        let mut lap = |name: &'static str| {
            phases.push((name, mark.elapsed().as_secs_f64() * 1000.0));
            mark = std::time::Instant::now();
        };
        // a reconnect after a drop is the same session and keeps its log: the
        // lines that explain the drop are the ones worth having. A connection
        // the user starts is a new session, and it starts clean.
        let auto_retry = self.reconnect_at.is_some();
        if !auto_retry {
            // The log on screen is this session. The first connection of a run
            // keeps the startup lines, because the warning about how the last
            // run ended is one of them; every connection after that starts
            // empty, and what it replaces goes to log-previous.txt in the data
            // folder rather than being thrown away.
            if self.session_logged {
                core_proc::rotate(&self.logs);
            }
            self.session_logged = true;
            self.route_warned = false;
            self.handshake_probe_len = 0;
            self.reset_session_traffic();
        }
        // A launch with something to sweep can hold the gate for about a second
        // of PowerShell, and this connection waited for it. Said after the log
        // above so a new session's own log is where it lands; a launch with
        // nothing to sweep has no sweep and never prints it.
        if waited >= Duration::from_millis(50) {
            self.log(format!(
                "The connection waited {} ms for the launch sweep to finish.",
                waited.as_millis()
            ));
        }
        // a batch picked before connecting is meaningless once a tunnel is up
        self.ms_clear();
        self.reconnect_at = None;
        self.last_error = None;
        self.config_error = false;
        self.attempt_from = self.logs.lock().map(|g| g.len()).unwrap_or(0);

        let srv = match self.st.current().cloned() {
            Some(s) => s,
            None => return self.fail_connect("Pick a server first, or add one.".into()),
        };
        // One authority for "can this mode carry this server". The editor and
        // the import path ask the same question, so a server that got into the
        // list is never refused here with a different sentence.
        if let Err(e) = vpn::check_supported(&srv, self.mode) {
            return self.fail_connect(e);
        }
        // the request the server will see, in the log: when a CDN answers 400
        // this line is what says whether the path or the host was wrong
        if self.mode == Mode::Vpn {
            self.log(v2rayrust::vpn::describe(&srv));
        }
        let core = match self.core_path.clone() {
            Some(c) => c,
            None => {
                return self.fail_connect(
                    "sing-box.exe is missing. Unzip the whole folder and run V2RayRust.exe from inside it.".into(),
                )
            }
        };
        if self.mode == Mode::Vpn && !self.elevated {
            return self.fail_connect(
                "VPN mode needs administrator rights. Use the button at the top, or switch to Proxy mode.".into(),
            );
        }
        // another proxy client holding our ports is the most common first-run
        // failure, and the core's own error for it says nothing a person can use
        for p in [self.st.socks_port, self.st.http_port] {
            if core_proc::port_open(p) {
                return self.fail_connect(format!(
                    "Port {p} is already in use by another program. Change the SOCKS and HTTP ports in Settings, then connect again."
                ));
            }
        }

        // The core would look the server's name up itself, with the system
        // resolver and outside the tunnel, and we would never see the answer.
        // When that answer is wrong the core dials a machine we did not pick,
        // and the only thing the user sees is whatever that machine says back.
        // So the name is looked up here, once, and the core is handed the
        // address; the name stays as the TLS name and as the Host header.
        // The lookup is capped: a resolver that never answers must not hold the
        // window. If it runs out of time the name goes to the core as it did
        // before 1.46, and the log says so.
        let (srv, note) = vpn::pin_dial_within(&srv, Duration::from_millis(1500));
        self.log(note);
        lap("lookup");
        let resolver = v2rayrust::dns::Resolver::from_stored(&self.st.dns);
        // No upgrade of our own here. The check used to run before the tunnel
        // started, which meant the app opened a second connection to the same ws
        // path within a second of the core's own - and a server that allows one
        // session per identity, or an edge with a per-IP cap, resets whichever
        // connection loses that race. The diagnosis it produces is only needed
        // when a handshake is actually refused, and that path already triggers
        // the same check, rate limited, from the core's own refusal line.
        // the routing and DNS choices the user made. A rule set address that
        // did not pass the check is treated as absent rather than sent.
        let route_opts = vpn::RouteOpts {
            split: self.st.split.clone(),
            bypass_lan: self.st.bypass_lan,
            stack: vpn::TunStack::from_stored(&self.st.tun_stack),
            ads: if self.st.block_ads && vpn::valid_ads_url(&self.st.ads_url) {
                Some(self.st.ads_url.trim().to_string())
            } else {
                None
            },
        };
        let dns_opts = v2rayrust::dns::DnsOpts {
            udp: self.st.dns_proto == "udp",
            h3: self.st.dns_h3,
            fakeip: self.st.dns_fakeip,
        };
        let built = match self.mode {
            Mode::Vpn => vpn::build_config_opts(
                &srv,
                &resolver,
                self.st.ipv6,
                self.st.allow_quic,
                &route_opts,
                &dns_opts,
            ),
            Mode::Proxy => {
                vpn::build_proxy_config(&srv, self.st.socks_port, self.st.http_port, &resolver)
            }
        };
        let mut cfg = match built {
            Ok(c) => c,
            Err(e) => return self.fail_connect(e),
        };
        lap("config");
        // Every other server rides along as an extra outbound, so a "Ping all"
        // while the tunnel is up is answered by the core that is already
        // running: it dials each server itself and no test traffic goes through
        // the tunnel. The connection itself is untouched - these outbounds are
        // only reachable by tag through the stats endpoint below.
        vpn::with_test_outbounds(&mut cfg, &self.st.servers, self.st.selected);
        if self.st.allow_insecure {
            vpn::apply_insecure(&mut cfg);
        }
        vpn::set_log_level(&mut cfg, self.st.detailed_log);
        // The stack this connection is actually carrying traffic with. The
        // switch in Settings only becomes a config here, so this is the only
        // value that can label a measurement: reading the switch instead means
        // a run made on gvisor can be filed under mixed, and the page then
        // says mixed is faster when nothing measured mixed at all.
        self.running_stack = Some(route_opts.stack.key().to_string());
        // said once per connection, because both of them are per server and
        // both of them are the first thing to suspect when a connection that
        // used to work starts dying
        // Said only when it is not the default: a comparison is only a
        // comparison if the log says which stack built the config.
        if route_opts.stack != vpn::TunStack::Gvisor {
            self.log(format!("tunnel stack: {}", route_opts.stack.key()));
        }
        if srv.mux {
            self.log("multiplexing is on for this server (smux, 8 streams)");
        }
        if srv.fragment {
            self.log("the TLS handshake is fragmented for this server");
        }

        // Where the config goes, and what has to be true of the folder before it
        // is written. In VPN mode the core that reads this file runs with
        // administrator rights, so the folder is asked to be administrator-only
        // first, and a folder that cannot be made so stops the connection: the
        // digest check below catches a file swapped while it is being written,
        // and the DACL is what stops one being swapped after the check. In Proxy
        // mode the core runs as the user, a folder the user can write is no step
        // up, and nothing is asked of Windows.
        let cfg_mode = if self.mode == Mode::Vpn {
            lockdir::Mode::Vpn
        } else {
            lockdir::Mode::Proxy
        };
        let path = lockdir::config_path(&store::data_dir(), cfg_mode);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if lockdir::needs_lock(cfg_mode) {
            let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            if let Err(e) = folder_guard::lock(&dir) {
                // the detail in the log, the sentence in the window: what went
                // wrong is a Windows error code, and what to do about it is not
                self.log(format!("warning: {e}"));
                // the sentence stays English here and the window draws it in the
                // window's language: the log is the diagnostic record, and the
                // Home card translates what it shows
                return self.fail_connect(lockdir::REFUSED.to_string());
            }
            // a config left by an older build was created before the lock and
            // keeps the entries it inherited then, so it is written fresh
            let _ = std::fs::remove_file(&path);
        }
        // the per-app view needs the core's connection table on loopback
        let stats_port = free_loopback_port();
        let stats_secret = session_secret();
        // a core that refused the endpoint once is never asked again
        let mut stats_on = !self.st.stats_off;
        if stats_on {
            vpn::with_stats(&mut cfg, stats_port, &stats_secret);
        }
        // The text handed to the core is kept: the check cache is keyed on
        // exactly these bytes, and they are what the key describes.
        let mut cfg_text = String::new();
        let write_cfg = |cfg: &serde_json::Value, txt: &mut String| -> Result<(), String> {
            *txt = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
            v2rayrust::cfgfile::write(&path, txt).map(|_| ())
        };
        if let Err(e) = write_cfg(&cfg, &mut cfg_text) {
            return self.fail_core(e);
        }
        lap("write");
        // The check is a whole second core process, so it runs only when one of
        // the inputs changed: the same inputs build the same config, and a
        // config that passed once in this run passes again.
        let check_key = format!(
            "{}|{}",
            vpn::route_opts_key(&route_opts, &dns_opts),
            vpn::config_check_key(
                &srv,
                self.st.ipv6,
                self.st.allow_quic,
                self.st.allow_insecure,
                self.st.detailed_log,
                self.st.socks_port,
                self.st.http_port,
                &self.st.dns,
                matches!(self.mode, Mode::Vpn),
            )
        );
        // A whole second core process, so it runs only when the question is new:
        // the same inputs in this run, or - across runs - the same text for the
        // same core, which cannot answer differently and whose answer was
        // already yes for a config that connected.
        let core_id = v2rayrust::checkcache::core_id(&core);
        let cache_key = v2rayrust::checkcache::key(&cfg_text, core_id.0, core_id.1);
        let cached = v2rayrust::checkcache::known(&v2rayrust::checkcache::path(), &cache_key);
        if self.checked_cfg.as_deref() == Some(check_key.as_str()) || cached {
            // already validated in this run, or by this core on a config that
            // connected before
        } else if let Err(e) = core_proc::check_singbox(&core, &path) {
            // a core that does not know rule sets must not cost the user his
            // connection: the ads section is dropped, the rest is checked again,
            // and the switch is turned off so it is not silently ignored
            if vpn::ads_refused(&e) && route_opts.ads.is_some() {
                self.st.block_ads = false;
                self.save();
                self.log(
                    "warning: this core refused the ad rule set, so it was left out. The tunnel runs normally without it.",
                );
                let mut without = route_opts.clone();
                without.ads = None;
                let rebuilt = match self.mode {
                    Mode::Vpn => vpn::build_config_opts(
                        &srv,
                        &resolver,
                        self.st.ipv6,
                        self.st.allow_quic,
                        &without,
                        &dns_opts,
                    ),
                    Mode::Proxy => {
                        vpn::build_proxy_config(&srv, self.st.socks_port, self.st.http_port, &resolver)
                    }
                };
                match rebuilt {
                    Ok(mut c) => {
                        vpn::with_test_outbounds(&mut c, &self.st.servers, self.st.selected);
                        if self.st.allow_insecure {
                            vpn::apply_insecure(&mut c);
                        }
                        vpn::set_log_level(&mut c, self.st.detailed_log);
                        if stats_on {
                            vpn::with_stats(&mut c, stats_port, &stats_secret);
                        }
                        if let Err(e2) = write_cfg(&c, &mut cfg_text) {
                            return self.fail_core(e2);
                        }
                        if let Err(e2) = core_proc::check_singbox(&core, &path) {
                            return self.fail_core(e2);
                        }
                        cfg = c;
                    }
                    Err(e2) => return self.fail_core(e2),
                }
            } else if !(stats_on && v2rayrust::vpn::stats_refused(&e)) {
                // not our section's fault: this is a real config problem
                return self.fail_core(e);
            }
            // this core has no clash api. Drop the section for good, write the
            // config it can accept, and run that - never retry with a config
            // the core has already refused.
            vpn::without_stats(&mut cfg);
            self.st.stats_off = true;
            self.save();
            stats_on = false;
            if let Err(e2) = write_cfg(&cfg, &mut cfg_text) {
                return self.fail_core(e2);
            }
            if let Err(e2) = core_proc::check_singbox(&core, &path) {
                return self.fail_core(e2);
            }
            self.log(
                "warning: this core has no stats endpoint, so per-app traffic is unavailable. The tunnel runs normally.",
            );
        }
        self.checked_cfg = Some(check_key);
        lap("check");
        // the text that is about to run, held until the tunnel is up
        self.check_ok_key = Some(v2rayrust::checkcache::key(&cfg_text, core_id.0, core_id.1));

        // Only now do we touch the network.
        if self.mode == Mode::Vpn {
            if let Some(b) = self.proxy_backup.take() {
                let _ = sysproxy::restore(&b);
            }
            let _ = std::fs::write(store::data_dir().join("tunnel-active"), b"1");
            // the filters go on before the core dials, so there is no moment
            // where the tunnel is up and nothing is blocked
            self.arm_kill_switch(&srv);
            lap("arm");
        }
        // The file was written, checked by a second core, and is about to be run
        // by the one that keeps the tunnel. In between it sat in a folder any
        // process running as this user can write, and this process is elevated,
        // so the bytes are read back and compared with what was written. A file
        // that changed stops here instead of running.
        let want = match serde_json::to_string_pretty(&cfg) {
            Ok(t) => v2rayrust::cfgfile::Digest::of(t.as_bytes()),
            Err(e) => return self.fail_core(e.to_string()),
        };
        if let Err(e) = v2rayrust::cfgfile::verify(&path, want) {
            self.log(format!("warning: {e}"));
            return self.fail_core(e);
        }
        match core_proc::start(&core, &path, self.logs.clone(), self.st.allow_insecure_ciphers) {
            Ok(child) => {
                self.child = Some(child);
                self.phase = Phase::Connecting;
                self.connect_started = Some(Instant::now());
                self.deadline = Some(Instant::now() + Duration::from_secs(30));
                self.log(format!(
                    "Starting {} mode: {} ({})",
                    self.mode.label(),
                    srv.name,
                    srv.summary()
                ));
                if stats_on {
                    self.stat_port = stats_port;
                    self.stat_secret = stats_secret.clone();
                } else {
                    self.stat_port = 0;
                    self.stat_secret.clear();
                }
                self.stats_pending = if stats_on {
                    Some((stats_port, stats_secret))
                } else {
                    None
                };
            }
            Err(e) => self.fail_core(e),
        }
        lap("start");
        // Said only when it is worth a line: a connection that cost the window
        // fifty milliseconds or more names the parts, and one that cost less
        // says nothing, because most of them do.
        if let Some(line) = v2rayrust::cost::line(&phases) {
            self.log(line);
        }
    }

    /// Schedule the exit-address reading. It is never taken at the instant the
    /// tunnel reports itself up: the machine's old route can still be in place
    /// for a moment, and a reading taken then is the user's own address, which
    /// is exactly what must never be shown as the exit.
    /// One real upgrade to the server, logged with the status, where it points
    /// and who answered.
    ///
    /// The core reports a refused handshake as "unexpected HTTP response
    /// status: 308" and says nothing else, which leaves out the two facts that
    /// decide the diagnosis: the address the request was sent to and the server
    /// that answered it. This sends the same request the core sends and logs
    /// the answer, so the log reads "sent to https://... by cloudflare"
    /// instead of only the code.

    /// Schedule the exit-address reading. It is never taken at the instant the
    /// tunnel reports itself up: the machine's old route can still be in place
    /// for a moment, and a reading taken then is the user's own address, which
    /// is exactly what must never be shown as the exit.
    /// One real upgrade to the server, logged with the status, where it points
    /// and who answered.
    ///
    /// The core reports a refused handshake as "unexpected HTTP response
    /// status: 308" and says nothing else, which leaves out the two facts that
    /// decide the diagnosis: the address the request was sent to and the server
    /// that answered it. This sends the same request the core sends and logs
    /// the answer, so the log reads "sent to https://... by cloudflare"
    /// instead of only the code.
    pub(crate) fn start_handshake_probe(&mut self) {
        let srv = match self.st.current().cloned() {
            Some(s) => s,
            None => return,
        };
        self.handshake_probe_at = Some(Instant::now());
        self.handshake_probe_len = self.logs.lock().map(|g| g.len()).unwrap_or(0);
        let logs = self.logs.clone();
        std::thread::spawn(move || {
            let line = match v2rayrust::probe::ws_probe(&srv) {
                Ok(a) => format!("handshake check: {}", a.summary()),
                Err(e) => format!("handshake check could not be made: {e}"),
            };
            core_proc::push(&logs, format!("{} {}", clock(), line));
        });
    }

    pub(crate) fn start_traffic(&mut self, port: u16, secret: String) {
        self.stop_traffic();
        if let Ok(mut g) = self.traffic.lock() {
            *g = apps::Snapshot::default();
        }
        let shared = self.traffic.clone();
        let logs = self.logs.clone();
        let stop = Arc::new(AtomicBool::new(false));
        self.traffic_stop = Some(stop.clone());
        // one reading per period, 0.5 s to 2 s; the store still writes to disk
        // every 5 s, so a faster panel does not mean a faster disk
        let period = Duration::from_millis(self.st.traffic_period_ms.clamp(500, 2000) as u64);
        let visible = self.traffic_visible.clone();
        let ctx = self.ctx.clone();
        v2rayrust::cpuprof::spawn_named("traffic", move || {
            let mut runner = apps::Runner::new(port, secret, logs.clone());
            let mut next = Instant::now() + period;
            loop {
                // One sleep to the next reading, not twenty short ones: the old
                // loop woke every 50 ms to look at the clock, which is twenty
                // thread wakeups a second for a reading that happens once every
                // one to two. A stop still lands within one period, which is
                // what the short sleeps were for and no longer needs them.
                loop {
                    if stop.load(Ordering::Relaxed) {
                        runner.finish();
                        v2rayrust::cpuprof::unregister();
                        return;
                    }
                    let now = Instant::now();
                    if now >= next {
                        break;
                    }
                    std::thread::sleep((next - now).min(Duration::from_millis(250)));
                }
                next += period;
                if next < Instant::now() {
                    next = Instant::now() + period;
                }
                let snap = runner.tick();
                if let Ok(mut g) = shared.lock() {
                    *g = snap;
                }
                // one frame per reading, and only while the page is on screen:
                // the panel is not redrawn for numbers nobody is looking at
                if visible.load(Ordering::Relaxed) {
                    if let Some(c) = &ctx {
                        c.request_repaint();
                    }
                }
            }
        });
    }

    pub(crate) fn stop_traffic(&mut self) {
        if let Some(s) = self.traffic_stop.take() {
            s.store(true, Ordering::Relaxed);
        }
    }

    /// Undo the tunnel, timed. The routes go first in this process, so a
    /// rollback does not wait on a PowerShell start; the rest follows detached.
    /// The duration is only said when the detailed log is on, because it is a
    /// number for diagnosing, not for using.

    /// Undo the tunnel, timed. The routes go first in this process, so a
    /// rollback does not wait on a PowerShell start; the rest follows detached.
    /// The duration is only said when the detailed log is on, because it is a
    /// number for diagnosing, not for using.
    pub(crate) fn cleanup_tunnel(&mut self) {
        let t0 = Instant::now();
        let removed = v2rayrust::netfix::cleanup_routes_direct(vpn::TUN_NAME).unwrap_or(0);
        netfix::cleanup_tunnel_detached(vpn::TUN_NAME);
        if self.st.detailed_log {
            self.log(format!(
                "Tunnel cleanup: {removed} route(s) removed directly in {} ms, the rest follows detached.",
                t0.elapsed().as_millis()
            ));
        }
    }

    /// Arm the kill switch when the user turned it on. The decision and both
    /// sentences live in killswitch, where they are tested.

    /// Arm the kill switch when the user turned it on. The decision and both
    /// sentences live in killswitch, where they are tested.
    /// Replace the bundled core with the latest release, from inside the app.
    ///
    /// The path is the same one a config swap takes: download to a folder of its
    /// own, check the bytes against the digest the release published, ask the new
    /// binary for its own version, and only then touch anything the app runs. The
    /// core that was there is renamed rather than deleted and stays until a
    /// connection has worked with the new one, so a core that does not run is a
    /// rename away from being put back.
    ///
    /// Nothing is replaced while anything is running: the file being replaced is
    /// the one the tunnel's process was started from.
    pub(crate) fn update_core(&mut self) {
        if self.core_update_rx.is_some() {
            return;
        }
        if self.phase != Phase::Idle || self.child.is_some() {
            self.log(
                "warning: the core can only be replaced while nothing is running. Disconnect first.",
            );
            self.core_update = Some(
                "Disconnect first: the core cannot be replaced while a tunnel is running."
                    .to_string(),
            );
            return;
        }
        // A missing core is not a dead end: the app fetches one into the locked
        // folder under the app data directory and starts using it. That is what
        // he asked for - no dialog, but not silence either, so the line lands in
        // the window when it is in place.
        if self.core_path.is_none() {
            // Asked here, before a byte of the download is fetched, because the
            // promise is that a folder which cannot take the file is a sentence
            // now rather than a failed install after eight megabytes. The
            // install itself still re-checks: this is the same question, asked
            // early, not a different one.
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()));
            if let Some(exe_dir) = exe_dir {
                if let Err(e) = v2rayrust::corepath::can_install_into(&exe_dir) {
                    self.log(format!("error: {e}"));
                    self.core_update = Some(format!(
                        "The core could not be installed: {e}. Move the app to a folder you can write to, or put sing-box.exe next to it yourself."
                    ));
                    return;
                }
            }
            self.log(
                "There is no core beside the app, so one is being downloaded from the sing-box release.",
            );
        }
        let local = self.core_version.clone();
        // The config this app builds for the server it would connect to. The
        // candidate core is asked to take it before it is allowed near the app's
        // folder: a release can publish a digest, answer its own version, and
        // still be built without the tunnel stack or the stats endpoint this app
        // depends on, and then the stack switch would quietly measure the same
        // stack three times under three names.
        let candidate = self.candidate_config();
        let dir = store::data_dir().join("core-update");
        let (tx, rx) = channel();
        self.core_update_rx = Some(rx);
        self.core_dl = None;
        self.core_update = Some("Checking the release feed…".to_string());
        self.log("Core update: checking the release feed.");
        std::thread::spawn(move || {
            let step = || -> Result<(PathBuf, String), String> {
                let body = net::fetch_text(
                    "https://api.github.com/repos/SagerNet/sing-box/releases/latest",
                )?;
                let (latest, asset) = v2rayrust::update::parse_release(&body)
                    .ok_or_else(|| "the release feed did not read as a release".to_string())?;
                let asset = asset.ok_or_else(|| {
                    format!(
                        "release {} has no Windows 64-bit core in it",
                        latest.version
                    )
                })?;
                if !v2rayrust::update::is_https(&asset.url) {
                    return Err(format!(
                        "release {} serves its Windows core over a plain connection, so it will not be downloaded",
                        latest.version
                    ));
                }
                if !asset.installable() {
                    return Err(format!(
                        "release {} does not publish a digest for its Windows core, so it cannot be checked and will not be installed",
                        latest.version
                    ));
                }
                if !v2rayrust::update::is_newer(local.as_deref().unwrap_or("0"), &latest.version) {
                    return Err(format!(
                        "the core in this folder is {} and the latest release is {}: nothing to do",
                        local.as_deref().unwrap_or("an unknown version"),
                        latest.version
                    ));
                }
                let _ = std::fs::remove_dir_all(&dir);
                // The archive and the unpacked core live in a folder only an
                // administrator can write while they are there. The staging
                // folder was one any process running as the user could write,
                // which is the whole hole: the zip could be swapped after the
                // digest check and the binary out of the swapped zip is run for
                // its version and renamed in as the core, which runs elevated.
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("the update folder could not be made: {e}"))?;
                if let Err(e) = v2rayrust::folder_guard::lock(&dir) {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(format!(
                        "the update folder could not be made administrator-only, so nothing was downloaded: {e}"
                    ));
                }
                let zip = dir.join(&asset.name);
                // a number that moves, once a megabyte, so a slow line is a
                // wait with a figure in it rather than a dead button
                let mut last = 0u64;
                let (got, digest) = net::download_to(&asset.url, &zip, 120 * 1024 * 1024, &mut |n| {
                    if n - last >= 1024 * 1024 {
                        last = n;
                        let _ = tx.send(CoreUpdate::Bytes(n, asset.size));
                    }
                })?;
                if got != asset.size {
                    return Err(format!(
                        "the download is {got} bytes and the release says {}: nothing was replaced",
                        asset.size
                    ));
                }
                if digest != asset.sha256 {
                    let _ = std::fs::remove_file(&zip);
                    return Err(
                        "the download does not match the digest the release published, so it was deleted and nothing was replaced"
                            .to_string(),
                    );
                }
                // The digest above was computed while the bytes went past. What
                // matters is the file on disk: it is opened so that nothing can
                // write, rename or delete it, measured through that handle, and
                // unpacked while the handle is still open. So the bytes that
                // were checked are the bytes that get unpacked.
                let mut pinned = v2rayrust::coreinstall::Pinned::open(&zip)?;
                let (on_disk, disk_digest) = pinned.measure()?;
                if on_disk != asset.size || disk_digest != asset.sha256 {
                    let _ = std::fs::remove_file(&zip);
                    return Err(
                        "the file on disk is not the file that was downloaded, so it was deleted and nothing was replaced"
                            .to_string(),
                    );
                }
                let out = dir.join(&latest.version);
                let extracted = v2rayrust::coreinstall::extract(&zip, &out);
                drop(pinned);
                extracted?;
                let exe = v2rayrust::coreinstall::find_exe(&out).ok_or_else(|| {
                    "the release zip has no sing-box.exe in it".to_string()
                })?;
                // the last check before the app's own folder changes: the new
                // binary has to answer for itself
                let said = core_proc::core_version(&exe)
                    .ok_or_else(|| "the new core does not answer its own version".to_string())?;
                // equality on the parsed version, not a substring: "1.14.9" is
                // inside "1.14.90", and a report that names no version at all
                // ("(devel)") is not a match either
                let answered = v2rayrust::update::version_of(&said);
                if answered.as_deref() != Some(latest.version.trim()) {
                    return Err(format!(
                        "the new core answers {said}, not {}, so nothing was replaced",
                        latest.version
                    ));
                }
                // and it has to be able to carry the config this app builds
                if let Some(text) = candidate.clone() {
                    let probe = dir.join("candidate-config.json");
                    std::fs::write(&probe, text.as_bytes())
                        .map_err(|e| format!("the check config could not be written: {e}"))?;
                    let took = core_proc::check_output(&exe, &probe);
                    let _ = std::fs::remove_file(&probe);
                    let said_check = match took {
                        Ok(said) => said,
                        Err(e) => {
                            return Err(format!(
                                "the new core refused the config this app builds, so nothing was replaced: {e}"
                            ))
                        }
                    };
                    // a core that takes the config and warns the tunnel stack is
                    // deprecated is worse than one that refuses it: the switch
                    // would look like it worked and measure nothing
                    if v2rayrust::coreinstall::stack_is_deprecated(&said_check) {
                        return Err(
                            "the new core takes the config but says the tunnel stack option is deprecated, which would make the stack switch do nothing, so nothing was replaced"
                                .to_string(),
                        );
                    }
                }
                Ok((exe, latest.version))
            };
            let _ = tx.send(CoreUpdate::Done(step()));
        });
    }

    /// The config this app would hand the core for the server it would connect
    /// to, as text: the question a candidate core has to answer before it is
    /// allowed to replace the one that works. `None` when there is no server or
    /// the config cannot be built, which means there is nothing to ask - the
    /// download then proceeds on the digest and the version alone.
    fn candidate_config(&self) -> Option<String> {
        let srv = self.st.current()?.clone();
        let resolver = v2rayrust::dns::Resolver::from_stored(&self.st.dns);
        let route_opts = vpn::RouteOpts {
            split: self.st.split.clone(),
            bypass_lan: self.st.bypass_lan,
            stack: vpn::TunStack::from_stored(&self.st.tun_stack),
            // a rule set is fetched from the network when the core starts; the
            // check is about what this build understands, so it is left out
            ads: None,
        };
        let dns_opts = v2rayrust::dns::DnsOpts {
            udp: self.st.dns_proto == "udp",
            h3: self.st.dns_h3,
            fakeip: self.st.dns_fakeip,
        };
        let mut cfg = match self.mode {
            Mode::Vpn => vpn::build_config_opts(
                &srv,
                &resolver,
                self.st.ipv6,
                self.st.allow_quic,
                &route_opts,
                &dns_opts,
            )
            .ok()?,
            Mode::Proxy => vpn::build_proxy_config(&srv, self.st.socks_port, self.st.http_port, &resolver).ok()?,
        };
        vpn::with_test_outbounds(&mut cfg, &self.st.servers, self.st.selected);
        if self.st.allow_insecure {
            vpn::apply_insecure(&mut cfg);
        }
        // the stats section the app asks for, so a core built without the clash
        // api is refused here rather than after it has replaced a working core
        if !self.st.stats_off {
            vpn::with_stats(&mut cfg, 9090, "check-only");
        }
        serde_json::to_string_pretty(&cfg).ok()
    }

    /// Put the downloaded core in place, once the worker says it is good. Runs on
    /// the window's thread, and re-checks that nothing started while the download
    /// was running: the file being replaced is the one a tunnel would be running.
    fn install_core(&mut self, new: PathBuf, version: String) {
        if self.phase != Phase::Idle || self.child.is_some() {
            self.log(
                "warning: a connection started while the core was downloading, so the new core was not put in place.",
            );
            self.core_update = Some(
                "A connection started while the core was downloading, so nothing was replaced."
                    .to_string(),
            );
            return;
        }
        let current = match self.core_path.clone() {
            Some(c) => c,
            None => {
                // A fetched core goes beside the app, in its `core` subfolder:
                // the same trust boundary as the app itself, where a swapped
                // core is no worse than a swapped V2RayRust.exe. Not under the
                // app data folder - a folder under a user-writable parent can be
                // deleted and recreated by that user whatever DACL it carries,
                // so it could never be the folder that cannot be swapped.
                let Some(exe_dir) = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                else {
                    self.log("error: the app's own folder could not be found, so the core was not installed.");
                    return;
                };
                match v2rayrust::corepath::can_install_into(&exe_dir) {
                    Ok(dir) => dir.join(v2rayrust::coreinstall::NAME),
                    Err(e) => {
                        // said plainly, and nothing else is tried: a silent
                        // fallback to a folder that cannot hold it safely is
                        // worse than no core
                        self.log(format!("error: {e}"));
                        self.core_update = Some(format!(
                            "The core could not be installed: {e}. Move the app to a folder you can write to, or put sing-box.exe next to it yourself."
                        ));
                        return;
                    }
                }
            }
        };
        // nothing to keep when there was nothing there: a move, not a swap
        if !current.exists() {
            match std::fs::rename(&new, &current) {
                Ok(()) => {
                    self.core_path = Some(current.clone());
                    self.core_version = Some(version.clone());
                    // the folder's own name, not the full path: a profile path
                    // in the log is a profile path in a diagnostics bundle, and
                    // the bundle does not scrub it
                    let where_ = current
                        .parent()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "its folder".to_string());
                    self.log(format!(
                        "The core was downloaded, checked and put in place: {version}, in the {where_} folder."
                    ));
                    self.notice = Some(v2rayrust::lang::trf(
                        "The core was missing, so it was downloaded, checked and put in place: {}.",
                        &[&version],
                    ));
                    self.core_update = Some(format!("Installed {version}."));
                    let _ = std::fs::remove_dir_all(store::data_dir().join("core-update"));
                    return;
                }
                Err(e) => {
                    self.log(format!("error: the new core could not be put in place: {e}"));
                    self.core_update = Some(format!("The new core could not be put in place: {e}"));
                    return;
                }
            }
        }
        match v2rayrust::coreinstall::swap(&current, &new) {
            Ok(()) => {
                self.core_version = Some(version.clone());
                self.log(format!(
                    "Core updated to {version}. The one it replaced is kept as sing-box.exe.old until a connection works."
                ));
                self.core_update = Some(format!("Updated to {version}."));
                let _ = std::fs::remove_dir_all(store::data_dir().join("core-update"));
            }
            Err(e) => {
                self.log(format!("error: {e}"));
                self.core_update = Some(e);
            }
        }
    }

    /// Ask the project for its latest release, on a thread: the answer is the
    /// only thing that leaves this machine, and nothing comes back but a body.
    pub(crate) fn check_core_update(&mut self) {
        if self.rx_update.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.rx_update = Some(rx);
        std::thread::spawn(move || {
            let res = v2rayrust::net::fetch_text(
                "https://api.github.com/repos/SagerNet/sing-box/releases/latest",
            );
            let _ = tx.send(res);
        });
    }

    /// Ask the rule set's address whether it changed, on a thread: a HEAD
    /// request, so nothing is downloaded and nothing is replaced. The answer is
    /// compared with the last one this app saw, and only that comparison is
    /// shown.
    pub(crate) fn check_ruleset_update(&mut self) {
        if self.rx_ruleset.is_some() {
            return;
        }
        let url = self.st.ads_url.trim().to_string();
        if url.is_empty() {
            self.ruleset_msg = Some(
                v2rayrust::lang::tr("No rule set address is set, so there is nothing to check.")
                    .to_string(),
            );
            return;
        }
        let (tx, rx) = channel();
        self.rx_ruleset = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(v2rayrust::net::head_headers(&url));
        });
    }

    pub(crate) fn arm_kill_switch(&mut self, srv: &Server) {
        if !self.st.kill_switch {
            return;
        }
        use v2rayrust::killswitch::Outcome;
        let core = self.core_path.clone();
        let o = v2rayrust::killswitch::arm_for_core(&srv.address, srv.port, core.as_deref());
        self.log(v2rayrust::killswitch::arm_line(&o));
        match o {
            Outcome::Armed(n) => {
                self.ks_filters = n;
                let _ = std::fs::write(store::data_dir().join("killswitch-active"), b"1");
            }
            Outcome::Refused(why) => {
                self.ks_filters = 0;
                self.notice = Some(v2rayrust::killswitch::failure_sentence(&why));
            }
            Outcome::NoAddress => {}
        }
    }

    /// Take the filters off. Called on every way a session can end, and again
    /// when the switch itself is turned off.

    /// Take the filters off. Called on every way a session can end, and again
    /// when the switch itself is turned off.
    pub(crate) fn disarm_kill_switch(&mut self) {
        self.ks_filters = 0;
        match v2rayrust::killswitch::disarm() {
            Ok(0) => {}
            Ok(n) => {
                let _ = std::fs::remove_file(store::data_dir().join("killswitch-active"));
                self.log(v2rayrust::killswitch::line(false, n));
            }
            Err(e) => {
                self.log(format!("warning: the kill switch filters could not be removed: {e}"))
            }
        }
    }

    pub(crate) fn disconnect(&mut self, manual: bool) {
        self.release_network(v2rayrust::teardown::Failure::Stop);
        self.probed = false;
        self.rx_probe = None;
        // The address this machine has with no tunnel up is learned while idle
        // and kept for the life of the process - which is wrong the moment the
        // tunnel it was learned under was not this one. A run that started with
        // a leftover tunnel up recorded the tunnel's own exit address as the
        // machine's address, and from then on every reading through the tunnel
        // looked like one that never left. Forgetting it here makes the next
        // idle period re-learn it with the network actually restored.
        self.real_ip = None;
        if manual {
            self.attempts = 0;
            self.reconnect_at = None;
            self.log("Disconnected. Your network settings are back to normal.");
        }
    }

    /// Stop an attempt that is still coming up. The click that started it is
    /// the click that ends it: the core is killed, the proxy and the routes go
    /// back, and the retry timer is cleared so nothing fires five seconds later.

    /// Stop an attempt that is still coming up. The click that started it is
    /// the click that ends it: the core is killed, the proxy and the routes go
    /// back, and the retry timer is cleared so nothing fires five seconds later.
    pub(crate) fn cancel_connect(&mut self) {
        if self.phase != Phase::Connecting {
            return;
        }
        self.attempts = 0;
        self.reconnect_at = None;
        self.stop_traffic();
        self.stats_pending = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(b) = self.proxy_backup.take() {
            if let Err(e) = sysproxy::restore(&b) {
                self.log(format!("warning: could not restore the system proxy: {e}"));
            }
        }
        self.cleanup_tunnel();
        let _ = std::fs::remove_file(store::data_dir().join("tunnel-active"));
        self.disarm_kill_switch();
        self.phase = Phase::Idle;
        self.deadline = None;
        self.running_stack = None;
        self.probed = false;
        self.rx_probe = None;
        // a cancel is not a failure: no red text, no retry, no error line
        self.last_error = None;
        self.config_error = false;
        self.log("Cancelled before the tunnel came up. Your network settings are back to normal.");
    }

    /// Measure the accounting instead of trusting it: pull a file of known size
    /// through the tunnel, then compare what arrived with what the core counted
    /// and with what the per-program rows add up to. One line of numbers comes
    /// back to the log and to the panel, so a wrong number is reported instead
    /// of described.

    /// Measure the accounting instead of trusting it: pull a file of known size
    /// through the tunnel, then compare what arrived with what the core counted
    /// and with what the per-program rows add up to. One line of numbers comes
    /// back to the log and to the panel, so a wrong number is reported instead
    /// of described.
    /// Measure the stack the app is running on, so the two runs can be put
    /// side by side on the page where the switch lives.
    ///
    /// One measurement is the same work every time: the ping the core's own
    /// delay test gives for the server this tunnel is on, then a fixed eight
    /// megabytes pulled through the tunnel and timed. Same server, same size,
    /// same order - which is what makes two runs a comparison rather than two
    /// numbers. The record replaces whatever that stack had, so the table is
    /// always the latest state of each stack and never a history to read
    /// through.
    pub(crate) fn measure_stack(&mut self) {
        if self.phase != Phase::Connected || self.stack_rx.is_some() {
            return;
        }
        if self.mode != Mode::Vpn {
            self.log(
                "warning: the tunnel stack only applies to VPN mode, so there is nothing to measure in Proxy mode.",
            );
            return;
        }
        if self.stat_port == 0 {
            self.log(
                "warning: the stack measurement needs the core's stats endpoint for the ping, and this core does not offer one.",
            );
            return;
        }
        let Some(srv) = self.st.current().cloned() else {
            return;
        };
        // the stack the tunnel is running, which is the only one a measurement
        // can be attributed to; guessing from the switch is what filed a run
        // under a stack that was not carrying the traffic
        let Some(stack) = self.running_stack.clone() else {
            self.log(
                "warning: the running stack is not known, so there is nothing this measurement could be filed under.",
            );
            return;
        };
        let port = self.stat_port;
        let secret = self.stat_secret.clone();
        let proxy = if self.mode == Mode::Proxy {
            Some(format!("127.0.0.1:{}", self.st.http_port))
        } else {
            None
        };
        let tag = v2rayrust::delay::tag_while_connected(self.st.selected, self.st.selected);
        let server = srv.name.clone();
        let (tx, rx) = channel();
        self.stack_rx = Some(rx);
        self.stack_busy = Some("Measuring the stack: 8 MB through the tunnel…".to_string());
        self.log(format!(
            "Measuring the {stack} stack: the ping for this server, then 8 MB through the tunnel."
        ));
        std::thread::spawn(move || {
            let ping = v2rayrust::delay::query(port, &secret, &tag, 5000).ok().map(|ms| ms as f32);
            let known = 8usize * 1024 * 1024;
            let urls = [
                format!("https://speed.cloudflare.com/__down?bytes={known}"),
                "https://cachefly.cachefly.net/10mb.test".to_string(),
            ];
            for u in &urls {
                let t0 = std::time::Instant::now();
                match net::count_download(u, proxy.as_deref(), 12 * 1024 * 1024) {
                    Ok(n) if n > 0 => {
                        let secs = t0.elapsed().as_secs_f64().max(0.001);
                        let Some(mbps) = v2rayrust::stackcmp::speed_mbps(n as u64, secs) else {
                            continue;
                        };
                        let at = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        let _ = tx.send((
                            stack.clone(),
                            v2rayrust::stackcmp::Run {
                                ping_ms: ping,
                                mbps: Some(mbps),
                                at,
                                bytes: n as u64,
                                server: server.clone(),
                            },
                        ));
                        return;
                    }
                    _ => {}
                }
            }
            let _ = tx.send((
                stack.clone(),
                v2rayrust::stackcmp::Run {
                    ping_ms: ping,
                    mbps: None,
                    at: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0),
                    bytes: 0,
                    server: server.clone(),
                },
            ));
        });
    }

    pub(crate) fn start_accounting_check(&mut self) {
        if self.phase != Phase::Connected || self.check_rx.is_some() {
            return;
        }
        if self.stat_port == 0 {
            self.log(
                "warning: the accounting check needs the core's stats endpoint, and this core does not offer one.",
            );
            self.accounting = Some(
                "The accounting check needs the core's stats endpoint, which this core does not offer."
                    .to_string(),
            );
            return;
        }
        let port = self.stat_port;
        let secret = self.stat_secret.clone();
        let proxy = if self.mode == Mode::Proxy {
            Some(format!("127.0.0.1:{}", self.st.http_port))
        } else {
            None
        };
        let traffic = self.traffic.clone();
        let (tx, rx) = channel();
        self.check_rx = Some(rx);
        self.accounting = Some("Checking: 8 MB through the tunnel…".to_string());
        self.log("Accounting check: downloading 8 MB through the tunnel.");
        std::thread::spawn(move || {
            let known = 8usize * 1024 * 1024;
            let urls = [
                format!("https://speed.cloudflare.com/__down?bytes={known}"),
                "https://cachefly.cachefly.net/10mb.test".to_string(),
            ];
            let read_totals = |p: u16, sec: &str| v2rayrust::stats::totals(p, sec).ok();
            // a settled reading before the download, so the baseline is not
            // taken in the middle of the previous interval
            std::thread::sleep(Duration::from_millis(1200));
            let before_core = read_totals(port, &secret);
            let before_app = traffic
                .lock()
                .ok()
                .map(|g| {
                    (
                        g.session_down,
                        g.session_up,
                        g.session.iter().map(|(_, _, d, _)| *d).sum::<u64>(),
                    )
                })
                .unwrap_or((0, 0, 0));
            let mut got = 0usize;
            let mut used = String::new();
            let mut err = String::new();
            for u in &urls {
                match net::count_download(u, proxy.as_deref(), 12 * 1024 * 1024) {
                    Ok(n) if n > 0 => {
                        got = n;
                        used = u.clone();
                        break;
                    }
                    Ok(_) => err = format!("{u} sent no bytes"),
                    Err(e) => err = format!("{u}: {e}"),
                }
            }
            // let the core write the last of it down and the panel take a reading
            std::thread::sleep(Duration::from_millis(2200));
            let after_core = read_totals(port, &secret);
            let after_app = traffic
                .lock()
                .ok()
                .map(|g| {
                    (
                        g.session_down,
                        g.session.iter().map(|(_, _, d, _)| *d).sum::<u64>(),
                    )
                })
                .unwrap_or((0, 0));

            let app_delta = after_app.0.saturating_sub(before_app.0);
            // the rows are session-cumulative, so what matters is how much they
            // grew while the file was downloading, never their total
            let rows_delta = after_app.1.saturating_sub(before_app.2);
            let core_delta = match (before_core, after_core) {
                (Some(b), Some(a)) => a
                    .down
                    .unwrap_or(0)
                    .saturating_sub(b.down.unwrap_or(0)),
                _ => 0,
            };
            let mb = |n: u64| format!("{:.2} MB", n as f64 / (1024.0 * 1024.0));
            let mut line = format!(
                "Check: asked {} · got {}{} · app {} · core {} · rows {}",
                mb(known as u64),
                mb(got as u64),
                if used.is_empty() {
                    format!(" (nothing downloaded: {err})")
                } else {
                    String::new()
                },
                mb(app_delta),
                mb(core_delta),
                mb(rows_delta),
            );
            let ok = got >= known * 95 / 100
                && core_delta >= (got as u64) * 90 / 100
                && app_delta >= core_delta * 90 / 100
                && rows_delta >= core_delta * 85 / 100;
            if ok {
                line.push_str(" - PASS");
            } else if got < known * 95 / 100 {
                line.push_str(" - FAIL: the download itself came up short, so nothing can be compared");
            } else if core_delta < (got as u64) * 90 / 100 {
                line.push_str(" - FAIL: the core counted less than the bytes that arrived");
            } else if app_delta < core_delta * 90 / 100 {
                line.push_str(" - FAIL: the app's session number is behind the core's counters");
            } else {
                line.push_str(" - FAIL: the per-program rows do not add up to the core's total");
            }
            let _ = tx.send(line);
        });
    }

    /// The one exit path. Everything here is either instant or handed to a
    /// detached process, and a watchdog ends the process within about a second
    /// even if a thread or a network call is stuck, so nothing is ever left for
    /// the user to kill in Task Manager.
    pub(crate) fn hard_quit(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.stop_traffic();
        // where the window was, before anything is torn down, and anything a
        // deferred save was still holding
        if self.save_due.take().is_some() || self.win_last.is_some() {
            if let Some(w) = self.win_last {
                self.st.window = Some(w);
            }
            self.save();
        }
        // armed before anything else can block: whatever happens below, the
        // process is gone in two seconds
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(2000));
            std::process::exit(0);
        });
        // the icon goes first: nothing may be left in the notification area
        if let Some(mut t) = self.tray.take() {
            t.remove();
        }
        // kill the core and do not wait for it: a stuck child must not hold us
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
        }
        // the system proxy comes back now (registry writes only: no network,
        // no waiting)
        if let Some(b) = self.proxy_backup.take() {
            let _ = sysproxy::restore(&b);
        }
        // routes and DNS are undone by a detached process that outlives us
        self.cleanup_tunnel();
        let _ = std::fs::remove_file(store::data_dir().join("tunnel-active"));
        self.disarm_kill_switch();
        self.phase = Phase::Idle;
        self.deadline = None;
        self.torn_down = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        // a hidden window can sit in an idle event loop, so poke it: the close
        // above must be acted on now, not at the next unrelated event
        ctx.request_repaint();
        // teardown finished: this line is what tells a clean exit from a crash
        crash::note_clean_exit();
    }

    pub(crate) fn tick(&mut self) {
        if let Some(rx) = &self.rx_probe {
            if let Ok(res) = rx.try_recv() {
                self.rx_probe = None;
                match res {
                    Ok(ms) => self.log(format!(
                        "DNS probe: {} resolved through the tunnel in {} ms.",
                        v2rayrust::probe::PROBE_HOST,
                        ms
                    )),
                    Err(e) => self.log(format!(
                        "warning: the DNS probe could not resolve {} - {e}. The tunnel is up but names may not resolve; try another resolver in Settings.",
                        v2rayrust::probe::PROBE_HOST
                    )),
                }
            }
        }
        // the address this machine has with no tunnel up, learned while idle
        if self.phase == Phase::Idle {
            self.start_real_ip_lookup();
        }
        if let Some(rx) = &self.rx_real {
            if let Ok(res) = rx.try_recv() {
                self.rx_real = None;
                if let Ok(ip) = res {
                    self.real_ip = Some(ip);
                }
            }
        }
        // the exit address is read after the tunnel has had a moment to take
        // the machine's traffic, and re-read if the first answer was not taken
        // through it
        if self.phase == Phase::Connected && self.rx_ip.is_none() {
            if let Some(due) = self.ip_due {
                if Instant::now() >= due {
                    if self.ip_tries < 3 {
                        self.ip_tries += 1;
                        self.ip_due = Some(Instant::now() + Duration::from_secs(5));
                        self.ip_fetch();
                    } else {
                        self.ip_due = None;
                    }
                }
                if let Some(ctx) = &self.ctx {
                    ctx.request_repaint_after(Duration::from_millis(400));
                }
            }
        }
        // the ping button's answer clears itself: a number after three seconds,
        // a timeout or an error after six, so it can be read before it goes
        if let Some(t) = self.ping_at {
            // a failure stays longer than a number: it is the one that has to be
            // read, and the reason is in the hover text
            let failed = self
                .st
                .current()
                .and_then(|s| self.lat.get(&s.key()).cloned())
                .map(|r| r.is_err())
                .unwrap_or(false);
            let hold = if failed { 6 } else { 3 };
            if t.elapsed() >= Duration::from_secs(hold) {
                self.ping_at = None;
            } else if let Some(ctx) = &self.ctx {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        if let Some(rx) = &self.rx_ip {
            if let Ok(res) = rx.try_recv() {
                self.rx_ip = None;
                match res {
                    Ok((ip, _country, _cc)) if Some(&ip) == self.real_ip.as_ref() => {
                        // the answer is this machine's own address, so this
                        // reading did not go through the tunnel: it is not the
                        // exit and it is never shown as one
                        self.log(format!(
                            "The address reading came back as this machine's own address ({ip}), so it did not go through the tunnel. Retrying."
                        ));
                        self.pub_ip = None;
                        self.ip_note = Some(
                            "the reading came back as this machine's own address, so it did not go through the tunnel"
                                .into(),
                        );
                        if SHOW_NO_TRAFFIC && self.ip_tries >= 3 {
                            self.ip_due = None;
                        }
                    }
                    Ok((ip, country, cc)) => {
                        let where_ = if country.is_empty() {
                            String::new()
                        } else {
                            format!(" ({country})")
                        };
                        // an IPv6 answer is the server's own address, not this
                        // machine's, so it is labelled instead of looking like
                        // the IPv6 block failed
                        let v6 = if ip.contains(':') {
                            " - that is the server's own IPv6 address, not this machine's; the IPv6 switch covers this machine's traffic"
                        } else {
                            ""
                        };
                        self.log(format!("Public address through the tunnel: {ip}{where_}{v6}"));
                        self.pub_ip = Some((ip, country, cc));
                        self.ip_note = None;
                        self.ip_due = None;
                        self.tunnel_bad = None;
                    }
                    Err(e) => {
                        self.log(format!(
                            "warning: could not read the public address through the tunnel - {e}"
                        ));
                        self.ip_note = Some(e.clone());
                        // every request through the tunnel failing is the whole
                        // session failing, not a missing readout
                        if self.ip_tries >= 3 {
                            self.tunnel_bad = Some(e.clone());
                            self.log(format!(
                                "warning: the tunnel is up but no request has got through it - {e}"
                            ));
                        }
                    }
                }
            }
        }
        // the timer starts on a confirmed tunnel, not on the button press
        if self.phase == Phase::Connected && self.session_start.is_none() {
            self.session_start = Some(Instant::now());
            self.log("Tunnel confirmed. Session timer started.");
            self.start_ip_lookup();
        }
        if self.phase != Phase::Connected {
            self.session_start = None;
            // an address from a past session must never look current
            self.pub_ip = None;
            self.ip_note = None;
            self.rx_ip = None;
        }
        if self.last_poll.elapsed() >= Duration::from_millis(1000) {
            self.last_poll = Instant::now();
            // what the core carried is the truth for this session; the adapter
            // counters are only used when the core does not report totals
            let from_core = self.traffic.lock().ok().and_then(|g| {
                if g.seen {
                    g.tot_down.zip(g.tot_up)
                } else {
                    None
                }
            });
            match from_core.or_else(|| v2rayrust::usage::read_tunnel(vpn::TUN_NAME)) {
                Some((i, o)) => {
                    if let Some((pi, po)) = self.last_counters {
                        if i >= pi {
                            self.usage_in += i - pi;
                        }
                        if o >= po {
                            self.usage_out += o - po;
                        }
                    }
                    self.last_counters = Some((i, o));
                }
                None => self.last_counters = None,
            }
        }
        let mut done = Vec::new();
        if let Some(rx) = &self.rx_ping {
            while let Ok(v) = rx.try_recv() {
                done.push(v);
            }
        }
        for (idx, res) in done {
            if let Some(srv) = self.st.servers.get(idx) {
                self.lat.insert(srv.key(), res);
            }
            self.ping_left = self.ping_left.saturating_sub(1);
        }
        // Our own leftovers from a run that died: reported only if something
        // was actually cleaned, and only once.
        if let Some(rx) = &self.rx_cleanup {
            if let Ok(done) = rx.try_recv() {
                self.rx_cleanup = None;
                if let Some(line) = done.line() {
                    self.log(line);
                }
            }
        }
        // A pass is bounded, in the window and in this loop. The core answers a
        // dead server at the timeout it was asked for, but a name that has to
        // resolve, or an API that stops answering, must not leave the list
        // waiting with no end: at the limit the rows still pending say so.
        if self.rx_ping.is_some() {
            let cap = self.ping_cap.unwrap_or(PING_CAP);
            let waited = self.ping_since.map(|t| t.elapsed()).unwrap_or_default();
            if waited >= cap {
                let keys = self.ping_keys.clone();
                for k in keys {
                    self.lat.entry(k).or_insert_with(|| {
                        Err(format!("no answer inside {} s", cap.as_secs()))
                    });
                }
                self.log(format!(
                    "The delay test ran past {} s, so the rows still waiting were marked failed.",
                    cap.as_secs()
                ));
                self.ping_left = 0;
            }
            // numbers have to land while the pass runs, not when it ends
            if let Some(c) = &self.ctx {
                c.request_repaint_after(Duration::from_millis(100));
            }
        }
        // A pass that just finished starts the hold. The `rx_ping.is_some()` is
        // the whole point: without it this ran on every tick, because `ping_left`
        // is 0 whenever nothing is running, so the timestamp was refreshed four
        // times a second and the answer never cleared - the mark stayed open and
        // the pill beside it stayed pushed out of place.
        if v2rayrust::snapkeep::hold_started(self.rx_ping.is_some(), self.ping_left) {
            self.rx_ping = None;
            self.ping_since = None;
            self.ping_at = Some(Instant::now());
            // The pass is over. Sorting by ping is already live: in that order
            // the list re-sorted itself as the numbers landed. In any other
            // order nothing moved under his cursor, and it stays that way -
            // the page offers the switch instead, or makes it if he asked for
            // that in Settings. Never while he is dragging a row.
            use v2rayrust::design::servers::{after_ping_pass, AfterPing};
            match after_ping_pass(self.sort_by, self.st.auto_sort_ping, self.drag_srv.is_some()) {
                AfterPing::Nothing => {}
                AfterPing::Offer => self.ping_offer = true,
                AfterPing::Switch => {
                    self.sort_by = v2rayrust::design::servers::SortBy::Latency;
                    self.st.list_sort =
                        v2rayrust::design::servers::sort_key(self.sort_by).to_string();
                    self.ping_offer = false;
                    self.save_due = Some(Instant::now());
                }
            }
        }
        if self.phase == Phase::Connected && !self.probed && self.rx_probe.is_none() {
            self.probed = true;
            let mode = self.mode;
            let socks = self.st.socks_port;
            let (tx, rx) = channel();
            self.rx_probe = Some(rx);
            std::thread::spawn(move || {
                let r = match mode {
                    Mode::Vpn => v2rayrust::probe::via_system(v2rayrust::probe::PROBE_HOST),
                    Mode::Proxy => v2rayrust::probe::via_socks(socks, v2rayrust::probe::PROBE_HOST),
                };
                let _ = tx.send(r);
            });
        }
        if let Some(rx) = &self.rx_sub {
            if let Ok(res) = rx.try_recv() {
                self.rx_sub = None;
                self.busy = None;
                let url = self.sub_pending.take().unwrap_or_default();
                match res {
                    Ok(f) => {
                        let first = self.st.subs.iter().all(|s| s.url != f.url);
                        self.apply_sub_fetch(f);
                        if first {
                            self.dialog = Dialog::None;
                        }
                    }
                    Err(e) => {
                        // the address itself never goes in the log: its path is
                        // the credential, and the log is sent to people
                        self.log(format!(
                            "warning: {} could not be read: {e}",
                            v2rayrust::subprofile::mask_url(&url)
                        ));
                        if let Some(s) = self.st.subs.iter_mut().find(|s| s.url == url) {
                            s.last_error = Some(e.clone());
                            self.save();
                        }
                        self.dialog_error = Some(e);
                    }
                }
            }
        }
        // The subscriptions look after themselves: a local look every minute,
        // and a fetch only for a subscription whose interval has passed. Off
        // when the switch is off, and then the only fetch is the button.
        // While the kill switch is in force, a fetch would be an error every
        // cycle: the filters only permit the tunnel's own server. It is skipped
        // with one line rather than logged as a failure.
        let ks_armed = v2rayrust::killswitch::is_armed();
        if ks_armed && self.st.auto_update_subs && !self.ks_skip_logged {
            self.ks_skip_logged = true;
            self.log(
                "Subscription updates are paused while the kill switch is in force: its filters only let the tunnel's own server through, so a fetch would fail every cycle.",
            );
        } else if !ks_armed {
            self.ks_skip_logged = false;
        }
        if self.st.auto_update_subs && self.rx_sub.is_none() && !ks_armed {
            let now = Instant::now();
            if self.next_sub_check.map(|t| now >= t).unwrap_or(true) {
                self.next_sub_check = Some(now + Duration::from_secs(60));
                let now_unix = unix_now();
                let today = now_unix.div_euclid(86_400);
                let mut due: Option<String> = None;
                let mut warn: Option<String> = None;
                for s in self.st.subs.iter_mut() {
                    let p = s.profile();
                    let low = v2rayrust::subprofile::low_quota(&p)
                        || v2rayrust::subprofile::expiring_soon(&p, now_unix);
                    if low && s.warned_day != today {
                        s.warned_day = today;
                        let summary = v2rayrust::subprofile::quota_summary(&p);
                        warn = Some(format!("{}: {summary}", s.name));
                    }
                    let stale = s
                        .last_update
                        .map(|t| now_unix - t >= (s.update_hours.max(1) as i64) * 3600)
                        .unwrap_or(true);
                    if stale && due.is_none() {
                        due = Some(s.url.clone());
                    }
                }
                if let Some(w) = warn {
                    self.log(format!("warning: the subscription is running out - {w}"));
                    self.save();
                }
                if let Some(url) = due {
                    self.start_sub_fetch(url);
                }
            }
        }
        // the tunnel going down takes the button, and its answer, with it
        if self.phase != Phase::Connected {
            self.ping_at = None;
            self.tunnel_bad = None;
        }
        if let Some(rx) = &self.check_rx {
            if let Ok(line) = rx.try_recv() {
                self.check_rx = None;
                self.log(line.clone());
                self.accounting = Some(line);
            }
        }
        if let Some(rx) = &self.core_update_rx {
            // drain what has arrived: the byte count comes often, the answer
            // once, and the answer has to win even if it is behind a count
            let mut done: Option<Result<(PathBuf, String), String>> = None;
            let mut bytes: Option<(u64, u64)> = None;
            while let Ok(m) = rx.try_recv() {
                match m {
                    CoreUpdate::Bytes(got, total) => bytes = Some((got, total)),
                    CoreUpdate::Done(res) => {
                        done = Some(res);
                        break;
                    }
                }
            }
            if let Some((got, total)) = bytes {
                self.core_dl = Some((got, total));
            }
            if let Some(res) = done {
                self.core_update_rx = None;
                self.core_dl = None;
                match res {
                    Ok((new, version)) => self.install_core(new, version),
                    Err(e) => {
                        self.log(format!("warning: {e}"));
                        self.core_update = Some(e);
                    }
                }
            }
        }
        if let Some(rx) = &self.stack_rx {
            if let Ok((stack, run)) = rx.try_recv() {
                self.stack_rx = None;
                self.stack_busy = None;
                let ping = v2rayrust::stackcmp::ping_text(run.ping_ms);
                let speed = v2rayrust::stackcmp::speed_text(run.mbps);
                self.st.stack_runs.record(&stack, run);
                self.save();
                self.log(format!(
                    "Measured the {stack} stack on {}: ping {ping}, download {speed}.",
                    self.st.current().map(|s| s.name.clone()).unwrap_or_default()
                ));
            }
        }
        if let Some(rx) = &self.rx_lat {
            if let Ok(res) = rx.try_recv() {
                self.rx_lat = None;
                self.latency = Some(res);
            }
        }
        if let Some(rx) = &self.rx_update {
            if let Ok(res) = rx.try_recv() {
                self.rx_update = None;
                self.notice = Some(match res {
                    Ok(body) => match v2rayrust::update::parse_latest(&body) {
                        Some(latest) => v2rayrust::update::sentence(
                            self.core_version
                                .as_deref()
                                .and_then(v2rayrust::update::version_of)
                                .as_deref(),
                            &latest,
                        ),
                        None => "The update check could not read the answer the project sent."
                            .to_string(),
                    },
                    Err(e) => format!("The update check could not run: {e}"),
                });
            }
        }
        let mut ruleset: Option<Result<Vec<(String, String)>, String>> = None;
        if let Some(rx) = &self.rx_ruleset {
            if let Ok(res) = rx.try_recv() {
                ruleset = Some(res);
            }
        }
        if let Some(res) = ruleset {
            self.rx_ruleset = None;
            self.ruleset_msg = Some(match res {
                Ok(headers) => {
                    let key = v2rayrust::update::ruleset_key(&headers);
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let prev = self.st.ruleset_seen.clone();
                    let line = v2rayrust::update::ruleset_sentence(
                        prev.as_ref().map(|(k, at)| (k.as_str(), *at)),
                        key.as_deref(),
                        now,
                    );
                    // only a version that really moved is stored: storing the
                    // time of every look would walk "unchanged since" forward
                    // with the calendar until it named today every time
                    if let Some((k, at)) = v2rayrust::update::ruleset_seen_after(
                        prev.as_ref().map(|(k, at)| (k.as_str(), *at)),
                        key.as_deref(),
                        now,
                    ) {
                        self.st.ruleset_seen = Some((k, at));
                        self.save();
                    }
                    line
                }
                Err(e) => v2rayrust::lang::trf("The rule set check could not run: {}", &[&e]),
            });
        }
        if let Some(rx) = &self.rx_core_version {
            if let Ok(v) = rx.try_recv() {
                self.rx_core_version = None;
                match v {
                    Some(v) => {
                        self.core_version = Some(v.clone());
                        core_proc::push(&self.logs, format!("Core: sing-box.exe ({v})"));
                    }
                    None => {
                        let n = "sing-box.exe is here but did not answer when asked for its \
                                 version. Antivirus is the usual cause: allow the file in Windows \
                                 Security, then reopen the app."
                            .to_string();
                        core_proc::push(&self.logs, format!("warning: {n}"));
                        if self.notice.is_none() {
                            self.notice = Some(n);
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.resolver_rx {
            if let Ok(res) = rx.try_recv() {
                self.resolver_rx = None;
                self.resolver_answers = Some(res);
            }
        }
        // A front that answers something other than 101 refuses every
        // connection, and a browser asks for many at once: the log fills with
        // the same line. The counting and the one report per run live in
        // probe::Refusals, where they are tested; this only says the sentence.
        let now = Instant::now();
        let burst = match self.logs.lock() {
            Ok(g) => self.refusals.scan(&g, now),
            Err(_) => None,
        };
        if let Some((count, code)) = burst {
            self.log(v2rayrust::probe::burst_line(
                count,
                &code.unwrap_or_else(|| "?".to_string()),
            ));
            self.probe_hold = Some(now + v2rayrust::probe::BURST_PROBE_HOLD);
        }
        // A handshake the front refused is not fatal, and the core's line
        // carries only the code. One probe turns it into the address the
        // request was sent to and the server that answered it, and the rate
        // limit keeps a burst of failed handshakes to one check.
        let held = self.probe_hold.map(|t| Instant::now() < t).unwrap_or(false);
        if !held
            && self
                .handshake_probe_at
                .map_or(true, |t| t.elapsed() > Duration::from_secs(15))
        {
            // Only a failure that arrived after the last check counts. The
            // refusal stays in the log for the rest of the session, and reading
            // it again would send a probe every fifteen seconds for as long as
            // the window is open: one extra handshake to the server, over and
            // over, for a fault that may have happened once.
            let from = self.attempt_from.max(self.handshake_probe_len);
            let refused = self.logs.lock().ok().and_then(|g| {
                g.iter()
                    .skip(from.min(g.len()))
                    .rev()
                    .find(|l| {
                        l.contains("unexpected HTTP response status")
                            || l.contains("websocket: bad handshake")
                    })
                    .cloned()
            });
            if refused.is_some() {
                self.start_handshake_probe();
            }
        }

        match self.phase {
            Phase::Connecting => {
                let fatal = self.logs.lock().ok().and_then(|g| {
                    // only the lines this attempt wrote: the previous attempt's
                    // text must not be carried into this error
                    g.iter()
                        .skip(self.attempt_from.min(g.len()))
                        .rev()
                        .find(|l| l.contains("FATAL") || l.contains("Failed to start"))
                        .cloned()
                });
                if let Some(f) = fatal {
                    self.config_error = v2rayrust::diag::config_refused(&f);
                    // a leftover adapter is not a transient failure either: the
                    // same start fails the same way until it is gone
                    if let Some(plain) = diag::tun_blocked(&f) {
                        self.config_error = true;
                        self.tun_stuck = true;
                        self.last_error = Some(plain.clone());
                        self.log(format!("error: {plain}"));
                    }
                    if v2rayrust::vpn::stats_refused(&f) {
                        // the same refusal at runtime: remember it so the retry
                        // never builds the section again
                        self.st.stats_off = true;
                        self.save();
                        self.log("warning: the core refused the stats endpoint, so per-app traffic is off. Reconnecting without it.");
                    }
                    self.rollback(format!("the core could not start: {f}"));
                } else {
                    let ready = match self.mode {
                        // At the default level the core does not write its
                        // "tun started" line, so the adapter itself is the
                        // signal: it exists exactly when the tunnel does. The
                        // log line still counts when detailed logging is on.
                        Mode::Vpn => {
                            // The tunnel is carrying traffic when Windows would
                            // send an unrouted packet into it: the default route
                            // belongs to the tunnel adapter. That is later and
                            // stronger than the adapter merely existing, which is
                            // true before any route is installed, and true for a
                            // leftover adapter from an earlier run. The core's own
                            // line is accepted too, when detailed logging has it
                            // switched on, and if the route table still does not
                            // name the tunnel after eight seconds the connection is
                            // reported as up with a warning rather than left
                            // waiting forever.
                            let owns = v2rayrust::usage::tunnel_owns_default_route(
                                v2rayrust::vpn::TUN_NAME,
                            );
                            let by_log = self
                                .logs
                                .lock()
                                .map(|g| {
                                    g.iter().any(|l| {
                                        l.contains("inbound/tun") && l.contains("started")
                                    })
                                })
                                .unwrap_or(false);
                            if owns || by_log {
                                true
                            } else if v2rayrust::usage::read_tunnel(v2rayrust::vpn::TUN_NAME)
                                .is_some()
                                && self
                                    .deadline
                                    .map(|d| Instant::now() + Duration::from_secs(8) > d)
                                    .unwrap_or(false)
                            {
                                if !self.route_warned {
                                    self.route_warned = true;
                                    self.log(
                                        "warning: the tunnel adapter is up but the default route does not point at it yet. Reporting the connection as up; if pages do not load, disconnect and reconnect.",
                                    );
                                }
                                true
                            } else {
                                false
                            }
                        }
                        Mode::Proxy => core_proc::port_open(self.st.socks_port),
                    };
                    if ready {
                        self.phase = Phase::Connected;
                        self.deadline = None;
                        self.attempts = 0;
                        // When this server last carried a connection, for the
                        // list's "last used" order. The key is the server's own,
                        // so a subscription refresh that replaces the record
                        // keeps the date.
                        let used = self.st.current().map(|s| s.key());
                        if let Some(k) = used {
                            self.st.note_connected(&k, store::now_secs());
                            // Not saved here. A full save clones the state and
                            // re-seals every server's credentials, and this is
                            // the one frame he is watching for the word
                            // "connected": a stall now would be the hitch he
                            // remembers. It is written on a later frame.
                            self.save_due = Some(std::time::Instant::now());
                        }
                        // a replaced core that has just carried a connection is
                        // no longer on trial: the one it replaced is dropped
                        if let Some(c) = self.core_path.clone() {
                            if v2rayrust::coreinstall::kept_exists(&c)
                                && v2rayrust::coreinstall::commit(&c)
                            {
                                self.log(
                                    "The new core connected, so the copy it replaced (sing-box.exe.old) was removed.",
                                );
                            }
                        }
                        // This config connected. The next launch that builds the
                        // same text for the same core does not run the check
                        // again: the question has one answer and this was it.
                        if let Some(k) = self.check_ok_key.take() {
                            v2rayrust::checkcache::remember(
                                &v2rayrust::checkcache::path(),
                                &k,
                            );
                        }
                        if let Some((p, sec)) = self.stats_pending.take() {
                            self.verify_stats(p, sec.clone());
                            self.start_traffic(p, sec);
                        }
                        match self.mode {
                            Mode::Vpn => {
                                self.log("Connected. All traffic is going through the server.");
                            }
                            Mode::Proxy => {
                                if self.st.set_system_proxy {
                                    let hp = format!("127.0.0.1:{}", self.st.http_port);
                                    match sysproxy::enable(&hp) {
                                        Ok(b) => {
                                            self.proxy_backup = Some(b);
                                            self.log(format!("Windows system proxy set to {hp}"));
                                        }
                                        Err(e) => self.log(format!("warning: {e}")),
                                    }
                                }
                                self.log("Connected.");
                            }
                        }
                    } else if let Some(d) = self.deadline {
                        if Instant::now() > d {
                            self.rollback(format!("{} mode did not come up within 30 seconds", self.mode.label()));
                        }
                    }
                }
            }
            Phase::Connected => {
                let exited = match self.child.as_mut() {
                    Some(c) => matches!(c.try_wait(), Ok(Some(_))),
                    None => true,
                };
                if exited {
                    self.rollback("the core stopped unexpectedly".into());
                }
            }
            Phase::Idle => {}
        }

        if let Some(at) = self.reconnect_at {
            if Instant::now() >= at && self.phase == Phase::Idle {
                self.reconnect_at = None;
                self.connect();
            }
        }
    }

    pub(crate) fn restore_network(&mut self) {
        self.attempts = 0;
        self.reconnect_at = None;
        self.disconnect(true);
        match netfix::restore_network(vpn::TUN_NAME) {
            Ok(_) => {
                self.log("Network settings restored.");
                if netfix::has_default_route() {
                    self.log("Default route is back.");
                } else {
                    self.log("warning: no default route yet. Restart the PC if the internet is still down.");
                }
                self.last_error = None;
                self.page = Page::Log;
            }
            Err(e) => {
                self.log(format!("warning: {e}"));
                self.page = Page::Log;
            }
        }
    }

}

/// One core holding every server as an outbound, timed one by one, then killed.
/// Nothing outlives the measurement: no port is left open and no process is
/// left running, whatever happens in between.
#[cfg(windows)]
pub(crate) fn run_delay_core(
    core: &std::path::Path,
    servers: &[v2rayrust::link::Server],
    rows: &[usize],
    tx: Sender<(usize, Result<v2rayrust::delay::Delay, String>)>,
) {
    let port = free_loopback_port();
    let secret = session_secret();
    let (cfg, included) = v2rayrust::delay::build(servers, port, &secret);
    let path = store::data_dir().join("delay-test.json");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body = serde_json::to_string(&cfg).unwrap_or_default();
    if std::fs::write(&path, body).is_err() {
        for i in rows {
            let _ = tx.send((*i, Err("could not write the test config".into())));
        }
        return;
    }
    let logs = core_proc::new_logs();
    let mut child = match core_proc::start(core, &path, logs.clone(), false) {
        Ok(c) => c,
        Err(e) => {
            for i in rows {
                let _ = tx.send((*i, Err(e.clone())));
            }
            let _ = std::fs::remove_file(&path);
            return;
        }
    };
    let mut up = false;
    for _ in 0..60 {
        if v2rayrust::delay::api_ready(port, &secret) {
            up = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
    }
    if !up {
        let why = logs
            .lock()
            .ok()
            .and_then(|g| g.back().cloned())
            .unwrap_or_else(|| "it did not answer".to_string());
        for i in rows {
            let _ = tx.send((*i, Err(format!("the core could not start the test: {why}"))));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(&path);
        return;
    }
    // Each server is asked on its own connection, sixteen at a time and the next
    // one as soon as a slot frees: a dead server costs the core's full dial
    // timeout, and one after another that would be five seconds per dead server,
    // while forty started at once is forty handshakes from his own address in
    // the same second - which is how a subscription starts resetting him.
    let mut threads: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut next = 0usize;
    while next < rows.len() || !threads.is_empty() {
        while threads.len() < v2rayrust::delay::PING_IN_FLIGHT && next < rows.len() {
            let i = rows[next];
            next += 1;
            let tx = tx.clone();
            let secret = secret.clone();
            let built = included.contains(&i);
            let target = format!("{}:{}", servers[i].address, servers[i].port);
            threads.push(std::thread::spawn(move || {
                let r = if !built {
                    Err("these settings cannot be built into a connection".to_string())
                } else {
                    v2rayrust::delay::query(
                        port,
                        &secret,
                        &v2rayrust::delay::tag(i),
                        v2rayrust::delay::TEST_TIMEOUT_MS,
                    )
                    .map(|ms| v2rayrust::delay::Delay { ms, target })
                };
                let _ = tx.send((i, r));
            }));
        }
        if !threads.is_empty() {
            let t = threads.remove(0);
            let _ = t.join();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&path);
}

/// A loopback port for the core's stats endpoint.
///
/// Windows keeps ranges of ports back for Hyper-V and WinNAT, and a bind inside
/// one of those fails with access denied: the core then has no API, our poll
/// finds nothing listening, and the per-app panel stays empty with no useful
/// error anywhere. So the port is looked for in the middle of the range first,
/// where those reservations are rare, and the kernel's own choice is only the
/// fallback.
pub(crate) fn free_loopback_port() -> u16 {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32);
    for _ in 0..24 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let port = 20000 + (seed >> 33) as u16 % 25000;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(47312)
}

/// A secret for this session only: it lives in memory, is never written to the
/// log, and only ever guards a loopback port.
pub(crate) fn session_secret() -> String {
    // The system's own generator, not the clock: this value is the only thing
    // between a local program and the core's control API, and a xorshift over
    // the time and the process id is guessable by anything that can read those
    // two numbers, which is everything on the machine.
    let mut bytes = [0u8; 16];
    if v2rayrust::secret::random_bytes(&mut bytes) {
        let mut out = String::with_capacity(32);
        for b in bytes {
            out.push_str(&format!("{b:02x}"));
        }
        return out;
    }
    // The generator refused. That should not happen, and a secret that is
    // weaker than it looks is worse than one that says so in the log: the
    // fallback is still mixed, and the caller sees the note.
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut x = n ^ ((std::process::id() as u128) << 64) ^ 0x9E37_79B9_7F4A_7C15;
    let mut out = String::new();
    for _ in 0..4 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push_str(&format!("{:08x}", (x & 0xffff_ffff) as u32));
    }
    out
}

/// The command line is one switch: `--selftest` runs the app's own check-up,
/// headless, and writes a report the user can send. Everything else opens the
/// window.
/// Ask Windows for per-monitor-v2 DPI awareness before anything can create a
/// window. The manifest asks for the same thing; this is the belt to that
/// braces, and the answer is logged so a soft window is diagnosable instead of
/// guessed at.
pub(crate) fn become_dpi_aware() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        unsafe {
            if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 {
                return "per-monitor-v2".to_string();
            }
        }
        return "not granted (the manifest may already have set it)".to_string();
    }
    #[cfg(not(windows))]
    {
        "not windows".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    pub(crate) fn the_stats_port_comes_from_the_middle_of_the_range() {
        // Windows reserves blocks of ports for Hyper-V and WinNAT, and a bind
        // inside one of those is denied. The middle of the range is where those
        // reservations are rare, so that is where the port is looked for.
        for _ in 0..5 {
            let p = free_loopback_port();
            assert!((20000..45000).contains(&p), "{p}");
        }
    }

}

/// How long to wait before retrying a dropped or refused connection, by attempt.
///
/// The first retry is quick, because most drops are a hiccup. The second and
/// third are not: a server whose front resets the handshake answers the same way
/// to a retry a second later, and a client that keeps knocking turns one refusal
/// into a burst that looks exactly like something worth rate limiting. Five
/// seconds, then thirty, then two minutes, and a confirmed tunnel resets the
/// count.
pub fn retry_wait(attempt: u32) -> Duration {
    match attempt {
        0 | 1 => Duration::from_secs(5),
        2 => Duration::from_secs(30),
        _ => Duration::from_secs(120),
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    #[test]
    fn a_retry_backs_off_and_stops_at_two_minutes() {
        assert_eq!(retry_wait(1), Duration::from_secs(5));
        assert_eq!(retry_wait(2), Duration::from_secs(30));
        assert_eq!(retry_wait(3), Duration::from_secs(120));
        assert_eq!(retry_wait(9), Duration::from_secs(120));
        // never zero, and never shorter as it goes on
        let mut last = Duration::ZERO;
        for a in 1..=10 {
            let w = retry_wait(a);
            assert!(w >= last);
            last = w;
        }
    }
}
