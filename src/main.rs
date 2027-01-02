#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod selftest;
mod session;
mod tray;
mod ui;

pub(crate) use ui::ChipTone;

/// The window's word for an English string, in the language the window is in.
pub(crate) use v2rayrust::lang::tr as t;
/// One text size in the step the window is drawing at. Every size in the window
/// goes through it, so the size setting moves all of them and no page keeps a
/// size of its own.
pub(crate) use v2rayrust::fonts::px;
mod win;

use eframe::egui;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use v2rayrust::core_proc::Logs;
use v2rayrust::crash;
use v2rayrust::link::Server;
use v2rayrust::instance;
use v2rayrust::store::{self, AppState};
use v2rayrust::sysproxy::ProxyBackup;
use v2rayrust::theme::Pal;
use v2rayrust::vpn::Mode;

use crate::session::{become_dpi_aware, CoreUpdate};
use crate::ui::{app_icon, window_from_state, Page, Period, SubFetch};

// Every icon is a glyph from a 5 KB subset of the Lucide font embedded in the
// binary. Nothing comes from a system font, so no icon can render as a box.
const I_SHARE: &str = "\u{e156}";
const I_PENCIL: &str = "\u{e1f9}";
const I_TRASH: &str = "\u{e18d}";
const I_SUN: &str = "\u{e178}";
const I_MOON: &str = "\u{e11e}";
const I_SHIELD: &str = "\u{e1ff}";

// Rail glyphs from a 1.8 KB subset of the Nerd Fonts symbol font. Filled and
// terminal-flavoured, which is the look he asked for. The small card actions
// stay on Lucide on purpose: a trash can and a shield have to be unmistakable.
const NF_SERVER: &str = "\u{f233}";
const NF_TERMINAL: &str = "\u{f120}";
const NF_GEAR: &str = "\u{f013}";
const NF_CHART: &str = "\u{f080}";
const NF_GLOBE: &str = "\u{f0ac}";

/// a gauge: the ping test button's mark

/// nf-fa-app_store: 348 bytes copied from the Nerd Fonts symbol set into
/// assets/nf.ttf. Bundling the whole symbol font would have cost 2.5 MB.
const NF_APPS: &str = "\u{f0bd}";

/// The "connected but nothing is getting through" state, held until he decides.
const SHOW_NO_TRAFFIC: bool = false;

/// How long one pass of the delay test may take, start to finish. Past this the
/// rows still waiting are marked failed: the list never sits pending with no end.
const PING_CAP: Duration = Duration::from_secs(12);

/// One definition, in the design layer: the matrix reads what the window draws.
pub(crate) use v2rayrust::design::state::Phase;

/// The dialog that is open, if one is. One at a time, and every one of them is
/// closed by the same Esc.
#[derive(Clone, PartialEq)]
enum Dialog {
    None,
    Add,
    Sub,
    Edit,
    Delete,
    DeleteMany,
    Share,
    /// Turning the certificate check off is a decision about one server, and
    /// this is where it is made.
    Insecure,
}

struct App {
    /// Frames drawn since the last report, and when that report started. The
    /// only honest way to answer "is this window drawing while nothing moves":
    /// count them and write the number where the user can read it.
    frames_drawn: u32,
    /// How many times `App::update` ran since the last report. Frames drawn
    /// cannot tell "our frame body is running flat out and the paint is skipped"
    /// from "the loop is spinning and never reaches the body": this number does,
    /// and the difference decides which fix is the real one.
    updates: u64,
    /// Each named thread's CPU seconds as of the last report, for the delta.
    cpu_prev: Vec<(&'static str, f64)>,
    /// This process's (kernel, user) seconds as of the last report.
    proc_prev: Option<(f64, f64)>,
    frames_since: Instant,
    st: AppState,
    mode: Mode,
    elevated: bool,
    core_path: Option<PathBuf>,
    core_version: Option<String>,
    state: v2rayrust::session_state::SessionState,
    child: Option<Child>,
    logs: Logs,
    proxy_backup: Option<ProxyBackup>,
    auto_reconnect: bool,
    /// the filters the kill switch put in the firewall, from the arming plan
    ks_filters: usize,
    /// the switch is armed for this session but at one layer only: the server's
    /// address could not be resolved before connecting, so nothing at the
    /// packet layer can permit the core's own dial and the connections that
    /// were already open are not held back. He chose fail-closed, so a session
    /// covered this way is a smaller promise than the page makes and the
    /// window says so rather than leaving it in the log.
    ks_reduced: bool,
    last_error: Option<String>,
    /// the failure was the core refusing the config, not the network: retrying
    /// the same config would fail the same way, so it stops and offers a retry
    config_error: bool,
    /// a tunnel adapter is still on the machine that this process could not
    /// remove: the fix needs elevation, so the window offers to do that
    tun_stuck: bool,
    /// how many log lines were already there when this attempt started, so a
    /// failure reports only this attempt's text
    attempt_from: usize,
    dialog: Dialog,
    add_text: String,
    sub_url: String,
    /// the url of the fetch in flight, so a failure can be filed against the
    /// subscription it belongs to
    sub_pending: Option<String>,
    /// when the next look at the subscriptions happens. A look is local; a
    /// fetch only happens when one is due.
    next_sub_check: Option<Instant>,
    /// program icons, read from the executable once per path and then held as
    /// pictures: nothing here is read twice, and nothing is read per frame
    icons: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// program name to the executable it runs from, from the per-app sampler,
    /// so a row can find its icon without another process query
    name_paths: std::collections::HashMap<String, String>,
    /// the share link on screen as a QR code, and the picture of it
    qr_open: bool,
    qr_tex: Option<egui::TextureHandle>,
    dialog_error: Option<String>,
    busy: Option<&'static str>,
    rx_sub: Option<Receiver<Result<SubFetch, String>>>,
    rx_lat: Option<Receiver<Result<u32, String>>>,
    latency: Option<Result<u32, String>>,
    /// the last download measurement: the server key it was taken on, and the
    /// reading. Nothing writes here unless the user presses Speed, and nothing
    /// the run in flight, if any
    /// the flag the run in flight watches: setting it stops the run
    edit_idx: usize,
    edit_name: String,
    edit_addr: String,
    edit_port: String,
    /// The secret the editor's field holds: the uuid for vless and vmess, the
    /// password for trojan and shadowsocks. Which one is the protocol's, not the
    /// form's, and it comes from `v2rayrust::editor`.
    edit_uuid: String,
    /// The shadowsocks method, which is asked for only by the protocol that
    /// needs it.
    edit_method: String,
    /// The SIP003 plugin a shadowsocks server is wrapped in, and its options:
    /// the only place a shadowsocks server has a WebSocket, a Host header or
    /// TLS, so these two are its transport and TLS rows.
    edit_plugin: String,
    edit_plugin_opts: String,
    /// vless flow, and vmess alterId: the two rows only their own protocol shows.
    edit_flow: String,
    edit_alter: String,
    edit_path: String,
    edit_host: String,
    edit_network: String,
    edit_service: String,
    edit_security: String,
    edit_sni: String,
    edit_fp: String,
    edit_alpn: String,
    edit_mux: bool,
    edit_fragment: bool,
    pal: Pal,
    /// The faces Settings can offer on this machine: the bundled one, then every
    /// Windows face that passed the Arabic gate. Read once, at startup, because
    /// it is a property of the machine rather than of the session.
    font_families: Vec<(String, String)>,
    /// What the context is drawing with right now, so a change of size or family
    /// is applied once, in the frame the setting changes.
    fonts_applied: (f32, String),
    /// The bring-up's answer channel: the worker sends once, the window polls.
    /// Nothing on the click path waits for it.
    rx_bringup: Option<std::sync::mpsc::Receiver<session::Brought>>,
    /// The switch's rebuild for a new network, answered by a worker.
    rx_rearm: Option<std::sync::mpsc::Receiver<Option<v2rayrust::killswitch::Outcome>>>,
    /// What that worker is arming for: a network move, or the switch's own click.
    rearm_kind: session::RearmKind,
    /// A click turned the switch on and its arm is on a worker: the row reads
    /// off until the filters are actually in the firewall.
    ks_pending_on: bool,
    /// Set when the click that started a bring-up is cancelled, so the worker
    /// puts down anything it has started instead of leaving it behind.
    bringup_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The stop's answer channel: one generation of teardown workers, closed
    /// when the last of them answers. A connect reads it as its gate, so the
    /// rule that closes it lives with the channel and not in the frame.
    release: v2rayrust::releasechan::Answers<session::StopDone>,
    page: Page,
    /// The colour editor's own window. A second OS window, so it can be moved
    /// beside the main one and a colour can be judged on the window it lands on
    /// while it is picked.
    colours_open: bool,
    /// The colour role he picked in the editor's list, so the preview can mark
    /// where it lands and a click in the preview can pick the row back.
    colour_pick: Option<String>,
    /// Which colour row has its picker open under it, if any.
    /// Which screen the Colours window's preview shows, and which group of
    /// colours its list shows: two tab rows.
    colour_view: usize,
    colour_group: usize,
    to_copy: Option<String>,
    /// The two DNS addresses he typed for the server's own name, as they are in
    /// the fields: saved to the settings when Save is pressed, and never written
    /// from a half-typed address.
    dns_primary: String,
    dns_secondary: String,
    dns_pair_error: Option<String>,
    dns_error: Option<String>,
    /// The tool's own words when the startup entry could not be written, kept so
    /// the row can say them instead of only the log.
    autostart_error: Option<String>,
    /// The pre-flight: one result per frame, so the window draws each layer as
    /// it lands instead of freezing while five requests are made.
    rx_preflight: Option<Receiver<v2rayrust::preflight::Step>>,
    preflight_steps: Vec<v2rayrust::preflight::Step>,
    preflight_at: Option<String>,
    /// Rows that failed a ping and are owed a sentence, walked one at a time.
    reasons: v2rayrust::preflight::Reasons,
    rx_reason: Option<Receiver<v2rayrust::preflight::Step>>,
    reason_key: Option<String>,
    reason_steps: Vec<v2rayrust::preflight::Step>,
    /// Whether the startup pass over the copies beside the state file has been
    /// reported in the log. Once, because it reads a shared list.
    backup_notes_said: bool,
    rx_probe: Option<Receiver<Result<u32, String>>>,
    probed: bool,
    /// the dial-source sample on its way back from its worker
    rx_dial: Option<Receiver<String>>,
    /// when the last one was taken, so the next is a cadence and not a loop
    dial_sampled: Option<std::time::Instant>,
    /// how many plain-text-instead-of-TLS answers have been reported already
    plaintext_reported: u64,
    /// the server whose mux was dropped for this session, by its key: the
    /// fallback fires once, and an automatic retry keeps it off
    mux_off_for: Option<String>,
    /// the last reading per server, kept under the server's own key so a delete
    /// or a reorder elsewhere in the list cannot blank it
    lat: std::collections::HashMap<String, Result<v2rayrust::delay::Delay, String>>,
    /// the keys this pass is measuring, so the cap knows which rows are pending
    ping_keys: Vec<String>,
    /// what startup cleanup found, delivered once when it finishes
    rx_cleanup: Option<Receiver<v2rayrust::startup::Cleaned>>,
    rx_ping: Option<Receiver<(usize, Result<v2rayrust::delay::Delay, String>)>>,
    ping_left: usize,
    /// when the running pass started, so a waiting row can show its own clock
    ping_since: Option<Instant>,
    /// how long this pass may take, from the size of the list it is timing: a
    /// window of sixteen probes needs one timeout per sixteen servers
    ping_cap: Option<Duration>,
    /// Whether the running pass is the disc's own test. A pass from a button
    /// leaves it false, so the disc does not spin for work it did not start.
    ping_disc: bool,
    session_start: Option<Instant>,
        search: String,   // design package: search box, row order, rail mark
        sort_by: v2rayrust::design::servers::SortBy,
        logo: Option<egui::TextureHandle>,
        apps_rules_only: bool,   // design package: all rows, or only those with a rule
    // the server-list drag: the row in the air, where it would land, and where every row was drawn (index, rect)
    drag_srv: Option<usize>,
    drag_target: Option<usize>,
    row_rects: Vec<(usize, egui::Rect)>,
    usage_in: u64,
    usage_out: u64,
    last_counters: Option<(u64, u64)>,
    last_poll: Instant,
    tray: Option<tray::Tray>,
    /// live per-app numbers, published by the sampler thread
    traffic: Arc<Mutex<Arc<apps::Snapshot>>>,
    traffic_stop: Option<Arc<AtomicBool>>,
    /// the stats port and secret for this attempt, started only once the core
    /// is actually up: polling a port the core has not opened yet is what wrote
    /// "per-app traffic: stats port: connection timed out" while nothing ran
    stats_pending: Option<(u16, String)>,
    /// true while the per-app page is on screen: the sampler only asks for a
    /// repaint when someone is looking at the numbers
    traffic_visible: Arc<AtomicBool>,
    /// the window context, so the sampler thread can ask for one frame when a
    /// reading lands instead of the panel redrawing on a timer
    ctx: Option<egui::Context>,
    period: Period,
    /// cached rollup of the day files, so the panel does not read the disk
    /// every frame
    rollup: Option<(Instant, Period, Vec<(String, u64, u64)>)>,
    /// cached seven-day totals for the little chart
    /// the days behind the chart: finished days parsed once and kept, today's
    /// file read again on the chart's interval
    day_cache: apps::DayCache,
    /// The day picked on the Traffic chart, as its file name, while the panel
    /// answers with that day instead of the session. A view decision, not a
    /// setting: a click anywhere else puts the session figures back.
    picked_day: Option<String>,
    /// the picked day's own rows, read from its file once per pick
    picked_rows: Vec<(String, u64, u64)>,
    /// rows picked with Ctrl or Shift, on top of the active row
    sel: v2rayrust::select::Selection,
    /// what Windows said about DPI awareness, and whether the display numbers
    /// have been written to the log yet
    dpi_awareness: String,
    dpi_logged: bool,
    /// the stats port and secret of the live attempt, kept so the accounting
    /// check can ask the core for its own totals while it runs
    stat_port: u16,
    stat_secret: String,
    /// the running accounting check, and its last answer
    check_rx: Option<Receiver<String>>,
    accounting: Option<String>,
    /// the ping pass has finished and the page is offering to sort by it, until
    /// he takes the offer or starts another pass
    ping_offer: bool,
    /// a save that was deferred out of a frame that mattered, and when it was
    /// deferred: written on a later frame rather than in the frame that drew
    /// the change
    save_due: Option<std::time::Instant>,
    /// the running core update: the new binary and its version when it has been
    /// downloaded, checked and asked its own version, or the reason it stopped
    core_update_rx: Option<Receiver<CoreUpdate>>,
    core_update: Option<String>,
    /// bytes so far and the size the release states, while the core downloads
    core_dl: Option<(u64, u64)>,
    /// did this frame's click land on a row or on the selection bar? A click
    /// anywhere else clears a multi-selection.
    row_hit: bool,
    quitting: bool,
    /// set once the exit teardown has run, so on_exit never repeats it
    torn_down: bool,
    hidden: bool,
    /// when the current rail page was opened, for the fade
    page_anim: Option<Instant>,
    /// the totals as drawn, eased toward the real counters
    shown_in: f32,
    shown_out: f32,
    /// public address the world sees while connected: ip, country, country code
    pub_ip: Option<(String, String, String)>,
    /// the address this machine has with no tunnel up: the yardstick for
    /// "did this reading actually go through the tunnel"
    real_ip: Option<String>,
    rx_real: Option<Receiver<Result<String, String>>>,
    real_next: Option<Instant>,
    /// when the post-connect reading is next due, and how many have been tried
    ip_due: Option<Instant>,
    /// Said once per session when the address reading goes to its slow cadence.
    ip_retry_logged: bool,
    /// Said once per launch: a stored DNS pair is not used under a named choice.
    dns_pair_said: bool,
    /// The profile editor on the list page: a new name being typed, a rename in
    /// progress, the name waiting for a delete to be confirmed, and the last
    /// refusal to show beside them.
    prof_new: Option<String>,
    prof_rename: Option<(String, String)>,
    prof_confirm_delete: Option<String>,
    prof_error: Option<String>,
    ip_tries: u8,
    /// Sleep, resume and the network moving under a live tunnel, noticed
    /// between frames: the app's own state does not change when the machine
    /// sleeps, so nothing else here would ever see it.
    resume: v2rayrust::resume::Watch,
    /// when the ping button's answer appeared, so it can clear itself
    ping_at: Option<Instant>,
    /// the last share that copied, and how many links: shown for a few seconds
    share_copied: Option<(usize, Instant)>,
    /// when the last handshake check ran, so a burst of failed handshakes in
    /// the core's log produces one check and not one per line
    handshake_probe_at: Option<Instant>,
    /// What the last handshake probe found, written by its thread and read by the
    /// next frame: a failure here is the tunnel being up and carrying nothing,
    /// which is the amber state and not a green one.
    hs_result: Arc<std::sync::Mutex<Option<v2rayrust::probe::WsOutcome>>>,
    /// how long the log was when the last check ran: only a refusal that
    /// arrived after that point is a new reason to check again
    handshake_probe_len: usize,
    /// the route warning is written once per connection, not once per frame
    route_warned: bool,
    /// the hostname lookup: what was typed, what came back, and the lookup in
    /// flight (a name that does not answer must not freeze the window)
    resolver_input: String,
    resolver_rx: Option<Receiver<Result<Vec<std::net::IpAddr>, String>>>,
    resolver_answers: Option<Result<Vec<std::net::IpAddr>, String>>,
    /// the core's version, read on a thread so the window does not wait for it
    rx_core_version: Option<Receiver<Option<String>>>,
    rx_ruleset: Option<Receiver<Result<Vec<(String, String)>, String>>>,   // the rule set's
    ruleset_msg: Option<String>,   // what the rule-set check last said
    /// the inputs of the last config that passed the core's own check, so the
    /// same config is not validated twice by a second core process
    checked_cfg: Option<String>,
    /// the log page's rows, built once per change of the log instead of once
    /// per frame, and the fingerprint of the log they were built from
    log_rows: std::cell::RefCell<v2rayrust::logrows::RowBuilder>,
    /// the wall clock between our frame ending and the next one starting, added
    /// up over the frames that came close together: the tessellation, the driver
    /// and the present, which is everything the frame costs that is not ours
    frame_after_ms: f64,
    frame_after_n: u32,
    last_frame_end: Option<Instant>,
    last_frame_start: Option<Instant>,
    /// how long our own frame took, added up since the last ten-second line:
    /// what is left of the frame's cost after this is subtracted is not ours
    frame_build_ms: f64,
    /// how tall each row of the drawn list was the last time it was drawn, in
    /// drawing order: a row that is off screen is skipped and its height is
    /// added back as space, so the scroll range does not change
    row_h: std::cell::RefCell<Vec<f32>>,
    /// the drawn order of the list, and the fingerprint of the inputs it was
    /// built from: one build per frame at most, however many places ask
    order_cache: std::cell::RefCell<Option<(u64, std::sync::Arc<Vec<(Option<String>, Vec<usize>)>>)>>,
    /// the cache key of the text this run is about to hand the core, held until
    /// the tunnel comes up: what gets written down is a config that connected,
    /// never one that only parsed
    check_ok_key: Option<String>,
    /// how often the tick thread redraws: fast while something is happening,
    /// slow when the app is idle
    tick_ms: Arc<std::sync::atomic::AtomicU64>,
    /// has a session already been logged in this run? The first connection
    /// keeps the startup lines (a warning about the last run lives there), and
    /// every connection after it starts on an empty log
    session_logged: bool,
    /// set when the tunnel is up but nothing is getting through it: a session
    /// that carries no traffic is not a healthy session and must not look green
    tunnel_bad: Option<String>,
    /// why the address could not be read, when it could not
    ip_note: Option<String>,
    rx_ip: Option<Receiver<Result<(String, String, String, Option<String>), String>>>,
    /// the window was maximised when it was last closed
    restore_max: bool,
    /// where the window was last seen, kept up to date as it moves
    win_last: Option<store::WinRect>,
    win_saved_at: Instant,
    /// something the user must know at startup (missing core, blocked file)
    notice: Option<String>,
    /// first run: shrink the window if it does not fit the screen it opened on
    fit_screen: bool,
    /// connect on the first frame, when the setting asks for it
    autoconnect: bool,
    /// the launch path waiting for a network that is not up yet: the worker, and
    /// when the wait began, so a cold boot can say what it cost
    launch_wait: Option<Receiver<Result<Duration, String>>>,
    launch_wait_at: Option<Instant>,
    /// claimed the moment a connection starts, so the launch-time sweep of a
    /// dead run's leftovers stands down instead of pulling the adapter out from
    /// under a tunnel that is coming up. One lock, shared with the sweep, so the
    /// claim and the removal cannot interleave.
    session_started: std::sync::Arc<v2rayrust::startup::Gate>,
    /// what is typed in the Settings search box. A view of the page, not a
    /// setting: it is never written to the state file.
    settings_query: String,
    /// the state file gave back less than it holds, so this run must not write
    /// over it until the user has looked
    protect_state: bool,
    /// the warning about that has already been written once
    protect_logged: bool,
    /// the running count of refused upgrades, and its one report per run
    refusals: v2rayrust::probe::Refusals,
    /// the pause of subscription updates under the kill switch has been said
    ks_skip_logged: bool,
    /// the handshake check stays quiet until this moment, during a burst
    probe_hold: Option<Instant>,
    /// kept only so the old field in a saved state file still loads
    knob: Option<(f32, Instant)>,
    /// the palette the egui style was last built from, so a still frame does
    /// not rebuild the style and force a re-layout
    styled: Option<Pal>,
}

fn main() -> eframe::Result<()> {
    let dpi = become_dpi_aware();
    if std::env::args().any(|a| a == "--selftest") {
        // first thing, before any thread exists: from here on a panic leaves a file
        crash::init();
        let code = selftest::run();
        std::process::exit(code);
    }

    // One instance only. A second launch asks the running app to come forward
    // and leaves; a port held by some other program does not stop the app.
    let dpi_awareness = dpi;
    // The hand-shake key, made once and kept in the app's own data folder, so a
    // program running as another user cannot ask this window to come forward.
    let instance_key = instance::key(&store::data_dir());
    // A copy the app started itself, to replace itself with an elevated one,
    // waits for the copy that started it to let go of the port. One attempt is
    // not enough there: the old copy owns the port until it has finished
    // leaving, and giving up after 250 ms is how pressing "Run as administrator"
    // could leave him with no window at all.
    let relaunched = std::env::args().any(|a| a == v2rayrust::admin::RELAUNCH_FLAG);
    let claim = if relaunched {
        instance::claim_patiently(
            instance::PORT,
            instance_key.as_deref(),
            instance::RELAUNCH_WAIT,
            instance::RELAUNCH_STEP,
        )
    } else {
        instance::claim(instance::PORT, instance_key.as_deref())
    };
    let listener = match claim {
        instance::Claim::First(l) => Some(l),
        instance::Claim::AlreadyRunning => {
            // give the running instance a moment to bring itself up
            std::thread::sleep(Duration::from_millis(250));
            return Ok(());
        }
        instance::Claim::Taken => None,
    };
    // Only the instance that owns the app opens a session in the log. A second
    // launch used to write a start line here and then leave without an exit
    // line, so the next start reported that the previous run did not end
    // cleanly when nothing had gone wrong.
    crash::init();

    // Where the window was left. A saved position on a monitor that is no
    // longer there is dropped, because an app that opens off-screen looks
    // exactly like an app that does not open.
    let saved = store::AppState::load(&store::state_path());
    // The language the file says, applied before the first frame. The process
    // starts in English - the flag is false until something sets it - and nothing
    // used to set it from the saved state, so a file that said Arabic drew an
    // English window, and picking Arabic in Settings did nothing because the
    // state already said Arabic and the setter returned early. Every Arabic word
    // in this build was invisible to him because of it.
    v2rayrust::lang::set(saved.lang);
    let mut size = egui::vec2(1040.0, 720.0);
    let mut pos: Option<egui::Pos2> = None;
    let mut restore_max = false;
    if let Some(w) = window_from_state(&saved.window) {
        size = egui::vec2(w.w, w.h);
        if win::on_a_monitor(w.x, w.y, w.w, w.h) {
            pos = Some(egui::pos2(w.x, w.y));
        }
        restore_max = w.maximized;
    }

    let icon = app_icon();
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size(size)
        .with_min_inner_size(egui::vec2(520.0, 420.0))
        .with_title("V2RayRust")
        .with_icon(icon);
    if let Some(p) = pos {
        vp = vp.with_position(p);
    }
    let options = eframe::NativeOptions {
        viewport: vp,
        ..Default::default()
    };
    let out = eframe::run_native(
        "V2RayRust",
        options,
        Box::new(move |cc| {
            // eframe installs the callback that wakes the event loop for a
            // requested repaint, and it reads nothing else: "repaint_delay: _,
            // // ignored - we listened to the repaint callback instead". This
            // app used to replace that callback with a counter, which meant every
            // timed repaint in the program - ours and egui's - went into a number
            // and nowhere else, so a tray restore could sit on a stale frame
            // until a mouse moved over it. The requests are counted by the
            // scheduler now, and the callback is eframe's.
            Ok(Box::new(App::new(
                cc,
                listener,
                instance_key.clone(),
                restore_max,
                dpi_awareness.clone(),
            )))
        }),
    );
    // The event loop returned by itself. Every ordinary close goes through
    // hard_quit and has already written its line; this covers any other way the
    // loop can end, so a normal close is never recorded as a run that died.
    if out.is_ok() && !crash::ended() {
        crash::note_clean_exit();
    }
    out
}

#[cfg(test)]
mod header_width {
    //! Does the switch's own state still fit in the card's heading row?
    //!
    //! The heading is one line: the section name, then the chips that carry what
    //! is in force. Nothing in it wraps and nothing in it is clipped on purpose,
    //! so a chip that is too long pushes the last chip past the card's edge. The
    //! state chip grew by eleven characters when the switch learned to say it was
    //! covering new connections only, and that is the kind of change nobody sees
    //! until it is cut off on a small window.
    //!
    //! This measures with the real font instead of guessing, and it fails on
    //! negative slack rather than printing it, so a later change that lengthens a
    //! chip cannot land quietly. It runs where the window compiles: `cargo test
    //! --bins --features gui` is a Windows job.

    use super::*;

    /// The width of one run of text at one size, from the font the window draws
    /// with.
    fn width_at(text: &str, size: f32) -> f32 {
        // the bundled face, which is the one every install has
        let family = v2rayrust::fonts::offered()
            .into_iter()
            .find(|f| f.file.is_none())
            .map(|f| f.id)
            .unwrap_or("");
        let ctx = egui::Context::default();
        ctx.set_fonts(v2rayrust::fonts::definitions(family));
        let mut out = 0.0_f32;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            out = ctx.fonts(|f| {
                f.layout_no_wrap(
                    text.to_string(),
                    egui::FontId::proportional(px(size)),
                    egui::Color32::WHITE,
                )
                .size()
                .x
            });
        });
        out
    }

    /// A chip is its label plus five points of margin on each side.
    fn chip_w(text: &str) -> f32 {
        width_at(text, 9.5) + 10.0
    }

    #[test]
    fn the_armed_chip_still_leaves_the_heading_row_room() {
        // the section's own chip: the title at 11.5 with eight points either side
        let title = width_at("Connection", 11.5) + 16.0;
        let old = chip_w("armed · kill switch");
        let new = chip_w("armed · new connections only");
        let gvisor = chip_w("gvisor");
        let spacing = 6.0;
        let row_old = title + old + gvisor + spacing * 2.0;
        let row_new = title + new + gvisor + spacing * 2.0;
        // the card is the page width minus its own 18-point margins, and the page
        // keeps a margin either side of the card
        let card_at_min = 520.0 - 2.0 * 24.0 - 2.0 * 18.0;
        let slack = card_at_min - row_new;
        eprintln!(
            "heading row: armed chip {new:.0} pt against {old:.0} pt before, so the row is {row_new:.0} pt \
             against {row_old:.0} pt; the card has {card_at_min:.0} pt at the 520-pt window, leaving \
             {slack:.0} pt"
        );
        assert!(
            slack >= 0.0,
            "the heading row is {row_new:.0} pt in a {card_at_min:.0} pt card at the smallest window, \
             so the last chip is cut at the card's edge by {:.0} pt; shorten a chip or drop one",
            -slack
        );
    }
}

#[cfg(all(windows, test))]
mod stability {
    //! The gate for the defect that cost a day: a ws outbound must not offer h2.
    //!
    //! A WebSocket request is an HTTP/1.1 upgrade. Our client offered
    //! `["h2","http/1.1"]`, the server picked h2, the upgrade was rejected and
    //! every proxied connection closed with an empty reply - with the dial
    //! counters healthy, which is why it took a bundle and a server to find.
    //!
    //! The job starts `ci/stability-alpn.py`, a loopback TLS endpoint that
    //! offers both protocols and writes down which one was negotiated. This test
    //! builds the config the way the app does - from a server whose link names
    //! `h2,http/1.1`, with a chrome fingerprint - runs the real core against it,
    //! and asserts the negotiated protocol is http/1.1. A future change that
    //! puts h2 back in a ws list fails here instead of reaching him.

    use v2rayrust::link::Server;
    use v2rayrust::vpn;

    fn env(name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.trim().is_empty())
    }

    fn socks_connect(socks_port: u16, host: &str, port: u16) {
        use std::io::Write;
        let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", socks_port)) else {
            return;
        };
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(6)));
        let _ = s.write_all(&[5, 1, 0]);
        let mut b = [0u8; 2];
        let _ = std::io::Read::read_exact(&mut s, &mut b);
        let mut req = vec![5, 1, 0, 3, host.len() as u8];
        req.extend_from_slice(host.as_bytes());
        req.extend_from_slice(&port.to_be_bytes());
        let _ = s.write_all(&req);
        let mut reply = [0u8; 10];
        let _ = std::io::Read::read(&mut s, &mut reply);
    }

    #[test]
    fn a_websocket_outbound_negotiates_http1_and_never_h2() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!(
                "nothing measured: V2R_STABILITY_CORE is not set, so the ALPN gate did not run"
            );
        };
        let Some(seen_path) = env("V2R_STABILITY_ALPN") else {
            panic!(
                "nothing measured: V2R_STABILITY_ALPN is not set, so the loopback endpoint was not running and the ALPN gate did not run"
            );
        };
        let port: u16 = env("V2R_STABILITY_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(20041);
        let socks_port = port + 100;

        // the exact hostile input: a link that names h2,http/1.1 on a ws transport
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: "127.0.0.1".into(),
            port,
            network: "ws".into(),
            security: "tls".into(),
            path: "/stability".into(),
            host: "127.0.0.1".into(),
            sni: "127.0.0.1".into(),
            fingerprint: "chrome".into(),
            alpn: "h2,http/1.1".into(),
            ..Default::default()
        };
        let mut cfg = vpn::build_proxy_config(
            &srv,
            socks_port,
            socks_port + 1,
            &v2rayrust::dns::Resolver::Automatic,
        )
        .expect("the config builds");
        vpn::apply_insecure(&mut cfg);

        let dir = std::env::temp_dir().join("v2r-stability");
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("stability.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).expect("the config writes");

        let logs: v2rayrust::core_proc::Logs = v2rayrust::core_proc::new_logs();
        let mut child = v2rayrust::core_proc::start(
            std::path::Path::new(&core),
            &path,
            logs.clone(),
            false,
        )
        .expect("the core starts");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        // one proxied request, so the core dials the loopback endpoint
        socks_connect(socks_port, "example.com", 80);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = child.kill();
        let _ = child.wait();

        let text = std::fs::read_to_string(&seen_path).expect("the endpoint wrote what it saw");
        // the endpoint records the ALPN list each ClientHello carried
        let seen: Vec<Vec<String>> = serde_json::from_str(&text).expect("the endpoint writes a list");
        let log = || {
            logs.lock()
                .map(|g| g.iter().rev().take(20).cloned().collect::<Vec<_>>().join(" | "))
                .unwrap_or_default()
        };
        assert!(
            !seen.is_empty(),
            "the core never reached the loopback endpoint, so nothing was measured: {}",
            log()
        );
        let offered = seen[0].clone();
        assert_eq!(
            offered,
            vec!["http/1.1".to_string()],
            "a ws outbound offered {:?}: a WebSocket upgrade cannot exist over h2, and this is \
             the defect that closed every proxied connection. The core said: {}",
            offered,
            log()
        );
    }

    /// The other transports, by what the client actually put on the wire.
    ///
    /// The ALPN gate above is the shape: run the real core at a loopback
    /// endpoint, read what arrived, assert the thing the transport is for. This
    /// is that shape for httpupgrade, whose whole point is an HTTP/1.1 GET with
    /// an Upgrade header on a path the link names. A hostile input here is a
    /// path with a query in it: if the client drops the query or the header, the
    /// gate says which, in words, rather than timing out.
    #[test]
    fn an_httpupgrade_outbound_puts_its_path_and_upgrade_header_on_the_wire() {
        let Some(seen_path) = env("V2R_STABILITY_WIRE") else {
            panic!(
                "nothing measured: V2R_STABILITY_WIRE is not set, so the recording endpoint was not running and the httpupgrade gate did not run"
            );
        };
        let port: u16 = env("V2R_STABILITY_WIRE_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(20051);
        let socks_port = port + 100;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: "127.0.0.1".into(),
            port,
            network: "httpupgrade".into(),
            security: "none".into(),
            path: "/stability-hu?ed=2048".into(),
            host: "hu.example.com".into(),
            sni: String::new(),
            ..Default::default()
        };
        let cfg = vpn::build_proxy_config(
            &srv,
            socks_port,
            socks_port + 1,
            &v2rayrust::dns::Resolver::System,
        )
        .expect("the config builds");
        let dir = std::env::temp_dir().join("v2r-stability-wire");
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("wire.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).expect("the config writes");
        let logs: v2rayrust::core_proc::Logs = v2rayrust::core_proc::new_logs();
        let mut child = v2rayrust::core_proc::start(
            std::path::Path::new(&env("V2R_STABILITY_CORE").expect("the core")),
            &path,
            logs.clone(),
            false,
        )
        .expect("the core starts");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        socks_connect(socks_port, "127.0.0.1", port);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = child.kill();
        let _ = child.wait();

        let text = std::fs::read_to_string(&seen_path).expect("the endpoint wrote what it saw");
        let seen: Vec<serde_json::Value> = serde_json::from_str(&text).expect("the endpoint writes a list");
        let first = seen.first().expect("the core never reached the loopback endpoint, so nothing was measured");
        let got = first["text"].as_str().unwrap_or_default();
        // What the core actually puts on the wire, measured against the pinned
        // core before this gate was written: the query in the path is escaped,
        // so the request line reads `?ed=2048` as `%3Fed=2048`. That is the
        // core's own escaping, not ours, and the gate asserts what arrived
        // rather than what the config said.
        assert!(
            got.starts_with("GET /stability-hu%3Fed=2048 HTTP/1.1"),
            "an httpupgrade outbound sent {:?}: the path and its query are the transport, and a \
             client that drops them connects to nothing. Recorded: {got:?}",
            got.lines().next().unwrap_or("")
        );
        assert!(
            got.to_lowercase().contains("upgrade: websocket"),
            "the upgrade header never reached the wire: {got:?}"
        );
        assert!(
            got.to_lowercase().contains("host: hu.example.com"),
            "the Host header the link names never reached the wire: {got:?}"
        );
    }

    /// The h2 transport, by what it put on the wire.
    ///
    /// The same recorder and the same shape as the httpupgrade gate. Measured
    /// against the pinned core before the assertion was written: without TLS the
    /// core's h2 transport does not start with the HTTP/2 preface, it sends an
    /// HTTP/1.1 PUT on the path and tunnels from there. So what this gate
    /// asserts is the PUT, the path and the Host - what the client actually
    /// emitted - and not what the transport is called.
    #[test]
    fn an_h2_outbound_puts_its_path_on_the_wire() {
        let Some(seen_path) = env("V2R_STABILITY_WIRE2") else {
            panic!(
                "nothing measured: V2R_STABILITY_WIRE2 is not set, so the recording endpoint was not running and the h2 gate did not run"
            );
        };
        let port: u16 = env("V2R_STABILITY_WIRE2_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(20052);
        let socks_port = port + 100;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: "127.0.0.1".into(),
            port,
            network: "h2".into(),
            security: "none".into(),
            path: "/stability-h2".into(),
            host: "h2.example.com".into(),
            sni: String::new(),
            ..Default::default()
        };
        let cfg = vpn::build_proxy_config(
            &srv,
            socks_port,
            socks_port + 1,
            &v2rayrust::dns::Resolver::System,
        )
        .expect("the config builds");
        let dir = std::env::temp_dir().join("v2r-stability-wire2");
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("wire2.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).expect("the config writes");
        let logs: v2rayrust::core_proc::Logs = v2rayrust::core_proc::new_logs();
        let mut child = v2rayrust::core_proc::start(
            std::path::Path::new(&env("V2R_STABILITY_CORE").expect("the core")),
            &path,
            logs.clone(),
            false,
        )
        .expect("the core starts");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        socks_connect(socks_port, "127.0.0.1", port);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = child.kill();
        let _ = child.wait();

        let text = std::fs::read_to_string(&seen_path).expect("the endpoint wrote what it saw");
        let seen: Vec<serde_json::Value> = serde_json::from_str(&text).expect("the endpoint writes a list");
        let first = seen.first().expect("the core never reached the loopback endpoint, so nothing was measured");
        let got = first["text"].as_str().unwrap_or_default();
        assert!(
            got.starts_with("PUT /stability-h2 HTTP/1.1"),
            "an h2 outbound sent {:?}: the path is the transport, and a client that drops it \
             connects to nothing. Recorded: {got:?}",
            got.lines().next().unwrap_or("")
        );
        assert!(
            got.to_lowercase().contains("host: h2.example.com"),
            "the Host header the link names never reached the wire: {got:?}"
        );
    }

    /// vless+reality, by the hello the client actually sent.
    ///
    /// Measured against the pinned core before the assertions were written, and
    /// one of them is not what the name of the protocol suggests: the server's
    /// public key is not on the wire at all. REALITY uses it to derive the
    /// shared secret, and the session id the client sends is 32 random bytes.
    /// So what this gate asserts is what can be asserted - the name the client
    /// asked for, the protocols it offered, the suite order that is the
    /// fingerprint, and the shape of the session id - and the comment says what
    /// it does not prove, which is that a real server accepts the key. That part
    /// is the config check's job: a malformed public key is refused by the core
    /// before anything is dialled ("decode public_key: illegal base64 data").
    #[test]
    fn a_reality_outbound_sends_the_name_and_the_chrome_fingerprint_it_was_given() {
        let Some(hello_path) = env("V2R_STABILITY_REALITY") else {
            panic!(
                "nothing measured: V2R_STABILITY_REALITY is not set, so the recording endpoint was not running and the reality gate did not run"
            );
        };
        let port: u16 = env("V2R_STABILITY_REALITY_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(20061);
        let socks_port = port + 100;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: "127.0.0.1".into(),
            port,
            network: "tcp".into(),
            security: "reality".into(),
            sni: "rl.example.com".into(),
            fingerprint: "chrome".into(),
            // 32 bytes, base64url without padding: what the core accepts
            pbk: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
            sid: "0123abcd".into(),
            ..Default::default()
        };
        let cfg = vpn::build_proxy_config(
            &srv,
            socks_port,
            socks_port + 1,
            &v2rayrust::dns::Resolver::System,
        )
        .expect("the config builds");
        let dir = std::env::temp_dir().join("v2r-stability-reality");
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("reality.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).expect("the config writes");
        let logs: v2rayrust::core_proc::Logs = v2rayrust::core_proc::new_logs();
        let mut child = v2rayrust::core_proc::start(
            std::path::Path::new(&env("V2R_STABILITY_CORE").expect("the core")),
            &path,
            logs.clone(),
            false,
        )
        .expect("the core starts");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        socks_connect(socks_port, "127.0.0.1", port);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = child.kill();
        let _ = child.wait();

        let text = std::fs::read_to_string(&hello_path).expect("the endpoint wrote what it saw");
        let seen: Vec<serde_json::Value> =
            serde_json::from_str(&text).expect("the endpoint writes a list");
        let first = seen.first().expect("the core never reached the loopback endpoint, so nothing was measured");
        assert_eq!(
            first["sni"], "rl.example.com",
            "the name the link gave never reached the hello: {first}"
        );
        assert_eq!(
            first["alpn"],
            serde_json::json!(["h2", "http/1.1"]),
            "the protocols offered are not the chrome list the fingerprint means: {first}"
        );
        let ciphers: Vec<String> = first["ciphers"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        // a leading GREASE value is part of the fingerprint, so the comparison
        // starts after it rather than at it
        let after_grease: Vec<&String> = ciphers
            .iter()
            .skip_while(|c| c.len() == 4 && (c[0..2] == c[2..4]))
            .collect();
        let head: Vec<&str> = after_grease.iter().take(5).map(|c| c.as_str()).collect();
        assert_eq!(
            head,
            vec!["1301", "1302", "1303", "c02b", "c02f"],
            "the suite order is the fingerprint, and this is not chrome's: {ciphers:?}"
        );
        let sid = first["session_id"].as_str().unwrap_or_default();
        assert_eq!(sid.len(), 64, "the session id the reality client sends is 32 bytes: {sid:?}");
    }

    /// grpc, by what the client opened.
    ///
    /// Measured against the pinned core before this was written, and it settles
    /// what the gate can honestly claim: without TLS the client sends the HTTP/2
    /// preface, a SETTINGS frame and then a HEADERS frame on stream 1 - a gRPC
    /// stream. The service name is inside that HEADERS frame as an HPACK field,
    /// Huffman-coded, so it is not in the bytes as text and this gate does not
    /// decode it. What is asserted is the stream being opened at all, with the
    /// preface and a HEADERS frame, and the comment says the rest: the service
    /// name itself is proven by the core's config check, not by this recorder.
    #[test]
    fn a_grpc_outbound_opens_an_h2_stream_with_a_headers_frame() {
        let Some(seen_path) = env("V2R_STABILITY_WIRE3") else {
            panic!(
                "nothing measured: V2R_STABILITY_WIRE3 is not set, so the recording endpoint was not running and the grpc gate did not run"
            );
        };
        let port: u16 = env("V2R_STABILITY_WIRE3_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(20071);
        let socks_port = port + 100;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: "127.0.0.1".into(),
            port,
            network: "grpc".into(),
            security: "none".into(),
            path: "grpcsvc".into(),
            ..Default::default()
        };
        let cfg = vpn::build_proxy_config(
            &srv,
            socks_port,
            socks_port + 1,
            &v2rayrust::dns::Resolver::System,
        )
        .expect("the config builds");
        let dir = std::env::temp_dir().join("v2r-stability-wire3");
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let path = dir.join("wire3.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).expect("the config writes");
        let logs: v2rayrust::core_proc::Logs = v2rayrust::core_proc::new_logs();
        let mut child = v2rayrust::core_proc::start(
            std::path::Path::new(&env("V2R_STABILITY_CORE").expect("the core")),
            &path,
            logs.clone(),
            false,
        )
        .expect("the core starts");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        socks_connect(socks_port, "127.0.0.1", port);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = child.kill();
        let _ = child.wait();

        let text = std::fs::read_to_string(&seen_path).expect("the endpoint wrote what it saw");
        let seen: Vec<serde_json::Value> = serde_json::from_str(&text).expect("the endpoint writes a list");
        let first = seen.first().expect("the core never reached the loopback endpoint, so nothing was measured");
        let hex = first["hex"].as_str().unwrap_or_default();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
            .collect();
        let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
        assert!(
            bytes.starts_with(preface),
            "a grpc outbound did not start with the HTTP/2 preface: {:?}",
            String::from_utf8_lossy(&bytes[..bytes.len().min(24)])
        );
        // a HEADERS frame is type 0x1 in the frame header's fourth byte, after
        // the 24-byte preface: length(3) type(1) flags(1) stream(4)
        let mut i = preface.len();
        let mut headers = false;
        let mut stream_one = false;
        while i + 9 <= bytes.len() {
            let len = ((bytes[i] as usize) << 16) | ((bytes[i + 1] as usize) << 8) | bytes[i + 2] as usize;
            let kind = bytes[i + 3];
            let stream = u32::from_be_bytes([bytes[i + 5], bytes[i + 6], bytes[i + 7], bytes[i + 8]]);
            if kind == 0x1 {
                headers = true;
                if stream == 1 {
                    stream_one = true;
                }
                break;
            }
            i += 9 + len;
        }
        assert!(
            headers && stream_one,
            "the client never opened a stream on this connection: a grpc tunnel is a HEADERS frame \
             on stream 1, and without it nothing is carried. Frames seen: {:02x?}",
            &bytes[preface.len()..bytes.len().min(preface.len() + 32)]
        );
    }

    /// One free port, asked of the system rather than picked: a number written
    /// down in a test is a number two runs can want at the same time.
    fn free_port() -> u16 {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        let p = l.local_addr().expect("an address").port();
        drop(l);
        p
    }

    /// One request through the core's own socks port, retried until that port
    /// answers.
    ///
    /// bring_up returns as soon as the core process is spawned, so the socks port
    /// is not there on the first attempt. Without this request the core never
    /// dials the server at all - which is how the five-cycle gate passed for
    /// releases while asking nothing.
    fn socks_request(socks_port: u16, port: u16) -> bool {
        for _ in 0..60 {
            if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", socks_port)) {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let _ = std::io::Write::write_all(&mut s, &[5, 1, 0]);
                let mut b = [0u8; 2];
                if std::io::Read::read_exact(&mut s, &mut b).is_ok() && b[0] == 5 {
                    // an address, not a name: a name would make this gate depend
                    // on the core resolving it, and a resolution that goes
                    // through the tunnel it is opening never comes back - which
                    // is a way for the gate to measure DNS instead of the dial
                    let mut req = vec![5, 1, 0, 1, 127, 0, 0, 1];
                    req.extend_from_slice(&port.to_be_bytes());
                    let _ = std::io::Write::write_all(&mut s, &req);
                    let mut reply = [0u8; 10];
                    let _ = std::io::Read::read(&mut s, &mut reply);
                    return true;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    fn snapshot(logs: &v2rayrust::core_proc::Logs) -> Vec<String> {
        logs.lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// One connect, one dial through the tunnel, and the gate's verdict on the
    /// core's own log for it.
    fn one_cycle(
        core: &std::path::Path,
        server_port: u16,
        socks_port: u16,
    ) -> Result<(f64, v2rayrust::dials::Verdict), String> {
        let mut st = v2rayrust::store::AppState::default();
        st.kill_switch = false;
        st.socks_port = socks_port;
        st.http_port = socks_port + 1;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            name: "stability".into(),
            address: "127.0.0.1".into(),
            port: server_port,
            network: "ws".into(),
            security: "tls".into(),
            path: "/stability".into(),
            host: "127.0.0.1".into(),
            sni: "127.0.0.1".into(),
            fingerprint: "chrome".into(),
            alpn: "h2,http/1.1".into(),
            ..Default::default()
        };
        let logs = v2rayrust::core_proc::new_logs();
        let w = crate::session::BringUp {
            st,
            mode: v2rayrust::vpn::Mode::Proxy,
            core: core.to_path_buf(),
            srv,
            logs: logs.clone(),
            proxy_backup: None,
            checked_cfg: None,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            session: v2rayrust::startup::Gate::new(),
            lookup_cap_ms: None,
            lookup_force: None,
        };
        let t0 = std::time::Instant::now();
        let brought = crate::session::bring_up(w);
        let took = t0.elapsed().as_secs_f64() * 1000.0;
        let mut child = match brought {
            crate::session::Brought::Up(u) => u.child,
            crate::session::Brought::Failed { message, .. } => {
                return Err(format!("did not connect: {message}"))
            }
            crate::session::Brought::Cancelled => return Err("was cancelled".to_string()),
        };
        // the request that makes the core dial, and the wait for its line
        let asked = socks_request(socks_port, server_port);
        let mut lines = snapshot(&logs);
        for _ in 0..160 {
            if lines.iter().any(|l| l.contains("open connection to ")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            lines = snapshot(&logs);
        }
        // the outcome of that dial lands a line or two later
        std::thread::sleep(std::time::Duration::from_millis(300));
        lines = snapshot(&logs);
        let _ = child.kill();
        let _ = child.wait();
        if !asked {
            return Err("the core's socks port never answered, so nothing was dialled".to_string());
        }
        v2rayrust::dials::judge(&lines).map(|v| (took, v)).map_err(|e| {
            // the log, because a gate that says "nothing was measured" without
            // saying what it saw is a gate nobody can fix from a red runner
            format!(
                "{e}; the core's last lines: {}",
                lines
                    .iter()
                    .rev()
                    .take(8)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" | ")
            )
        })
    }

    /// Five real connect, dial and disconnect cycles through the app's own
    /// bring-up, against a listener this test starts, with no tun and no window.
    ///
    /// This is the stability half of the gate: a build that cannot connect five
    /// times in a row to a server on its own machine, and dial through it without
    /// a timed-out dial, is not a build to hand to someone who has just said the
    /// last twenty-five felt unstable. It runs in proxy mode on purpose - no
    /// adapter, no routes, no administrator - so what it exercises is the config,
    /// the ws upgrade, the start, the dial and the stop.
    ///
    /// The dial is the part that used to be missing. bring_up on its own returns
    /// as soon as the core is spawned, so this test once passed five times over an
    /// empty log: "no timed-out dial" cannot be false when there is no dial.
    /// `dials::judge` now fails a cycle that logged no dial, a refused dial or a
    /// timed-out one, and `the_gate_fails_when_the_dial_goes_nowhere` below proves
    /// the gate can fail that way.
    #[test]
    fn five_connect_and_disconnect_cycles_leave_no_timed_out_dial() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!(
                "nothing measured: V2R_STABILITY_CORE is not set, so the five-cycle gate did not run"
            );
        };
        // A listener of this test's own. It answers with a TLS alert and closes:
        // the dial has to reach a logged outcome, because a listener that says
        // nothing leaves the core's handshake waiting and the log empty - which
        // is what "no dial at all" looked like on the first run of this gate.
        // Depending on another test's endpoint would make the result depend on
        // test order.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
        let port = listener.local_addr().expect("an address").port();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                match s {
                    Ok(mut s) => {
                        // handshake_failure, the same answer ci/stability-alpn.py gives
                        let _ = std::io::Write::write_all(&mut s, b"\x15\x03\x03\x00\x02\x02\x28");
                    }
                    Err(_) => break,
                }
            }
        });
        let core = std::path::PathBuf::from(core);
        let mut worst = 0.0_f64;
        for cycle in 1..=5 {
            match one_cycle(&core, port, free_port()) {
                Ok((took, v)) => {
                    worst = worst.max(took);
                    eprintln!(
                        "cycle {cycle}: dialled and stopped in {took:.0} ms, {} dial attempt(s), {} opened, {} timed out",
                        v.attempts, v.stats.opened, v.stats.timeouts
                    );
                }
                Err(e) => panic!("cycle {cycle}: {e}"),
            }
        }
        eprintln!("five cycles, worst {worst:.0} ms");
        assert!(
            worst < 30_000.0,
            "a cycle took {worst:.0} ms: a connect that takes half a minute is the freeze he reported"
        );
    }

    /// The gate has to be able to fail for the reason it names, or it is a green
    /// light wired to nothing.
    ///
    /// This points the same cycle at a port that was open a moment ago and is not
    /// any more: the core's dial is refused, and the gate must say so rather than
    /// pass on a log it did not read.
    #[test]
    fn the_gate_fails_when_the_dial_goes_nowhere() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!(
                "nothing measured: V2R_STABILITY_CORE is not set, so the discrimination run did not happen"
            );
        };
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        drop(listener);
        let err = one_cycle(&std::path::PathBuf::from(core), port, free_port()).expect_err(
            "the gate passed a cycle whose dial was refused: it cannot fail for the reason it names",
        );
        eprintln!("the gate failed the closed-port cycle with: {err}");
        assert!(
            err.contains("refused") || err.contains("no dial"),
            "the gate failed for an unrelated reason: {err}"
        );
    }

    /// One bring-up with the lookup's outcome decided rather than waited for.
    ///
    /// A runner's resolver is either fast or definitive, so the timeout path
    /// cannot be produced there on demand; `lookup_force` is the seam that lets
    /// the two outcomes be tested as two outcomes. Everything else - the config,
    /// the core, the sentence, the log - is the real path.
    fn bringup_with(
        core: &str,
        address: &str,
        force: Option<v2rayrust::vpn::Why>,
    ) -> (Result<(), String>, Vec<String>) {
        let mut st = v2rayrust::store::AppState::default();
        st.kill_switch = false;
        st.dns = "1.1.1.1".to_string();
        let socks = free_port();
        st.socks_port = socks;
        st.http_port = socks + 1;
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            name: "lookup".into(),
            address: address.to_string(),
            port: 443,
            network: "ws".into(),
            security: "tls".into(),
            path: "/stability".into(),
            host: address.to_string(),
            sni: address.to_string(),
            fingerprint: "chrome".into(),
            alpn: "h2,http/1.1".into(),
            ..Default::default()
        };
        let logs = v2rayrust::core_proc::new_logs();
        let w = crate::session::BringUp {
            st,
            mode: v2rayrust::vpn::Mode::Proxy,
            core: std::path::PathBuf::from(core),
            srv,
            logs: logs.clone(),
            proxy_backup: None,
            checked_cfg: None,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            session: v2rayrust::startup::Gate::new(),
            lookup_cap_ms: None,
            lookup_force: force,
        };
        let outcome = match crate::session::bring_up(w) {
            crate::session::Brought::Up(u) => {
                let mut child = u.child;
                let _ = child.kill();
                let _ = child.wait();
                Ok(())
            }
            crate::session::Brought::Failed { message, .. } => Err(message),
            crate::session::Brought::Cancelled => Err("the bring-up was cancelled".to_string()),
        };
        (outcome, snapshot(&logs))
    }

    /// The connect that a slow resolver used to kill.
    ///
    /// His 21 December bundle: the app could not resolve the server's name in
    /// time, so it refused to connect - twice, zero dials, and the name answered
    /// from every machine but his. A lookup that times out now hands the name to
    /// the core, which asks the resolver from Settings. This is the gate: on
    /// today's code this connect is refused, and the test says so.
    #[test]
    fn a_lookup_that_times_out_still_brings_the_core_up_with_the_name() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!(
                "nothing measured: V2R_STABILITY_CORE is not set, so the timeout gate did not run"
            );
        };
        let (outcome, lines) = bringup_with(
            &core,
            "gr6.example.com",
            Some(v2rayrust::vpn::Why::Timeout { ms: 1500 }),
        );
        if let Err(message) = &outcome {
            panic!(
                "a lookup that timed out refused the connect instead of handing the name to the \
                 core: {message}"
            );
        }
        assert!(
            lines.iter().any(|l| l.contains("so the name goes to the core")),
            "the log does not say where the name went: {lines:?}"
        );
    }

    /// A name the resolver says does not exist is refused - and the sentence says
    /// the name is dead, rather than sending him to a setting that cannot make a
    /// name exist.
    #[test]
    fn a_name_that_does_not_exist_is_refused_with_the_sentence_about_the_name() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!(
                "nothing measured: V2R_STABILITY_CORE is not set, so the dead-name gate did not run"
            );
        };
        let (outcome, _) = bringup_with(
            &core,
            "gr4.example.com",
            Some(v2rayrust::vpn::Why::NoSuchHost(
                "Could not look up gr4.example.com: No such host is known. (os error 11001)."
                    .to_string(),
            )),
        );
        let message = outcome.expect_err("a name that does not exist was not refused");
        assert!(message.contains("does not exist"), "{message}");
        assert!(
            message.contains("will not make it exist"),
            "the sentence still sends him to the resolver setting: {message}"
        );
    }

    /// The other half of §2.1: the connect attempt really leaves the app.
    ///
    /// A refused sentence is not proof that a dial was ever asked for, and his
    /// 21 December bundle was exactly that: two attempts, zero dials. This opens
    /// one request through the proxy the connect just started and reads the
    /// core's own dial counter, which is fed from the core's log lines and from
    /// nothing else. The core logs a dial at info, so the detailed log is on for
    /// this run: with it off, "dials asked 0" in a bundle means only that no
    /// failing dial was printed.
    #[test]
    fn a_lookup_that_times_out_still_asks_for_a_dial() {
        use std::io::{Read, Write};
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!("nothing measured: V2R_STABILITY_CORE is not set, so the dial gate did not run");
        };
        let mut st = v2rayrust::store::AppState::default();
        st.kill_switch = false;
        st.dns = "1.1.1.1".to_string();
        st.detailed_log = true;
        let socks = free_port();
        st.socks_port = socks;
        st.http_port = socks + 1;
        let address = "gr6.example.com";
        let srv = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            name: "lookup".into(),
            address: address.to_string(),
            port: 443,
            network: "ws".into(),
            security: "tls".into(),
            path: "/stability".into(),
            host: address.to_string(),
            sni: address.to_string(),
            fingerprint: "chrome".into(),
            alpn: "http/1.1".into(),
            ..Default::default()
        };
        let logs = v2rayrust::core_proc::new_logs();
        let w = crate::session::BringUp {
            st,
            mode: v2rayrust::vpn::Mode::Proxy,
            core: std::path::PathBuf::from(core),
            srv,
            logs,
            proxy_backup: None,
            checked_cfg: None,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            session: v2rayrust::startup::Gate::new(),
            lookup_cap_ms: None,
            lookup_force: Some(v2rayrust::vpn::Why::Timeout { ms: 1500 }),
        };
        let up = match crate::session::bring_up(w) {
            crate::session::Brought::Up(u) => u,
            crate::session::Brought::Failed { message, .. } => {
                panic!("a lookup that timed out refused the connect: {message}")
            }
            crate::session::Brought::Cancelled => panic!("the bring-up was cancelled"),
        };
        let before = v2rayrust::dials::stats().asked_for();
        // one SOCKS5 request: the core cannot answer it without dialling the
        // server, which is the attempt this test is about
        let mut sock = std::net::TcpStream::connect(("127.0.0.1", socks))
            .expect("the proxy port the connect opened");
        sock.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok();
        let _ = sock.write_all(&[0x05, 0x01, 0x00]);
        let mut hello = [0u8; 2];
        let _ = sock.read(&mut hello);
        let mut req = vec![0x05u8, 0x01, 0x00, 0x03, address.len() as u8];
        req.extend_from_slice(address.as_bytes());
        req.extend_from_slice(&443u16.to_be_bytes());
        let _ = sock.write_all(&req);
        let mut asked = before;
        for _ in 0..100 {
            asked = v2rayrust::dials::stats().asked_for();
            if asked > before {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let mut child = up.child;
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            asked > before,
            "the core never asked for a dial after the name was handed to it (before {before}, \
             after {asked}): the connect attempt never left the app"
        );
    }

    /// An address that is not a name gets the sentence about the link, not the
    /// one about a dead name and not the one about the resolver.
    #[test]
    fn an_address_that_is_not_a_name_is_refused_with_the_sentence_about_the_link() {
        let Some(core) = env("V2R_STABILITY_CORE") else {
            panic!("nothing measured: V2R_STABILITY_CORE is not set, so the malformed-address gate did not run");
        };
        let bad = v2rayrust::vpn::name_problem("gr6..example.com").expect("a malformed address");
        let (outcome, _) = bringup_with(
            &core,
            "gr6..example.com",
            Some(v2rayrust::vpn::Why::BadAddress(bad)),
        );
        let message = outcome.expect_err("a malformed address was not refused");
        assert!(message.contains("gr6..example.com"), "the sentence names the address: {message}");
        assert!(
            !message.contains("does not exist"),
            "a malformed address is not a dead name: {message}"
        );
        assert!(
            !message.contains("will not make it exist"),
            "the sentence sends him to the resolver setting: {message}"
        );
        assert!(message.contains("Edit the server"), "the sentence says what to do: {message}");
    }

    /// A server that accepts the connection and then says nothing must cost a
    /// deadline, not a wait.
    ///
    /// This is the shape of the freeze: with a tunnel that carried nothing, the
    /// address reading sat on a request with no timeout at all, and the window
    /// said "checking…" while the message loop was blocked. The fix is four
    /// deadlines on every WinHTTP session; this is the behaviour behind the
    /// source guard, measured against a listener that never answers.
    #[test]
    fn a_fetch_to_a_silent_server_fails_on_a_deadline() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
        let port = listener.local_addr().expect("an address").port();
        // accept and hold: a connection that is open and never answered
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for s in listener.incoming() {
                match s {
                    Ok(s) => held.push(s),
                    Err(_) => break,
                }
            }
        });
        let t0 = std::time::Instant::now();
        let r = v2rayrust::net::fetch_text_direct(&format!("http://127.0.0.1:{port}/"));
        let took = t0.elapsed().as_secs_f64();
        eprintln!("a fetch to a silent server returned {r:?} after {took:.1} s");
        assert!(r.is_err(), "a silent server answered: {r:?}");
        assert!(
            took < 25.0,
            "the fetch took {took:.1} s: a request with no deadline is what blocked the window"
        );
    }

}
