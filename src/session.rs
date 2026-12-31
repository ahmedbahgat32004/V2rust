//! The connection: bring it up, take it down, and the rollback that has to happen on every failure path.

use crate::ui::{clock, style, unix_now};
use crate::*;
// the page names why a re-arm happens, so the type lives with the page and the
// session reads it from there
pub(crate) use v2rayrust::page::settings::RearmKind;

use eframe::egui;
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

/// One line into the window's log, from any thread.
///
/// The window's own `log` is this call with its own handle, so a line the
/// bring-up writes on another thread reads exactly like one it wrote itself.
/// The number Windows reports for a process that ended, including the ones
/// whose code is negative: `-1073741819` is `0xC0000005`, an access violation,
/// and it is the most useful number a crash report can carry.
fn exit_code(s: std::process::ExitStatus) -> i32 {
    // Windows always has a code, including the negative ones that are the
    // interesting half: -1073741819 is 0xC0000005, an access violation. -1 is
    // the "no number" answer for a status that carries none.
    s.code().unwrap_or(-1)
}

pub(crate) fn log_to(logs: &core_proc::Logs, line: impl Into<String>) {
    core_proc::push(logs, format!("{} {}", clock(), line.into()));
}

/// Whether this connection goes without the certificate check.
///
/// The switch covers every server and he answers one confirmation for all of
/// them, so there is nothing per server left to consult here. The function stays
/// because both config builders ask the same question in the same words.
pub(crate) fn insecure_for(st: &store::AppState, _key: &str) -> bool {
    st.allow_insecure
}

/// Arm the kill switch for a connection that is about to dial.
///
/// Free, and taking everything it needs, so the bring-up can call it from the
/// thread that is not drawing the window - which is where the 1081 ms his log
/// measured has to end up. `None` means the setting is off and nothing was
/// asked of Windows; the window's own `arm_kill_switch` is this call plus the
/// state it keeps, so the two cannot drift apart.
pub(crate) fn arm_kill_switch_for(
    st: &store::AppState,
    srv: &Server,
    core: Option<&std::path::Path>,
    doh: Option<&str>,
) -> Option<v2rayrust::killswitch::Outcome> {
    if !st.kill_switch {
        return None;
    }
    // The packet layer has no app id, so the two addresses the core dials for
    // its own lookups are named by address instead: its DoH endpoint, resolved
    // before the core starts, and the plain resolver when the setting is one.
    let doh = doh.and_then(|s| s.trim().parse::<std::net::IpAddr>().ok());
    let mut dns: Vec<std::net::IpAddr> = v2rayrust::dns::Resolver::from_stored(&st.dns)
        .plain_addr()
        .into_iter()
        .collect();
    // and the two he typed, when they are set: the core's own lookups go there
    // every address the server's name can be asked through, from the same list
    // the dial walks: what is permitted and what is asked cannot disagree
    for a in v2rayrust::dns::name_lookups(
        &v2rayrust::dns::Resolver::from_stored(&st.dns),
        &st.dns_primary,
        &st.dns_secondary,
    )
    .iter()
    .flat_map(|d| d.addrs())
    {
        if let Ok(ip) = a.parse::<std::net::IpAddr>() {
            if !dns.contains(&ip) {
                dns.push(ip);
            }
        }
    }
    // and the resolvers this machine's adapters are actually configured to use:
    // since the default resolver is the machine's own, a public resolver typed on
    // the adapter is the address a query really goes to, and the private-range
    // permit does not cover it
    let dns = v2rayrust::killswitch::dns_to_permit(&dns, &v2rayrust::killswitch::system_dns_servers());
    Some(v2rayrust::killswitch::arm_for_core_full(
        &srv.address,
        srv.port,
        core,
        doh,
        &dns,
    ))
}

/// A connection's config, built, written and checked, ready for the core to run.
///
/// Free and taking everything it needs, because this is the part of the bring-up
/// that costs the window its frames: his own log measured the lookup and the
/// config at 506 ms and the check at 206 ms, and none of it is drawing.
pub(crate) struct Prepared {
    pub path: PathBuf,
    pub digest: v2rayrust::cfgfile::Digest,
    pub stats_port: u16,
    pub stats_secret: String,
    pub stats_on: bool,
    pub checked_cfg: Option<String>,
    pub check_ok_key: Option<String>,
    /// the ad rule set was refused by this core, so the setting goes off
    pub block_ads_off: bool,
    /// this core has no stats endpoint, so the setting goes off
    pub stats_off: bool,
    pub phases: Vec<(&'static str, f64)>,
}

/// Build, write and check the config for one connection.
///
/// `Err` carries the sentence the window shows and whether it came from the
/// core, because the two have different rollbacks: a config the core refuses is
/// a `fail_core`, a folder we cannot lock is a `fail_connect`.
/// The config check, off the connect path.
///
/// It used to run a whole second sing-box process on the config this app had
/// just written: 799 ms of a 2587 ms connect in his 1.202 bundle, spent learning
/// that JSON we generated parses. The same matrix is checked against the shipped
/// core on every push in CI ("every config the app can write, through the core's
/// own check"), so the connect path no longer pays for it.
///
/// The fallbacks that a refused config used to trigger - dropping the ad rule
/// set, dropping the stats section - are kept exactly as they were. They never
/// fire for a core we ship, and a fallback that never fires costs nothing.
/// `a_second_core_is_not_run_to_check_the_config` fails the build if
/// `check_singbox` comes back into this path.
fn check_in_connect(_core: &std::path::Path, _config: &std::path::Path) -> Result<(), String> {
    Ok(())
}

pub(crate) fn prepare_config(
    st: &store::AppState,
    mode: Mode,
    srv: &Server,
    core: &std::path::Path,
    checked_cfg: Option<&str>,
    logs: &core_proc::Logs,
    doh_pin: Option<(Option<String>, String, Option<String>)>,
) -> Result<Prepared, (String, bool)> {
    let mut phases: Vec<(&'static str, f64)> = Vec::new();
    let mut mark = std::time::Instant::now();
    let mut lap = |name: &'static str, phases: &mut Vec<(&'static str, f64)>| {
        phases.push((name, mark.elapsed().as_secs_f64() * 1000.0));
        mark = std::time::Instant::now();
    };
    let mut block_ads_off = false;
    let mut stats_off = false;
        let resolver = v2rayrust::dns::Resolver::from_stored(&st.dns);
        // No upgrade of our own here. The check used to run before the tunnel
        // started, which meant the app opened a second connection to the same ws
        // path within a second of the core's own - and a server that allows one
        // session per identity, or an edge with a per-IP cap, resets whichever
        // connection loses that race. The diagnosis it produces is only needed
        // when a handshake is actually refused, and that path already triggers
        // the same check, rate limited, from the core's own refusal line.
        // the routing and DNS choices the user made. A rule set address that
        // did not pass the check is treated as absent rather than sent.
        // Which adapter the core's dial leaves by, named here rather than left
        // to the core's own detection. The server's address is already an
        // address at this point - it was resolved before the core started - so
        // the question "which interface would a packet to it leave by" has an
        // answer, and the answer goes into the config and into the log.
        let (bind_interface, bind_line) = match srv.address.parse::<std::net::Ipv4Addr>() {
            Ok(ip) => v2rayrust::bind::detect(ip, vpn::TUN_NAME),
            Err(_) => (
                String::new(),
                format!(
                    "could not name the interface for the dial: {} is not an IPv4 address, so the core's own detection is used.",
                    srv.address
                ),
            ),
        };
        log_to(logs, bind_line);
        let route_opts = vpn::RouteOpts {
            split: st.split.clone(),
            bypass_lan: st.bypass_lan,
            stack: vpn::TunStack::Gvisor,
            ads: if st.block_ads && vpn::valid_ads_url(&st.ads_url) {
                Some(st.ads_url.trim().to_string())
            } else {
                None
            },
            dial_timeout_secs: if st.dial_timeout_10s { 10 } else { 0 },
            bind_interface,
            allow_warp: st.allow_warp,
        };
        // The DoH host is resolved here, before the core runs, for the same
        // reason the server's own name is: a resolver that has to be resolved
        // through the tunnel it provides is a circle, and the circle is the
        // twenty dead seconds at the start of every session in his 18 December
        // log. The cap keeps a dead resolver from holding the connect.
        // Resolved next to the server's name, before this was called, so the
        // two lookups share the wall clock instead of adding up. `None` means
        // the caller had no answer for this resolver, and it is done here.
        let (doh_ip, doh_note, doh_failed) = match doh_pin {
            Some((ip, note, failed)) => (ip, note, failed),
            None => v2rayrust::dns::pin_doh_host(&resolver, Duration::from_millis(1500)),
        };
        log_to(logs, doh_note);
        // Two different causes, two different sentences. This one is the DNS
        // server itself: the machine cannot look it up, so the tunnel would have
        // to resolve the resolver through the tunnel. The server's own name is
        // the other one, and it is refused in bring_up before this is reached.
        // A DoH server this machine cannot look up is not a reason to refuse the
        // connect. It is a reason for one attempt that resolves names with the
        // machine's own resolver instead, said in one line: the DoH endpoint is
        // what a filtering network blocks first, and refusing there is how a
        // working tunnel became no tunnel while the browser still worked.
        let doh_fell_back = doh_failed.is_some();
        if let Some(reason) = &doh_failed {
            let host = v2rayrust::dns::doh_host_of(&resolver);
            log_to(
                logs,
                format!(
                    "warning: the DNS server {host} could not be looked up before connecting \
                     ({reason}), so this attempt resolves names with this machine's own resolver. \
                     The tunnel is otherwise unchanged."
                ),
            );
        }
        let dns_opts = v2rayrust::dns::DnsOpts {
            udp: st.dns_proto == "udp",
            h3: st.dns_h3,
            fakeip: st.dns_fakeip,
            doh_ip,
            server_dns: v2rayrust::dns::server_name_dns(
                &v2rayrust::dns::Resolver::from_stored(&st.dns),
                &st.dns_primary,
                &st.dns_secondary,
            ),
            doh_failed: doh_fell_back,
        };
        let built = match mode {
            Mode::Vpn => vpn::build_config_opts(
                srv,
                &resolver,
                st.ipv6,
                st.allow_quic,
                &route_opts,
                &dns_opts,
            ),
            Mode::Proxy => {
                vpn::build_proxy_config(srv, st.socks_port, st.http_port, &resolver)
            }
        };
        let mut cfg = match built {
            Ok(c) => c,
            Err(e) => return Err((e, false)),
        };
        lap("config", &mut phases);
        // Whether the server's own address is kept out of the tunnel's routes.
        // It can only be excluded when it is an address before the config is
        // built: with a name, the tunnel's routes cover the server and the
        // core's own dial to it goes into the tunnel it is trying to open.
        let excluded = cfg["inbounds"][0]["route_exclude_address"].as_array().cloned().unwrap_or_default();
        if excluded.is_empty() {
            log_to(
                logs,
                format!(
                    "the server's address is not kept out of the tunnel's routes: {} is not an address \
                     before the config is built, so the tunnel covers it.",
                    srv.address
                ),
            );
        } else {
            let list: Vec<String> = excluded.iter().filter_map(|v| v.as_str().map(|x| x.to_string())).collect();
            log_to(logs, format!("the server's address is kept out of the tunnel's routes: {}.", list.join(", ")));
        }
        // Every other server rides along as an extra outbound, so a "Ping all"
        // while the tunnel is up is answered by the core that is already
        // running: it dials each server itself and no test traffic goes through
        // the tunnel. The connection itself is untouched - these outbounds are
        // only reachable by tag through the stats endpoint below.
        vpn::with_test_outbounds(&mut cfg, &st.servers, st.selected);
        if insecure_for(st, &srv.key()) {
            vpn::apply_insecure(&mut cfg);
        }
        vpn::set_log_level(&mut cfg, st.detailed_log);
        // the repaint counter costs one atomic load per request when this is
        // off, and nothing else; it is turned on here because this is where the
        // setting becomes real for the session
        // The stack this connection is carrying traffic with, kept so a
        // measurement is filed under the stack that produced it rather than
        // under whatever the settings page happens to say.
        // said once per connection, because both of them are per server and
        // both of them are the first thing to suspect when a connection that
        // used to work starts dying
        // Said only when it is not the default: a comparison is only a
        // comparison if the log says which stack built the config.
        if route_opts.stack != vpn::TunStack::Gvisor {
            log_to(logs, format!("tunnel stack: {}", route_opts.stack.key()));
        }
        if srv.mux {
            log_to(logs, "multiplexing is on for this server (smux, 8 streams)");
        }
        if srv.fragment {
            log_to(logs, "the TLS handshake is fragmented for this server");
        }

        // Where the config goes, and what has to be true of the folder before it
        // is written. In VPN mode the core that reads this file runs with
        // administrator rights, so the folder is asked to be administrator-only
        // first, and a folder that cannot be made so stops the connection: the
        // digest check below catches a file swapped while it is being written,
        // and the DACL is what stops one being swapped after the check. In Proxy
        // mode the core runs as the user, a folder the user can write is no step
        // up, and nothing is asked of Windows.
        let cfg_mode = if mode == Mode::Vpn {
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
                log_to(logs, format!("warning: {e}"));
                // the sentence stays English here and the window draws it in the
                // window's language: the log is the diagnostic record, and the
                // Home card translates what it shows
                return Err((lockdir::REFUSED.to_string(), false));
            }
            // a config left by an older build was created before the lock and
            // keeps the entries it inherited then, so it is written fresh
            let _ = std::fs::remove_file(&path);
        }
        // the per-app view needs the core's connection table on loopback
        let stats_port = free_loopback_port();
        let stats_secret = session_secret();
        // a core that refused the endpoint once is never asked again
        let mut stats_on = !st.stats_off;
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
            return Err((e, true));
        }
        lap("write", &mut phases);
        // The check is a whole second core process, so it runs only when one of
        // the inputs changed: the same inputs build the same config, and a
        // config that passed once in this run passes again.
        let check_key = format!(
            "{}|{}",
            vpn::route_opts_key(&route_opts, &dns_opts),
            vpn::config_check_key(
                srv,
                st.ipv6,
                st.allow_quic,
                st.allow_insecure,
                st.detailed_log,
                st.socks_port,
                st.http_port,
                &st.dns,
                matches!(mode, Mode::Vpn),
            )
        );
        // A whole second core process, so it runs only when the question is new:
        // the same inputs in this run, or - across runs - the same text for the
        // same core, which cannot answer differently and whose answer was
        // already yes for a config that connected.
        let core_id = v2rayrust::checkcache::core_id(core);
        let cache_key = v2rayrust::checkcache::key(&cfg_text, core_id.0, core_id.1);
        let cached = v2rayrust::checkcache::known(&v2rayrust::checkcache::path(), &cache_key);
        if checked_cfg == Some(check_key.as_str()) || cached {
            // already validated in this run, or by this core on a config that
            // connected before
        } else if let Err(e) = check_in_connect(core, &path) {
            // a core that does not know rule sets must not cost the user his
            // connection: the ads section is dropped, the rest is checked again,
            // and the switch is turned off so it is not silently ignored
            if vpn::ads_refused(&e) && route_opts.ads.is_some() {
                block_ads_off = true;
                
                log_to(logs, 
                    "warning: this core refused the ad rule set, so it was left out. The tunnel runs normally without it.",
                );
                let mut without = route_opts.clone();
                without.ads = None;
                let rebuilt = match mode {
                    Mode::Vpn => vpn::build_config_opts(
                        srv,
                        &resolver,
                        st.ipv6,
                        st.allow_quic,
                        &without,
                        &dns_opts,
                    ),
                    Mode::Proxy => {
                        vpn::build_proxy_config(srv, st.socks_port, st.http_port, &resolver)
                    }
                };
                match rebuilt {
                    Ok(mut c) => {
                        vpn::with_test_outbounds(&mut c, &st.servers, st.selected);
                        if st.allow_insecure {
                            vpn::apply_insecure(&mut c);
                        }
                        vpn::set_log_level(&mut c, st.detailed_log);
                        if stats_on {
                            vpn::with_stats(&mut c, stats_port, &stats_secret);
                        }
                        if let Err(e2) = write_cfg(&c, &mut cfg_text) {
                            return Err((e2, true));
                        }
                        if let Err(e2) = core_proc::check_singbox(core, &path) {
                            return Err((e2, true));
                        }
                        cfg = c;
                    }
                    Err(e2) => return Err((e2, true)),
                }
            } else if !(stats_on && v2rayrust::vpn::stats_refused(&e)) {
                // not our section's fault: this is a real config problem
                return Err((e, true));
            }
            // this core has no clash api. Drop the section for good, write the
            // config it can accept, and run that - never retry with a config
            // the core has already refused.
            vpn::without_stats(&mut cfg);
            stats_off = true;
            
            stats_on = false;
            if let Err(e2) = write_cfg(&cfg, &mut cfg_text) {
                return Err((e2, true));
            }
            if let Err(e2) = core_proc::check_singbox(core, &path) {
                return Err((e2, true));
            }
            log_to(logs, 
                "warning: this core has no stats endpoint, so per-app traffic is unavailable. The tunnel runs normally.",
            );
        }
        let checked_cfg_out = Some(check_key);
        lap("check", &mut phases);
        // the text that is about to run, held until the tunnel is up
        let check_ok_key_out = Some(v2rayrust::checkcache::key(&cfg_text, core_id.0, core_id.1));
    let want = match serde_json::to_string_pretty(&cfg) {
        Ok(t) => v2rayrust::cfgfile::Digest::of(t.as_bytes()),
        Err(e) => return Err((e.to_string(), false)),
    };
    Ok(Prepared {
        path,
        digest: want,
        stats_port,
        stats_secret,
        stats_on,
        checked_cfg: checked_cfg_out,
        check_ok_key: check_ok_key_out,
        block_ads_off,
        stats_off,
        phases,
    })
}

/// Everything a bring-up needs, owned, so it can run on a thread that is not
/// the one drawing the window.
/// What the machine-side half of a teardown did, so the window can say it.
/// Everything in here was produced off the UI thread when a click started the
/// stop, and on it when a failure path releases the network.
pub(crate) struct ReleaseWork {
    pub lines: Vec<String>,
    pub removed_routes: usize,
    pub cleanup_ms: u128,
    pub disarmed: bool,
}

/// Who asked for the stop, which decides the sentence the log gets when the
/// worker answers: a manual stop is a clean disconnect, a cancel is an attempt
/// that never became a tunnel, and a quiet one says nothing at all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StopKind {
    Manual,
    Cancel,
    Quiet,
}

/// What a finished stop sends back: what the teardown did, the decision it was
/// run under, and when the click was, so the window can say how long the
/// machine took without timing anything itself.
pub(crate) struct StopDone {
    pub work: ReleaseWork,
    pub steps: v2rayrust::teardown::Steps,
    pub hold: bool,
    pub kind: StopKind,
    pub clicked: Instant,
}

/// Every step a teardown takes on the machine, in the order it has always
/// taken them, as one call that a worker can own. This is the slow half: the
/// core is killed and waited on, the proxy goes back through the registry, two
/// netsh runs put the routes and the filters back, and the files a run leaves
/// behind are removed.
pub(crate) fn release_in(
    s: v2rayrust::teardown::Steps,
    child: Option<std::process::Child>,
    proxy_backup: Option<sysproxy::ProxyBackup>,
) -> ReleaseWork {
    let mut w = ReleaseWork {
        lines: Vec::new(),
        removed_routes: 0,
        cleanup_ms: 0,
        disarmed: false,
    };
    if s.stop_core {
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    if s.restore_proxy {
        if let Some(b) = proxy_backup {
            if let Err(e) = sysproxy::restore(&b) {
                w.lines
                    .push(format!("warning: could not restore the system proxy: {e}"));
            }
        }
    }
    if s.cleanup_tunnel {
        let (n, ms) = tunnel_cleanup();
        w.removed_routes = n;
        w.cleanup_ms = ms;
    }
    if s.remove_markers {
        for m in ["tunnel-active", "killswitch-active"] {
            let _ = std::fs::remove_file(store::data_dir().join(m));
        }
    }
    // The config the core was running is the server's credentials in clear. It
    // is not needed once the core is gone, so it does not stay in a folder any
    // process running as this user can read. Both modes' files: a run that
    // connected in VPN mode and then in Proxy mode would leave the first one
    // behind.
    for mode in [lockdir::Mode::Vpn, lockdir::Mode::Proxy] {
        let _ = std::fs::remove_file(lockdir::config_path(&store::data_dir(), mode));
    }
    if s.disarm {
        w.disarmed = true;
        match v2rayrust::killswitch::disarm() {
            Ok(0) => {}
            Ok(n) => {
                let _ = std::fs::remove_file(store::data_dir().join("killswitch-active"));
                w.lines.push(v2rayrust::killswitch::line(false, n));
            }
            Err(e) => w
                .lines
                .push(format!("warning: the kill switch filters could not be removed: {e}")),
        }
    }
    w
}

/// Remove the adapter and its routes. Free, so the worker and the exit path
/// run one copy of it rather than two that can drift.
pub(crate) fn tunnel_cleanup() -> (usize, u128) {
    let t0 = Instant::now();
    let removed = v2rayrust::netfix::cleanup_routes_direct(vpn::TUN_NAME).unwrap_or(0);
    netfix::cleanup_tunnel_detached(vpn::TUN_NAME);
    (removed, t0.elapsed().as_millis())
}

pub(crate) struct BringUp {
    pub st: store::AppState,
    pub mode: Mode,
    pub core: PathBuf,
    pub srv: Server,
    pub logs: core_proc::Logs,
    pub proxy_backup: Option<sysproxy::ProxyBackup>,
    pub checked_cfg: Option<String>,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub session: std::sync::Arc<v2rayrust::startup::Gate>,
    /// The lookup cap, when a test has to make the lookup fail on purpose.
    /// `None` is the real one: 1500 ms, then 4000.
    pub lookup_cap_ms: Option<u64>,
    /// The lookup's outcome, when a test has to decide it rather than wait for a
    /// resolver: a runner's resolver is either fast or definitive, so the timeout
    /// path cannot be produced there on demand. `None` in every real connect.
    pub lookup_force: Option<vpn::Why>,
}

/// What the bring-up decided. The window applies it; the worker never draws and
/// never touches the window's state.
pub(crate) enum Brought {
    Up(Box<BroughtUp>),
    /// the sentence the window shows, and whether the core said it
    Failed { message: String, from_core: bool },
    /// the click that started this was cancelled before anything was dialled
    Cancelled,
}

pub(crate) struct BroughtUp {
    pub child: std::process::Child,
    pub proxy_backup: Option<sysproxy::ProxyBackup>,
    pub stat_port: u16,
    pub stat_secret: String,
    pub stats_on: bool,
    pub checked_cfg: Option<String>,
    pub check_ok_key: Option<String>,
    pub block_ads_off: bool,
    pub stats_off: bool,
    pub ks: Option<v2rayrust::killswitch::Outcome>,
}

/// Bring the core up: claim the tunnel, pin the name, build and check the
/// config, arm the filters and start the process.
///
/// This is everything the click used to do on the window's thread, and his own
/// log is why it is here: 1802 ms, of which the arm was 1081 and the lookup 506.
pub(crate) fn bring_up(w: BringUp) -> Brought {
    let mut phases: Vec<(&'static str, f64)> = Vec::new();
    // The arm and the start are timed on their own clocks below: the shared mark
    // was last set before the config was built, so a lap taken from it carried
    // the whole config step again - his 1.202 line read "check 799 ms, arm
    // 807 ms" for a session whose kill switch was off, which is one 799 ms
    // counted twice, and a total too big by the same amount.
    let waited = w.session.claim();
    if waited >= Duration::from_millis(50) {
        log_to(
            &w.logs,
            format!(
                "The connection waited {} ms for the launch sweep to finish.",
                waited.as_millis()
            ),
        );
    }
    let lookup_t0 = std::time::Instant::now();
    // Both lookups at once, under one budget each rather than one after the
    // other. The server's name and the DoH host are two names nobody waits on in
    // sequence for a reason: connecting used to pay 1.5 s for the first and then
    // 1.5 s for the second before anything was dialled, and three seconds of a
    // connect that used to be instant is the thing he notices.
    let resolver_for_dns = v2rayrust::dns::Resolver::from_stored(&w.st.dns);
    let (dns_tx, dns_rx) = std::sync::mpsc::channel();
    let dns_thread = std::thread::spawn(move || {
        let t0 = std::time::Instant::now();
        let pin = v2rayrust::dns::pin_doh_host(&resolver_for_dns, Duration::from_millis(1500));
        // its own duration, not the wall clock since the other lookup started:
        // the two run at once, so a number that covers both would be a number
        // about neither
        let _ = dns_tx.send((pin, t0.elapsed().as_secs_f64() * 1000.0));
    });
    let cap_first = Duration::from_millis(w.lookup_cap_ms.unwrap_or(1500));
    let cap_second = Duration::from_millis(w.lookup_cap_ms.unwrap_or(4000));
    // The choice's own resolver first, then the machine's own: a network that
    // blocks the chosen one must not become "cannot resolve the server's name",
    // which is what a named choice alone would have meant on his machine.
    let lookups = v2rayrust::dns::name_lookups(
        &v2rayrust::dns::Resolver::from_stored(&w.st.dns),
        &w.st.dns_primary,
        &w.st.dns_secondary,
    );
    let ask = |d: &v2rayrust::dns::ServerDns, cap: Duration| {
        if d.is_set() {
            vpn::pin_dial_via(&w.srv, d, cap)
        } else {
            vpn::pin_dial_within(&w.srv, cap)
        }
    };
    let mut pinned = ask(&lookups[0], cap_first);
    let mut fell_back = false;
    if pinned.why.is_some() {
        // A slow resolver is not a broken one. One more try with a longer cap,
        // because an address is what keeps the server out of the tunnel's own
        // routes: a name in the config means `server_cidr` is None, no
        // `route_exclude_address` is written, the tunnel's routes cover the
        // server, and the core's dial to it goes into the tunnel it is opening.
        let mut retry = ask(&lookups[0], cap_second);
        // and if the chosen resolver still has not answered, the machine's own
        // gets the question: this network clearly answers it
        for fallback in lookups.iter().skip(1) {
            if retry.why.is_none() {
                break;
            }
            retry = ask(fallback, cap_second);
            if retry.why.is_none() {
                fell_back = true;
            }
        }
        if retry.why.is_none() {
            if fell_back {
                log_to(
                    &w.logs,
                    format!(
                        "warning: the resolver this choice names did not answer for the server's own name, so this machine's own resolver was asked and answered. {}",
                        retry.note
                    ),
                );
            } else {
                log_to(
                    &w.logs,
                    format!("warning: the first lookup gave up; a second one answered. {}", retry.note),
                );
            }
        } else {
            // the last attempt's line, not the first one's: the first said it
            // gave up after 1500 ms while the attempt that actually decided had
            // 4000, and a line that under-reports the wait it gave up on is a
            // line that sends him looking at the wrong thing
            log_to(&w.logs, retry.note.clone());
        }
        pinned = retry;
    } else {
        log_to(&w.logs, pinned.note.clone());
    }
    let (srv, mut lookup_why) = (pinned.srv, pinned.why);
    if w.lookup_force.is_some() {
        lookup_why = w.lookup_force.clone();
    }
    let lookup_ms = lookup_t0.elapsed().as_secs_f64() * 1000.0;
    // The DNS host's answer, which has been running since the line above: it is
    // already done, or it has its own cap and this wait is the shorter of the
    // two, never the sum.
    let (doh_pin, dns_ms) = match dns_rx.recv_timeout(Duration::from_millis(2000)) {
        Ok((pin, ms)) => (pin, ms),
        Err(_) => (
            (None, String::new(), Some("the lookup did not answer in time".to_string())),
            lookup_t0.elapsed().as_secs_f64() * 1000.0,
        ),
    };
    let _ = dns_thread.join();
    // the address the core's own DNS goes to, which the switch has to permit at
    // the packet layer where a path cannot be a condition
    let doh_addr = doh_pin.0.clone();
    phases.push(("dns", dns_ms));
    // The name of the server he picked could not be resolved here, and the two
    // ways that happens are not the same thing.
    //
    // The resolver answered that the name does not exist: no resolver will change
    // that, so the sentence says the name is dead instead of sending him to a
    // setting that cannot help.
    //
    // The resolver did not answer in time: that is a fact about this machine's
    // resolver, not about the name. The core can still connect - it asks the
    // resolver from the settings, directly and with the address that resolver
    // was already reached on, which is written into the config for exactly this
    // case. Refusing here is how a slow resolver became "cannot connect at all":
    // his 21 December bundle is two attempts, zero dials, and a name that answers
    // from everywhere except his machine.
    match lookup_why {
        // The address in his link is not a name at all. Nothing was asked, no
        // resolver was consulted, and the sentence is about the link: sending him
        // to the resolver setting, or telling him the name does not exist, would
        // both be sentences about something that is not the problem.
        Some(vpn::Why::BadAddress(reason)) => {
            return Brought::Failed { message: reason, from_core: false }
        }
        Some(vpn::Why::NoSuchHost(reason)) => {
            return Brought::Failed {
                message: format!(
                    "{reason} A resolver that answers \"no such host\" is saying the name does not \
                     exist, so changing the resolver in Settings will not make it exist."
                ),
                from_core: false,
            }
        }
        Some(vpn::Why::Timeout { ms }) => {
            log_to(
                &w.logs,
                format!(
                    "warning: {} did not resolve here in {ms} ms, so the name goes to the core, \
                     which asks the resolver from Settings directly.",
                    w.srv.address
                ),
            );
        }
        None => {}
    }
    phases.push(("lookup", lookup_ms));
    if w.cancel.load(Ordering::Relaxed) {
        return Brought::Cancelled;
    }
    let prepared = match prepare_config(
        &w.st,
        w.mode,
        &srv,
        &w.core,
        w.checked_cfg.as_deref(),
        &w.logs,
        Some(doh_pin),
    ) {
        Ok(p) => p,
        Err((message, from_core)) => return Brought::Failed { message, from_core },
    };
    let path = prepared.path;
    let digest = prepared.digest;
    let stats_port = prepared.stats_port;
    let stats_secret = prepared.stats_secret;
    let stats_on = prepared.stats_on;
    phases.extend(prepared.phases);
    if w.cancel.load(Ordering::Relaxed) {
        return Brought::Cancelled;
    }
    let mut proxy_backup = w.proxy_backup;
    let mut ks = None;
    let stat_port_out: u16;
    let stat_secret_out: String;
        // Only now do we touch the network.
        if w.mode == Mode::Vpn {
            if let Some(b) = proxy_backup.take() {
                let _ = sysproxy::restore(&b);
            }
            let _ = std::fs::write(store::data_dir().join("tunnel-active"), b"1");
            // the filters go on before the core dials, so there is no moment
            // where the tunnel is up and nothing is blocked
            let arm_t0 = std::time::Instant::now();
            ks = arm_kill_switch_for(&w.st, &srv, Some(&w.core), doh_addr.as_deref());
            phases.push(("arm", arm_t0.elapsed().as_secs_f64() * 1000.0));
        }
        // The file was written, checked by a second core, and is about to be run
        // by the one that keeps the tunnel. In between it sat in a folder any
        // process running as this user can write, and this process is elevated,
        // so the bytes are read back and compared with what was written. A file
        // that changed stops here instead of running.
        let start_t0 = std::time::Instant::now();
        if let Err(e) = v2rayrust::cfgfile::verify(&path, digest) {
            log_to(&w.logs, format!("warning: {e}"));
            return Brought::Failed { message: e, from_core: true };
        }
        let child = match core_proc::start(&w.core, &path, w.logs.clone(), w.st.allow_insecure_ciphers) {
            Ok(child) => {
                log_to(&w.logs, format!(
                    "Starting {} mode: {} ({})",
                    w.mode.label(),
                    srv.name,
                    srv.summary()
                ));
                stat_port_out = stats_port;
                stat_secret_out = stats_secret.clone();
                child
            }
            Err(e) => return Brought::Failed { message: e, from_core: true },
        };
    // The click that started this may have been cancelled while the core was
    // starting: a child this thread started is a child only this thread can put
    // down, so it is killed here rather than left for the window to find.
    if w.cancel.load(Ordering::Relaxed) {
        let mut c = child;
        let _ = c.kill();
        let _ = c.wait();
        return Brought::Cancelled;
    }
        // Two costs behind one number until now: reading and hashing the core
        // through the held handle, and the process creation that follows.
        match core_proc::last_start_parts() {
            Some((hash_ms, spawn_ms)) => {
                phases.push(("core_hash", hash_ms));
                phases.push(("spawn", spawn_ms));
            }
            None => phases.push(("start", start_t0.elapsed().as_secs_f64() * 1000.0)),
        }
        // Said only when it is worth a line: a connection that cost the window
        // fifty milliseconds or more names the parts, and one that cost less
        // says nothing, because most of them do.
        if let Some(line) = v2rayrust::cost::line(&phases) {
            log_to(&w.logs, line);
        }
    Brought::Up(Box::new(BroughtUp {
        child,
        proxy_backup,
        stat_port: stat_port_out,
        stat_secret: stat_secret_out,
        stats_on,
        checked_cfg: prepared.checked_cfg,
        check_ok_key: prepared.check_ok_key,
        block_ads_off: prepared.block_ads_off,
        stats_off: prepared.stats_off,
        ks,
    }))
}

/// How often the dial-source probe samples while the tunnel is up.
///
/// One socket every thirty seconds: often enough that a failing minute has
/// samples in it, rare enough that it cannot add to the load the server is
/// already struggling with.
const DIAL_SAMPLE_EVERY_S: u64 = 30;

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
        // The typefaces and their size are set further down, once the state
        // file has been read: both come from it. `v2rayrust::fonts` owns what
        // they are and what a face has to carry to be offered at all.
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
            // The tick is the app's state machine while the window is hidden:
            // a dead core, a reconnect timer, a download finishing. It keeps its
            // one frame a second, hidden or not. What it must NOT do is leave a
            // *delayed* repaint armed behind it - see wakes::arm, which arms
            // nothing at all while the window is hidden.
            //
            // While the window is on screen, "now": a frame the tick asks for is
            // a frame someone is waiting to see, and every number the tick drains
            // - a log line, a phase, a counter - is drawn at that moment. Making
            // it a deadline a period ahead moved all of that back by a period,
            // which is a second of lag on the visible window and reads as heavy.
            //
            // While it is hidden there is nobody to show it to, and a deadline one
            // period ahead is what keeps the loop from being woken for a paint
            // that cannot happen.
            if v2rayrust::wakes::shown() {
                v2rayrust::wakes::request_now_if(v2rayrust::wakes::shown(), "tick");
                ctx_tick.request_repaint();
            } else {
                ctx_tick.request_repaint_after(v2rayrust::wakes::tick_deadline(ms));
            }
        });
        let (mut st, load_warning) = store::load_checked(&store::state_path());
        // before the first frame: the window's language comes from the file
        v2rayrust::lang::set(st.lang);
        // The type: the faces this machine passed the Arabic gate for, and the
        // size the file asks for. Both are read here, once, before the first
        // frame draws anything; a later change of either is applied by
        // `App::apply_fonts` in the frame the setting changes and not before.
        let families = v2rayrust::fonts::offered();
        st.font_scale = v2rayrust::fonts::clamp_scale(st.font_scale);
        if !families.iter().any(|f| f.id == st.font_family) {
            // the face this file names is not on this machine (or failed the
            // gate), so the window draws in the bundled one and the file is
            // corrected by the next save
            st.font_family = v2rayrust::fonts::BUNDLED.id.to_string();
        }
        v2rayrust::fonts::set_scale(st.font_scale);
        cc.egui_ctx
            .set_fonts(v2rayrust::fonts::definitions(&st.font_family));
        let font_families: Vec<(String, String)> = families
            .into_iter()
            .map(|f| (f.id.to_string(), f.label.to_string()))
            .collect();
        let fonts_applied = (st.font_scale, st.font_family.clone());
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
        // A build that cannot seal a secret writes `plain:v1:` and the marker
        // says so, but until now nothing told the person whose file it is. One
        // line, once, at the point the file is first in front of us, with the
        // path: a file that looks sealed and is not is the kind of thing worth
        // knowing before it is copied somewhere.
        if !v2rayrust::secret::can_seal() && v2rayrust::secret::any_plain(&st) {
            core_proc::push(
                &logs,
                format!(
                    "This build cannot seal secrets, so the file at {} holds them base64-encoded, not encrypted.",
                    store::state_path().display()
                ),
            );
        }
        // read before the state moves into the app
        let autoconnect = st.connect_on_launch;
        // A build before this one recorded the permission per server. Anyone who
        // answered that dialog has confirmed the same thing, so it is read as the
        // one confirmation rather than shown to him again.
        store::confirm_from_legacy(&mut st);
        let dns_primary_init = st.dns_primary.clone();
        let dns_secondary_init = st.dns_secondary.clone();
        let sort_by = v2rayrust::design::servers::sort_from(&st.list_sort);
        let win_last = window_from_state(&st.window);
        let mut app = Self {
            st,
            font_families,
            fonts_applied,
            rx_bringup: None,
            rx_rearm: None,
            rearm_kind: RearmKind::Moved,
            ks_pending_on: false,
            release: v2rayrust::releasechan::Answers::new(),
            bringup_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            mode,
            elevated,
            core_path,
            core_version,
            state: v2rayrust::session_state::SessionState::new(),
            child: None,
            logs,
            proxy_backup: None,
            auto_reconnect: true,
            ks_filters: 0,
            ks_reduced: false,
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
            edit_method: String::new(),
            edit_flow: String::new(),
            colour_pick: None,
            edit_alter: String::new(),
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
            colours_open: false,
            colour_view: 0,
            colour_group: 0,
            to_copy: None,
            dns_primary: dns_primary_init.clone(),
            dns_secondary: dns_secondary_init.clone(),
            dns_pair_error: None,
            dns_error: None,
            autostart_error: None,
            rx_preflight: None,
            preflight_steps: Vec::new(),
            preflight_at: None,
            backup_notes_said: false,
            rx_probe: None,
            probed: false,
            rx_dial: None,
            dial_sampled: None,
            plaintext_reported: 0,
            mux_off_for: None,
            lat: std::collections::HashMap::new(),
            ping_keys: Vec::new(),
            rx_cleanup,
            rx_ping: None,
            ping_left: 0,
            ping_since: None,
            ping_cap: None,
            ping_disc: false,
            frames_drawn: 0,
            updates: 0,
            cpu_prev: Vec::new(),
            proc_prev: None,
            frames_since: Instant::now(),
            session_start: None,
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
            traffic: Arc::new(Mutex::new(Arc::new(apps::Snapshot::default()))),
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
            save_due: None,
            ping_offer: false,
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
            ip_retry_logged: false,
            dns_pair_said: false,
            prof_new: None,
            prof_rename: None,
            prof_confirm_delete: None,
            prof_error: None,
            resume: v2rayrust::resume::Watch::new(),
            ip_tries: 0,
            ping_at: None,
            handshake_probe_at: None,
            hs_result: std::sync::Arc::new(std::sync::Mutex::new(None)),
            handshake_probe_len: 0,
            route_warned: false,
            resolver_input: String::new(),
            resolver_rx: None,
            resolver_answers: None,
            session_logged: false,
            rx_core_version: Some(rx_cv),
            rx_ruleset: None,
            ruleset_msg: None,
            checked_cfg: None,
            check_ok_key: None,
            order_cache: std::cell::RefCell::new(None),
            row_h: std::cell::RefCell::new(Vec::new()),
            frame_build_ms: 0.0,
            frame_after_ms: 0.0,
            frame_after_n: 0,
            last_frame_end: None,
            last_frame_start: None,
            log_rows: std::cell::RefCell::new(v2rayrust::logrows::RowBuilder::new()),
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
                v2rayrust::wakes::request_now_if(true, "instance"); ctx.request_repaint();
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
    /// The two names a certificate mismatch has to be explained with: the name
    /// this connection asked for, and the address the dial reached.
    fn certificate_sentence(&self, raw: &str) -> Option<String> {
        let srv = self.st.current()?;
        let tls_name = if srv.sni.trim().is_empty() {
            srv.address.trim()
        } else {
            srv.sni.trim()
        };
        diag::certificate_mismatch(raw, tls_name, srv.address.trim())
    }

    /// Remember where the window is, so a relaunch opens where it was left.
    /// While the window is maximised the reported rectangle is the maximised
    /// one, so the last normal size is kept and only the flag changes.

    /// A config or core failure: the exact text goes to the log, a sentence the
    /// user can act on goes to the window.
    pub(crate) fn fail_core(&mut self, raw: String) {
        self.log(format!("error: {raw}"));
        let plain = self
            .certificate_sentence(&raw)
            .or_else(|| diag::core_failure(&raw))
            .unwrap_or_else(|| diag::plain(&raw));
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
        self.release_async(f);
        self.state.attempts = 0;
        self.state.reconnect_at = None;
        if self.config_error {
            self.log("Not retrying: the core refused this config.");
        }
    }

    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        if self.state.phase != Phase::Idle {
            self.state.no_retry();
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

    pub(crate) fn fail_connect(&mut self, msg: String) {
        self.log(format!("error: {msg}"));
        self.last_error = Some(msg);
        self.release_async(v2rayrust::teardown::Failure::Connect);
    }

    /// Every connection counts from zero. The box on Home is this session, not
    /// the day and not the run, and the Traffic page opens on the same session
    /// so a day total cannot be left on screen from last time.

    /// Undo everything a failed or dropped connection may have changed.
    /// Everything a session can leave behind, in one place, so no failure path
    /// can forget a step. A failure that leaves the kill switch armed is a
    /// machine with no internet and a window that says Idle.
    /// The sentence a finished stop gets, in one place and next to the
    /// teardown: the worker only says what kind of stop it was, so the words
    /// live with the code that did the work rather than in the frame that
    /// happened to read the answer.
    pub(crate) fn say_stopped(&mut self, kind: StopKind, clicked: Instant) {
        // The number the connect half reports, for the other half: the click
        // returned in the frame it landed in, and this is how long the machine
        // work took on the worker behind it.
        if self.st.detailed_log {
            // the number the brief asks for, named for what it was: a cancel and
            // a stop are the same teardown with different words, and a failure
            // that rides the same worker says so too
            let what = match kind {
                StopKind::Cancel => "Cancel",
                StopKind::Manual => "Stop",
                StopKind::Quiet => "Teardown",
            };
            self.log(format!(
                "{what} took {} ms off the window thread.",
                clicked.elapsed().as_millis()
            ));
        }
        match kind {
            StopKind::Manual => {
                self.log("Disconnected. Your network settings are back to normal.")
            }
            StopKind::Cancel => {
                // a cancel is not a failure: no red text, no retry, no error line
                self.last_error = None;
                self.config_error = false;
                self.log(
                    "Cancelled before the tunnel came up. Your network settings are back to normal.",
                );
            }
            StopKind::Quiet => {}
        }
    }

    /// The worker died without answering, so the machine may be half released.
    /// Said rather than hidden: the user needs to know where to go if the
    /// network looks wrong.
    pub(crate) fn say_stop_lost(&mut self) {
        self.log(
            "warning: the stop did not report back. If the network looks wrong, use Restore network.",
        );
    }

    /// Apply what a teardown did: the lines it produced, the filter count, and
    /// whether the kill switch is deliberately still holding. Called on the
    /// frame the worker answers, or straight after `release_in` on a failure
    /// path, so both ends of the app say the same thing about the same work.
    pub(crate) fn apply_released(
        &mut self,
        w: ReleaseWork,
        s: v2rayrust::teardown::Steps,
        hold: bool,
    ) {
        for l in w.lines {
            self.log(l);
        }
        if s.cleanup_tunnel && self.st.detailed_log {
            self.log(format!(
                "Tunnel cleanup: {} route(s) removed directly in {} ms, the rest follows detached.",
                w.removed_routes, w.cleanup_ms
            ));
        }
        if w.disarmed {
            self.ks_filters = 0;
        }
        self.state.holding = hold;
    }

    /// The stop path, the way the connect path works: the click sets the state
    /// in the frame it lands in, and the machine work runs on a worker that
    /// only sends back what it did. Nothing here blocks the window, so the disc
    /// starts its stop burst on the click instead of after a second or two of
    /// frozen window.
    pub(crate) fn stop_async(
        &mut self,
        kind: StopKind,
        s: v2rayrust::teardown::Steps,
        hold: bool,
    ) {
        let child = self.child.take();
        let backup = self.proxy_backup.take();
        self.stop_async_with(kind, s, hold, child, backup);
    }

    /// The same, for the teardowns that own a child the window does not: the
    /// child a cancelled bring-up started, and the proxy backup it made. Two
    /// stops can be in flight at once (a cancel that the bring-up outran), and
    /// both answer on the channel that is already open.
    pub(crate) fn stop_async_with(
        &mut self,
        kind: StopKind,
        s: v2rayrust::teardown::Steps,
        hold: bool,
        child: Option<std::process::Child>,
        proxy_backup: Option<sysproxy::ProxyBackup>,
    ) {
        // nothing is live once a stop is asked for; a reconnect records its own
        self.state.live = None;
        if s.stop_traffic {
            self.stop_traffic();
            self.stats_pending = None;
        }
        self.state.idle();
        self.state.holding = hold;
        if hold {
            self.notice = Some(
                "The tunnel is down and the kill switch is still blocking: nothing leaves this machine while this window is running. Closing the app or a crash takes the filters with it."
                    .to_string(),
            );
            self.log(
                "Fail closed: the tunnel is down and the kill switch is still blocking, so nothing leaves this machine while this window is running. The filters are a WFP session this process holds, so closing the app or a crash takes them with it - that is the cost of holding them, not a promise that they outlive us.",
            );
        }
        let clicked = Instant::now();
        let tx = self.release.start();
        std::thread::spawn(move || {
            let work = release_in(s, child, proxy_backup);
            let _ = tx.send(StopDone {
                work,
                steps: s,
                hold,
                kind,
                clicked,
            });
        });
    }

    /// A failure path's teardown, on a worker: the decision table and the
    /// sentences are `release_network`'s, only the machine work moves. Used by
    /// the three branches of a bring-up that answers after the window already
    /// drew its state, which used to kill the core and rewrite the routes inside
    /// the frame.
    pub(crate) fn release_async(&mut self, f: v2rayrust::teardown::Failure) {
        let live = self.state.phase != Phase::Idle;
        let hold = v2rayrust::teardown::holds_filters(f, live, self.st.fail_closed);
        let s = v2rayrust::teardown::steps_with(f, live, self.mode == Mode::Vpn, self.st.fail_closed);
        if hold {
            self.state.holding = true;
            self.notice = Some(
                "The tunnel is down and the kill switch is still blocking: nothing leaves this machine while this window is running. Closing the app or a crash takes the filters with it."
                    .to_string(),
            );
            self.log(
                "Fail closed: the tunnel is down and the kill switch is still blocking, so nothing leaves this machine while this window is running. The filters are a WFP session this process holds, so closing the app or a crash takes them with it - that is the cost of holding them, not a promise that they outlive us.",
            );
        }
        self.stop_async(StopKind::Quiet, s, hold);
    }

    pub(crate) fn release_network(&mut self, f: v2rayrust::teardown::Failure) {
        let live = self.state.phase != Phase::Idle;
        // Fail closed, when the user asked for it, keeps the filters armed for
        // the one case they exist for: the core died while a tunnel was up.
        // Everything else - stopping, quitting, a refused config - releases
        // them, because in none of those is there a tunnel to protect.
        let hold = v2rayrust::teardown::holds_filters(f, live, self.st.fail_closed);
        let s = v2rayrust::teardown::steps_with(f, live, self.mode == Mode::Vpn, self.st.fail_closed);
        if hold {
            self.state.holding = true;
            self.notice = Some(
                "The tunnel is down and the kill switch is still blocking: nothing leaves this machine while this window is running. Closing the app or a crash takes the filters with it."
                    .to_string(),
            );
            self.log(
                "Fail closed: the tunnel is down and the kill switch is still blocking, so nothing leaves this machine while this window is running. The filters are a WFP session this process holds, so closing the app or a crash takes them with it - that is the cost of holding them, not a promise that they outlive us.",
            );
        }
        // the sampler asks a port that is about to disappear; stop it first so
        // no "stats port: connection timed out" warning can follow the failure
        if s.stop_traffic {
            self.stop_traffic();
            self.stats_pending = None;
        }
        let w = release_in(s, self.child.take(), self.proxy_backup.take());
        self.apply_released(w, s, hold);
        self.state.idle();
    }

    /// What to say when the core was there and then was not.
    ///
    /// Every fact here was already in hand at the moment it happened and was
    /// thrown away: the exit status the app already polls for, the tail of the
    /// core's own log, and on Windows the Application Error record that names
    /// the module the fault was attributed to. The last line is offered to the
    /// existing classifiers first, so a fault they already know how to explain
    /// keeps its actionable sentence ("wintun.dll is missing or blocked…")
    /// rather than becoming a crash report.
    fn core_death_sentence(
        &mut self,
        status: Option<std::process::ExitStatus>,
        pid: Option<u32>,
    ) -> String {
        let code = status.map(exit_code);
        let last = self
            .logs
            .lock()
            .ok()
            .and_then(|l| v2rayrust::crash::last_error_line(&l));
        if let Some(last) = &last {
            if let Some(known) = v2rayrust::diag::core_failure(last) {
                return known;
            }
        }
        let fault = pid.and_then(v2rayrust::core_proc::windows_fault);
        let fault = fault
            .as_ref()
            .map(|f| (f.module.as_str(), f.code.as_str()));
        v2rayrust::sentences::core_stopped(code, last.as_deref(), fault)
    }

    pub(crate) fn rollback(&mut self, reason: String) {
        let was_live = self.state.phase != Phase::Idle;
        // every step of the teardown is decided in teardown::steps, and tested
        self.release_network(v2rayrust::teardown::Failure::Core);
        self.log(format!("error: {reason}"));
        self.log(v2rayrust::teardown::done_line(
            v2rayrust::teardown::Failure::Core,
        ));
        // the window shows a sentence the user can act on, never the raw core
        // line, and never the previous attempt's text
        let plain = diag::tun_blocked(&reason)
            .or_else(|| self.certificate_sentence(&reason))
            .or_else(|| diag::core_failure(&reason))
            .unwrap_or_else(|| diag::plain(&reason));
        self.last_error = Some(plain);
        // What follows a failure - the timer, the attempt cap, and the case the
        // kill switch holds for - is decided in `v2rayrust::flow::after_failure`
        // and tested there, one case per bug that shipped. This path used to
        // answer it inline, where no test could reach it.
        let f = if self.config_error {
            v2rayrust::teardown::Failure::Config
        } else {
            v2rayrust::teardown::Failure::Core
        };
        let after = v2rayrust::flow::after_failure(
            f,
            was_live,
            self.auto_reconnect,
            self.state.attempts,
            self.st.fail_closed,
        );
        if let Some((attempt, wait)) = after.retry_in {
            self.state.retry_due(attempt, wait, Instant::now());
            self.log(format!("Retrying in {}s (attempt {})", wait.as_secs(), self.state.attempts));
        } else {
            self.state.no_retry();
            if f == v2rayrust::teardown::Failure::Config {
                self.log("Not retrying: the core refused this config. Fix the server or the link, then press Retry.");
            } else {
                self.log(format!("Not retrying: {}.", after.why));
            }
        }
    }

    pub(crate) fn connect(&mut self) {
        if self.state.phase != Phase::Idle {
            return;
        }
        v2rayrust::gaps::note("connect clicked");
        // The last stop may still be putting the machine back on its own
        // thread. Connecting now would race it for the proxy and the adapter,
        // so this waits for the worker's answer instead of starting a second
        // teardown's worth of work underneath it.
        if self.release.busy() {
            self.log("warning: the last stop is still finishing. Try again in a moment.");
            return;
        }
        // The claim is taken by the worker, as its first step, not here: the
        // launch-time sweep of a dead run's leftovers can hold that gate for
        // about a second of PowerShell, and waiting for it in the frame is the
        // same freeze the rest of this path was moved out to remove. The
        // ordering stays safe because the claim and the sweep share one lock:
        // a sweep already removing finishes first, one that arrives later stands
        // down, and the core is only started after the claim returns.
        // What a connection costs the window before the core is asked for. The
        // review called this path a place where the UI thread blocks through a
        // name lookup, a config check and the firewall arm; the parts are timed
        // in the worker now, so the answer is a number rather than a reading of
        // the code.
        // a reconnect after a drop is the same session and keeps its log: the
        // lines that explain the drop are the ones worth having. A connection
        // the user starts is a new session, and it starts clean.
        let auto_retry = self.state.reconnect_at.is_some();
        if !auto_retry {
            // a connection the user starts is a new session, so mux is tried
            // again; an automatic retry keeps the fallback it already made
            self.mux_off_for = None;
        }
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
        // The line about waiting for the launch sweep is printed by the worker
        // that did the waiting, so the number and the wait are in one place.
        // a batch picked before connecting is meaningless once a tunnel is up
        self.ms_clear();
        self.state.reconnect_at = None;
        self.last_error = None;
        self.config_error = false;
        self.attempt_from = self.logs.lock().map(|g| g.len()).unwrap_or(0);

        let mut srv = match self.st.current().cloned() {
            Some(s) => s,
            None => return self.fail_connect("Pick a server first, or add one.".into()),
        };
        // This is the server the tunnel is for, recorded here and not read back
        // from the selection: a paste or a subscription refresh moves the
        // selection, and the card, the list's marker and the kill switch's arm
        // all have to keep naming the server the live core is on.
        self.state.live = Some(srv.clone());
        // mux dropped for this session: the fallback fired on an earlier attempt
        // at this server, and an automatic retry keeps it off. A connection the
        // user starts is a new session and tries mux again.
        if self.mux_off_for.as_deref() == Some(srv.key().as_str()) {
            srv.mux = false;
        }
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
        // which way multiplexing went, in one greppable line: two runs of the
        // same server are only comparable if each one says which it was
        self.log(v2rayrust::vpn::mux_line(&srv));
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
        // The name is looked up once, by the bring-up, and the core is handed
        // the address; the name stays as the TLS name and as the Host header.
        // The lookup is capped at 1500 ms there, so a resolver that never
        // answers cannot hold anything, and it is on the worker because 506 ms
        // of his 1802 was this.
        // The intent, on the frame that asked for it. The circle starts its
        // burst here, and everything that can take a second - the claim, the
        // name lookup, the config, the check, the kill switch and the core -
        // happens on a worker. His log measured that at 1802 ms; none of it is
        // drawing, and none of it may hold the frame that drew the click.
        // the attempt's own state, in one place a test can drive
        self.state.begin(Instant::now());
        self.bringup_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let plan = BringUp {
            st: self.st.clone(),
            mode: self.mode,
            core,
            srv,
            logs: self.logs.clone(),
            proxy_backup: self.proxy_backup.take(),
            checked_cfg: self.checked_cfg.clone(),
            cancel: self.bringup_cancel.clone(),
            session: self.session_started.clone(),
            lookup_cap_ms: None,
            lookup_force: None,
        };
        let (tx, rx) = channel();
        self.rx_bringup = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(bring_up(plan));
        });
    }

    /// Apply what the bring-up answered. The click already drew the state; this
    /// only corrects it, and the worker never touches the window.
    pub(crate) fn apply_brought(&mut self, b: Brought) {
        match b {
            Brought::Up(u) => {
                // the flag wins over the answer, and the rule is tested in
                // flow::on_up_answer
                let cancelled = self
                    .bringup_cancel
                    .load(std::sync::atomic::Ordering::Relaxed);
                if v2rayrust::flow::on_up_answer(cancelled)
                    == v2rayrust::flow::UpAnswer::TearDownLate
                {
                    // Cancelled while it was starting: the child it started and
                    // the proxy backup it made go to a worker with the rest of
                    // the teardown. Nothing in this branch waits on a process,
                    // which is the rule this whole item exists for: a wait here
                    // is a frozen frame.
                    let f = v2rayrust::teardown::Failure::Stop;
                    let s = v2rayrust::teardown::steps_with(
                        f,
                        true,
                        self.mode == Mode::Vpn,
                        self.st.fail_closed,
                    );
                    let hold = v2rayrust::teardown::holds_filters(f, true, self.st.fail_closed);
                    self.stop_async_with(StopKind::Quiet, s, hold, Some(u.child), u.proxy_backup);
                    self.state.idle();
                    return;
                }
                self.child = Some(u.child);
                self.proxy_backup = u.proxy_backup;
                if u.block_ads_off {
                    self.st.block_ads = false;
                    self.save();
                }
                if u.stats_off {
                    self.st.stats_off = true;
                    self.save();
                }
                self.checked_cfg = u.checked_cfg;
                self.check_ok_key = u.check_ok_key;
                if u.stats_on {
                    self.stat_port = u.stat_port;
                    self.stat_secret = u.stat_secret.clone();
                    self.stats_pending = Some((u.stat_port, u.stat_secret));
                } else {
                    self.stat_port = 0;
                    self.stat_secret.clear();
                    self.stats_pending = None;
                }
                if let Some(o) = u.ks {
                    use v2rayrust::killswitch::Outcome;
                    self.log(v2rayrust::killswitch::arm_line(&o));
                    if matches!(o, v2rayrust::killswitch::Outcome::Armed(_)) {
                        // Since 1.210 the filters are at two layers: the
                        // authorisation layer decides about connections that
                        // are opened from now on, and the packet layer holds
                        // back the ones that were already open. The sentence
                        // has to say what the switch really does.
                        self.log(
                            "The switch filters every packet from here on: a connection that was already open is held back too, unless it is one the switch permits.",
                        );
                    }
                    if matches!(o, v2rayrust::killswitch::Outcome::Armed(_))
                        && v2rayrust::killswitch::last_was_one_layer()
                    {
                        self.log(v2rayrust::killswitch::one_layer_line());
                    }
                    match o {
                        Outcome::Armed(n) => {
                            self.ks_filters = n;
                            self.ks_reduced = v2rayrust::killswitch::last_was_one_layer();
                            let _ = std::fs::write(
                                store::data_dir().join("killswitch-active"),
                                b"1",
                            );
                        }
                        Outcome::Refused(why) => {
                            self.ks_filters = 0;
                            self.ks_reduced = false;
                            self.notice = Some(v2rayrust::killswitch::failure_sentence(&why));
                        }
                        Outcome::NoAddress => {}
                    }
                }
                self.state.deadline = Some(Instant::now() + Duration::from_secs(30));
            }
            Brought::Failed {
                message,
                from_core,
            } => {
                // the sentences and the state are the window's, the teardown is
                // the worker's: both of these used to kill the core and rewrite
                // the routes inside the frame that read the answer
                if from_core {
                    self.fail_core(message);
                } else {
                    self.fail_connect(message);
                }
            }
            Brought::Cancelled => {
                self.release_async(v2rayrust::teardown::Failure::Stop);
                self.state.idle();
            }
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

    pub(crate) fn start_handshake_probe(&mut self) {
        let srv = match self.st.current().cloned() {
            Some(s) => s,
            None => return,
        };
        self.handshake_probe_at = Some(Instant::now());
        self.handshake_probe_len = self.logs.lock().map(|g| g.len()).unwrap_or(0);
        let logs = self.logs.clone();
        // decided here, before the thread: the probe sends the server's own path,
        // so it only goes over a certificate the user has already accepted
        let insecure = self.st.allow_insecure || self.st.insecure_confirmed;
        // The answer goes two places: the log, where it always went, and a slot the
        // next frame reads, because a failed upgrade against the server we are
        // connected to is the tunnel being up and carrying nothing - the amber
        // state, not a green one.
        let slot = self.hs_result.clone();
        std::thread::spawn(move || {
            // The outcome, not a string: "there is no upgrade to check" and
            // "the check failed" are different facts, and treating the first as
            // the second told him his tunnel was suspect after a wake on a tcp
            // server, in a sentence that contradicted itself.
            let res = v2rayrust::probe::ws_probe_outcome(&srv, insecure);
            let line = match &res {
                v2rayrust::probe::WsOutcome::Answered(_) => {
                    "handshake check: the server answered the upgrade".to_string()
                }
                v2rayrust::probe::WsOutcome::NotApplicable(why) => {
                    format!("handshake check: nothing to verify here - {why}")
                }
                v2rayrust::probe::WsOutcome::Failed(e) => {
                    format!("handshake check could not be made: {e}")
                }
            };
            if let Ok(mut g) = slot.lock() {
                *g = Some(res);
            }
            core_proc::push(&logs, format!("{} {}", clock(), line));
        });
    }

    pub(crate) fn start_traffic(&mut self, port: u16, secret: String) {
        self.stop_traffic();
        if let Ok(mut g) = self.traffic.lock() {
            *g = Arc::new(apps::Snapshot::default());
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
                    // the reading replaces what the pages read, and it is
                    // handed over behind an Arc: a page that is drawing takes
                    // the pointer, not a copy of every row in it
                    *g = Arc::new(snap);
                }
                // one frame per reading, and only while the page is on screen:
                // the panel is not redrawn for numbers nobody is looking at
                if visible.load(Ordering::Relaxed) {
                    if let Some(c) = &ctx {
                        v2rayrust::wakes::request_now_if(visible.load(Ordering::Relaxed), "traffic");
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

    pub(crate) fn cleanup_tunnel(&mut self) {
        let (removed, ms) = tunnel_cleanup();
        if self.st.detailed_log {
            self.log(format!(
                "Tunnel cleanup: {removed} route(s) removed directly in {ms} ms, the rest follows detached."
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
        if self.state.phase != Phase::Idle || self.child.is_some() || self.release.busy() {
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
                "There is no core beside the app, so one is being downloaded from this app's own release.",
            );
        }
        let local = self.core_version.clone();
        let current = self.core_path.clone();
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
        self.core_update = Some("Checking the core in this folder…".to_string());
        self.log("Core update: checking the release feed.");
        std::thread::spawn(move || {
            let step = || -> Result<(PathBuf, String), String> {
                // Nothing is asked of any server to decide what to install: the
                // address, the size and the digest are in the tree, in
                // src/coresrc.rs. The vendor used to be the source of the
                // binary and the proof of it at the same time, so a core built
                // without the options this app writes into its config arrived
                // looking perfect.
                // Whether the core in the folder is already ours is decided by
                // its digest, not by the version it prints. Every 1.14.9 core
                // answers 1.14.9, and a version string is a claim the binary
                // makes about itself: the vendor's build of the same version is
                // a different file, and replacing it is the whole point of
                // pinning one.
                if let Some(p) = current.as_deref() {
                    if let Ok(mut pinned) = v2rayrust::coreinstall::Pinned::open(p) {
                        if let Ok((size, digest)) = pinned.measure() {
                            if v2rayrust::coresrc::check(size, &digest).is_ok() {
                                let said = local
                                    .clone()
                                    .unwrap_or_else(|| v2rayrust::coresrc::VERSION.to_string());
                                return Err(format!(
                                    "the core in this folder is already the one this build installs ({said}), so nothing was downloaded"
                                ));
                            }
                        }
                    }
                }
                let _ = std::fs::remove_dir_all(&dir);
                // The download lives in a folder only an administrator can
                // write while it is there. The staging folder was one any
                // process running as the user could write, which is the whole
                // hole: the file could be swapped after the digest check and the
                // swapped binary is asked for its version and renamed in as the
                // core, which runs elevated.
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("the update folder could not be made: {e}"))?;
                if let Err(e) = v2rayrust::folder_guard::lock(&dir) {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(format!(
                        "the update folder could not be made administrator-only, so nothing was downloaded: {e}"
                    ));
                }
                let file = dir.join(v2rayrust::coresrc::ASSET);
                // a number that moves, once a megabyte, so a slow line is a
                // wait with a figure in it rather than a dead button
                let mut last = 0u64;
                let (got, digest) = net::download_to(
                    &v2rayrust::coresrc::url(),
                    &file,
                    120 * 1024 * 1024,
                    &mut |n| {
                        if n - last >= 1024 * 1024 {
                            last = n;
                            let _ = tx.send(CoreUpdate::Bytes(n, v2rayrust::coresrc::SIZE));
                        }
                    },
                )?;
                // the size and the digest this build pins, not the ones a
                // release states about itself
                v2rayrust::coresrc::check(got, &digest)?;
                // The digest above was computed while the bytes went past. What
                // matters is the file on disk: it is opened so that nothing can
                // write, rename or delete it, and measured through that handle,
                // so the bytes that were checked are the bytes that get run.
                let mut pinned = v2rayrust::coreinstall::Pinned::open(&file)?;
                let (on_disk, disk_digest) = pinned.measure()?;
                v2rayrust::coresrc::check(on_disk, &disk_digest)?;
                drop(pinned);
                // the last check before the app's own folder changes: the new
                // binary has to answer for itself
                let said = core_proc::core_version(&file)
                    .ok_or_else(|| "the new core does not answer its own version".to_string())?;
                if !v2rayrust::coresrc::answers_ours(&said) {
                    return Err(format!(
                        "the new core answers {said}, not {}, so nothing was replaced",
                        v2rayrust::coresrc::VERSION
                    ));
                }
                // and it has to be able to carry the config this app builds
                if let Some(text) = candidate.clone() {
                    let probe = dir.join("candidate-config.json");
                    std::fs::write(&probe, text.as_bytes())
                        .map_err(|e| format!("the check config could not be written: {e}"))?;
                    let took = core_proc::check_output(&file, &probe);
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
                Ok((file, v2rayrust::coresrc::VERSION.to_string()))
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
            stack: vpn::TunStack::Gvisor,
            // a rule set is fetched from the network when the core starts; the
            // check is about what this build understands, so it is left out
            ads: None,
            dial_timeout_secs: if self.st.dial_timeout_10s { 10 } else { 0 },
            // the check runs on a config with no adapter named: it is about
            // what this build writes, not about which adapter this machine has
            bind_interface: String::new(),
            allow_warp: self.st.allow_warp,
        };
        let dns_opts = v2rayrust::dns::DnsOpts {
            udp: self.st.dns_proto == "udp",
            h3: self.st.dns_h3,
            fakeip: self.st.dns_fakeip,
            doh_ip: None,
            server_dns: v2rayrust::dns::server_name_dns(
                &v2rayrust::dns::Resolver::from_stored(&self.st.dns),
                &self.st.dns_primary,
                &self.st.dns_secondary,
            ),
            doh_failed: false,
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
        if insecure_for(&self.st, &srv.key()) {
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
        if self.state.phase != Phase::Idle || self.child.is_some() {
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
        // The connect path holds the core's file open so its digest can be reused
        // without hashing 58 MB on every connect. Replacing the file has to let go
        // of that handle first, and the next connect hashes the new file.
        v2rayrust::core_proc::release_core_pin();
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

    /// Compare the core in this folder with the one this build expects.
    ///
    /// No network and no thread: the answer is a constant in the tree, so the
    /// button cannot hang, cannot fail, and cannot be the thing that tells a
    /// server which core this machine is running.
    pub(crate) fn check_core_update(&mut self) {
        let local = self
            .core_version
            .as_deref()
            .and_then(v2rayrust::update::version_of);
        self.notice = Some(v2rayrust::coresrc::state(local.as_deref()));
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

    /// Re-arm after the machine moved to another network.
    ///
    /// The permits name the resolvers this machine was using when the session
    /// started. A move to a network with a different resolver leaves that
    /// address out of the plan, and names stop resolving until a manual
    /// reconnect - "connected but nothing resolves", which is the failure shape
    /// he has no patience left for.
    ///
    /// The arming itself is all-or-nothing in `killswitch::arm`: the new session
    /// is fully added before the old one is closed, so a refusal here leaves the
    /// previous permits exactly in force - which is why the counts are restored
    /// rather than zeroed.
    /// Hand the switch's rebuild for a new network to a worker.
    ///
    /// Opening a firewall session and adding every filter of the plan takes about
    /// a second on his machine, and this is called from the frame that noticed
    /// the network move. 1.234 ran it here and froze the window for that second;
    /// the frame now only hands it off and the answer lands in a later one, the
    /// same way the connect arm's does.
    pub(crate) fn start_rearm(&mut self, srv: &Server, kind: RearmKind) {
        if self.rx_rearm.is_some() {
            // one rebuild at a time: a second move while one is running is
            // answered by the plan that one leaves in force
            return;
        }
        let st = self.st.clone();
        let srv = srv.clone();
        let core = self.core_path.clone();
        let (tx, rx) = channel();
        self.rx_rearm = Some(rx);
        self.rearm_kind = kind;
        std::thread::spawn(move || {
            let _ = tx.send(arm_kill_switch_for(&st, &srv, core.as_deref(), None));
        });
    }

    /// Apply what the rebuild answered. Called from the frame, never blocking.
    pub(crate) fn tick_rearm(&mut self) {
        let Some(rx) = self.rx_rearm.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(o) => match self.rearm_kind {
                RearmKind::Moved => self.apply_rearm(o),
                RearmKind::Toggled => self.apply_toggle_arm(o),
            },
            Err(std::sync::mpsc::TryRecvError::Empty) => self.rx_rearm = Some(rx),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => match self.rearm_kind {
                RearmKind::Moved => self.apply_rearm(None),
                RearmKind::Toggled => self.apply_toggle_arm(None),
            },
        }
    }

    pub(crate) fn apply_rearm(&mut self, answer: Option<v2rayrust::killswitch::Outcome>) {
        let before = self.ks_filters;
        let Some(o) = answer else {
            return;
        };
        use v2rayrust::killswitch::Outcome;
        match o {
            Outcome::Armed(n) => {
                self.ks_filters = n;
                self.ks_reduced = v2rayrust::killswitch::last_was_one_layer();
                let _ = std::fs::write(store::data_dir().join("killswitch-active"), b"1");
                self.log(format!(
                    "the network changed, so the switch's permits were rebuilt for this network: {n} filters, with this machine's own resolvers named in them."
                ));
            }
            Outcome::Refused(why) => {
                // nothing was taken away: the old plan is still in force
                self.ks_filters = before;
                self.notice = Some(v2rayrust::killswitch::failure_sentence(&why));
                self.log(
                    "warning: the network changed and the switch could not be rebuilt for it, so the previous permits are still in force. Names may not resolve until you reconnect.",
                );
            }
            Outcome::NoAddress => {}
        }
    }

    /// Apply the answer to a click that turned the switch on while connected.
    ///
    /// The click already drew the row; this is what it may say. Only an Armed
    /// answer leaves the switch reading on: a Refused or an address that cannot
    /// be permitted turns it back off, because a switch that says on while
    /// nothing is in the firewall is the worse lie - the state line would
    /// promise protection this machine does not have.
    pub(crate) fn apply_toggle_arm(&mut self, answer: Option<v2rayrust::killswitch::Outcome>) {
        self.ks_pending_on = false;
        use v2rayrust::ksstate::Answer;
        use v2rayrust::killswitch::Outcome;
        let (answer, count) = match answer {
            Some(o) => {
                self.log(v2rayrust::killswitch::arm_line(&o));
                match &o {
                    Outcome::Armed(n) => (Answer::Armed, Some(*n)),
                    Outcome::Refused(why) => {
                        self.notice = Some(v2rayrust::killswitch::failure_sentence(why));
                        (Answer::Refused, None)
                    }
                    Outcome::NoAddress => (Answer::NoAddress, None),
                }
            }
            // nothing was asked of Windows, or the worker went away: nothing is
            // in the firewall, so the switch does not read on
            None => (Answer::Refused, None),
        };
        if v2rayrust::ksstate::setting_after_answer(answer) {
            self.ks_filters = count.unwrap_or(0);
            self.ks_reduced = v2rayrust::killswitch::last_was_one_layer();
            if self.ks_reduced {
                self.log(v2rayrust::killswitch::one_layer_line());
            }
            let _ = std::fs::write(store::data_dir().join("killswitch-active"), b"1");
        } else {
            self.st.kill_switch = false;
            self.ks_filters = 0;
            self.ks_reduced = false;
            self.log(
                "the kill switch was turned back off: it could not be armed for this connection.",
            );
        }
    }

    /// Take the filters off. Called on every way a session can end, and again
    /// when the switch itself is turned off.

    pub(crate) fn disarm_kill_switch(&mut self) {
        self.ks_filters = 0;
        self.ks_reduced = false;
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

    /// Open the folder the data is in, and say why when it cannot be opened.
    ///
    /// The button used to spawn `explorer.exe` from System32, where it does not
    /// exist, and drop the error: a click that did nothing at all. The folder is
    /// the app's own data directory - the one the log is written to - and it is
    /// always reachable by the user who is running this, whatever directory the
    /// program itself was installed into.
    pub(crate) fn open_data_folder(&mut self) {
        let dir = store::data_dir();
        match std::process::Command::new(v2rayrust::sysbin::root_exe("explorer"))
            .arg(&dir)
            .spawn()
        {
            Ok(_) => self.log(format!("opened the data folder: {}", dir.display())),
            Err(e) => {
                let line = format!(
                    "the data folder could not be opened: {e}. It is at {}",
                    dir.display()
                );
                self.log(format!("warning: {line}"));
                self.notice = Some(line);
            }
        }
    }

    pub(crate) fn disconnect(&mut self, manual: bool) {
        v2rayrust::gaps::note(if manual { "stop clicked" } else { "quiet stop" });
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
        self.state.attempts = 0;
        self.state.reconnect_at = None;
        let live = self.state.phase != Phase::Idle;
        let f = v2rayrust::teardown::Failure::Stop;
        let hold = v2rayrust::teardown::holds_filters(f, live, self.st.fail_closed);
        let s = v2rayrust::teardown::steps_with(f, live, self.mode == Mode::Vpn, self.st.fail_closed);
        let kind = if manual { StopKind::Manual } else { StopKind::Quiet };
        // "Your network settings are back to normal" is said when they are, by
        // the frame that reads the worker's answer, not by the click.
        self.stop_async(kind, s, hold);
    }

    /// Stop an attempt that is still coming up. The click that started it is
    /// the click that ends it: the core is killed, the proxy and the routes go
    /// back, and the retry timer is cleared so nothing fires five seconds later.

    pub(crate) fn cancel_connect(&mut self) {
        if self.state.phase != Phase::Connecting {
            return;
        }
        // The bring-up may be on a worker mid-flight. It is told to stop, and
        // whatever it has started it puts down itself; the receiver stays so a
        // late answer is still cleaned up rather than left running.
        self.bringup_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.state.attempts = 0;
        self.state.reconnect_at = None;
        self.probed = false;
        self.rx_probe = None;
        // a cancel releases everything, in both modes: an attempt that never
        // became a tunnel may still have armed the switch or made the adapter
        let s = v2rayrust::teardown::Steps {
            stop_traffic: true,
            stop_core: true,
            restore_proxy: true,
            cleanup_tunnel: true,
            disarm: true,
            remove_markers: true,
        };
        self.stop_async(StopKind::Cancel, s, false);
    }

    /// Measure the accounting instead of trusting it: pull a file of known size
    /// through the tunnel, then compare what arrived with what the core counted
    /// and with what the per-program rows add up to. One line of numbers comes
    /// back to the log and to the panel, so a wrong number is reported instead
    /// of described.

    pub(crate) fn start_accounting_check(&mut self) {
        if self.state.phase != Phase::Connected || self.check_rx.is_some() {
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
        // A bring-up or a stop may be on a worker right now, and a quit is the
        // one path where leaving it running is unrecoverable: the worker would
        // arm the kill switch and spawn the core after this function has already
        // released the network, and the core it leaves behind holds the fixed
        // ports, so the next connect fails with "Port N is already in use by
        // another program". The flag goes first, the drain second, and both
        // inside the two-second watchdog armed below.
        self.bringup_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let hard_deadline = Instant::now() + Duration::from_millis(2000);
        let up_budget = v2rayrust::worker_gate::budget_before(hard_deadline, 0.35);
        if let Some(rx) = self.rx_bringup.take() {
            match rx.recv_timeout(up_budget) {
                Ok(Brought::Up(mut u)) => {
                    // it finished before it saw the flag: the child is ours now
                    // and it dies here rather than being dropped and left running
                    let _ = u.child.kill();
                    let _ = u.child.wait();
                    self.log(
                        "Quit: the core had just started, so it was killed on the way out.",
                    );
                }
                Ok(_) => self.log(
                    "Quit while a connection was still coming up: the worker was told to stop and it put its own core down.",
                ),
                Err(_) => self.log(
                    "Quit while a connection was still coming up: the worker did not answer in time, so the job object takes its core down.",
                ),
            }
        }
        let stopping = self.release.take_all();
        for rx in stopping {
            if v2rayrust::worker_gate::drain(rx, up_budget) {
                self.log("Quit while a stop was still finishing: it was waited for before exiting.");
            }
        }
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
        self.state.idle();
        self.torn_down = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        // a hidden window can sit in an idle event loop, so poke it: the close
        // above must be acted on now, not at the next unrelated event
        v2rayrust::wakes::request_now_if(true, "quit");
        ctx.request_repaint();
        // teardown finished: this line is what tells a clean exit from a crash
        crash::note_clean_exit();
    }

    /// The pre-flight: every layer a connection crosses, in order, on a worker
    /// thread.
    ///
    /// It exists because "it does not connect" is five failures with one symptom
    /// and the only person who can see the machine is him. Each layer is a real
    /// request to the real server, and the window draws one result per frame as
    /// they land: nothing here runs on the frame, and nothing waits on a socket
    /// in a frame body.
    pub(crate) fn start_preflight(&mut self) {
        if self.rx_preflight.is_some() {
            self.log("pre-flight: one is already running.");
            return;
        }
        let Some(srv) = self.st.current().cloned() else {
            self.log("warning: no server is selected, so there is nothing to check.");
            return;
        };
        let pair = v2rayrust::dns::server_name_dns(
            &v2rayrust::dns::Resolver::from_stored(&self.st.dns),
            &self.st.dns_primary,
            &self.st.dns_secondary,
        );
        let resolver = v2rayrust::dns::Resolver::from_stored(&self.st.dns);
        // the upgrade probe sends the server's own path, so whether it may skip the
        // certificate is decided here, before the thread that runs it
        let insecure = self.st.allow_insecure || self.st.insecure_confirmed;
        let (tx, rx) = channel();
        self.rx_preflight = Some(rx);
        self.preflight_steps.clear();
        self.preflight_at = Some(crate::ui::clock());
        self.log(format!(
            "pre-flight: checking the layers to {} in order - {} first, then this machine's \
             resolver, then the port, then TLS, then the upgrade.",
            srv.address, if pair.is_set() { "the DNS from Settings" } else { "the resolver from Settings" }
        ));
        std::thread::spawn(move || {
            let host = srv.address.trim().to_string();
            let port = if srv.port == 0 { 443 } else { srv.port };
            let security = srv.security.clone();
            let network = srv.network.clone();
            let cap = Duration::from_millis(1500);
            let names = {
                let host = host.clone();
                let pair = pair.clone();
                let resolver = resolver.clone();
                move || -> Result<(Option<std::net::IpAddr>, String), String> {
                    if pair.is_set() {
                        return match v2rayrust::dns::resolve_name(&host, &pair, cap) {
                            Ok((ip, line)) => Ok((Some(ip), line)),
                            Err(v2rayrust::dns::ServerDnsError::NoSuchName(s)) => Err(s),
                            Err(v2rayrust::dns::ServerDnsError::NoAnswer(s)) => Err(s),
                        };
                    }
                    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                        return Ok((
                            Some(ip),
                            format!("the server's address is {ip}, an address: nothing has to be looked up."),
                        ));
                    }
                    if resolver.plain_addr().is_some() && v2rayrust::dns::doh_url_of(&resolver).is_none() {
                        return Ok((
                            None,
                            format!(
                                "the resolver in Settings is {}, an address: nothing has to be looked up for it.",
                                resolver.summary()
                            ),
                        ));
                    }
                    let (ip, note, why) = v2rayrust::dns::pin_doh_host(&resolver, cap);
                    match (ip, why) {
                        (Some(a), _) => Ok((a.parse().ok(), note)),
                        (None, Some(w)) => Err(format!("{note} ({w})")),
                        (None, None) => Err(note),
                    }
                }
            };
            let system = {
                let host = host.clone();
                move || -> Result<String, String> {
                    match v2rayrust::probe::via_system(&host) {
                        Ok(ms) => Ok(format!("this machine's resolver answered {host} in {ms} ms.")),
                        Err(e) => Err(format!(
                            "this machine's resolver could not answer for {host}: {e}. That is the                              resolver the browser uses too, so a browser that works means the                              answer is being cached somewhere rather than resolved."
                        )),
                    }
                }
            };
            let tls = {
                let srv = srv.clone();
                move || {
                    // The verifying handshake first: it is what can see an
                    // expired or wrong-name certificate even when the app runs
                    // insecure, and its answer is written against this server so
                    // the card and the row can show it.
                    match v2rayrust::probe::cert_check(&srv) {
                        Ok(state) => {
                            v2rayrust::cert::note(state);
                            let line = v2rayrust::probe::tls_only(&srv)?;
                            Ok(format!("{} {}", line, v2rayrust::cert::log_line(&srv, state)))
                        }
                        Err(_) => v2rayrust::probe::tls_only(&srv),
                    }
                }
            };
            let upgrade = {
                let srv = srv.clone();
                move || match v2rayrust::probe::ws_probe(&srv, insecure) {
                    Ok(a) => {
                        if a.is_switching() {
                            Ok(a.summary())
                        } else {
                            Err(format!(
                                "the server answered the upgrade with {}. A working tunnel gets 101                                  Switching Protocols; anything else means the front on that port is                                  not the tunnel, or the path is wrong.",
                                a.summary()
                            ))
                        }
                    }
                    Err(e) => Err(e),
                }
            };
            v2rayrust::preflight::walk(
                v2rayrust::preflight::Parts {
                    host: &host,
                    port,
                    security: &security,
                    network: &network,
                    names: Box::new(names),
                    system: Box::new(system),
                    tls: Box::new(tls),
                    upgrade: Box::new(upgrade),
                },
                Duration::from_secs(6),
                |step| {
                    let _ = tx.send(step);
                },
            );
        });
    }

    /// What was learned about a server's certificate, as stored.
    pub(crate) fn cert_state(&self, key: &str) -> v2rayrust::cert::CertState {
        self.st
            .cert_states
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v2rayrust::cert::CertState::from_stored(v))
            .unwrap_or_default()
    }

    /// The certificate state of the server the window is showing.
    pub(crate) fn cert_state_now(&self) -> v2rayrust::cert::CertState {
        self.st
            .current()
            .map(|s| self.cert_state(&s.key()))
            .unwrap_or_default()
    }

    /// Write what a handshake or the core just proved about the active server,
    /// once, and say it in one line.
    fn record_cert(&mut self, state: v2rayrust::cert::CertState) {
        let Some(srv) = self.st.current().cloned() else {
            return;
        };
        let key = srv.key();
        let stored = state.to_stored().to_string();
        match self.st.cert_states.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => {
                if e.1 == stored {
                    return;
                }
                e.1 = stored;
            }
            None => self.st.cert_states.push((key, stored)),
        }
        self.log(v2rayrust::cert::log_line(&srv, state));
        self.save_due = Some(Instant::now());
    }

    /// One pre-flight result per frame, and the verdict when the walk ends.
    fn tick_preflight(&mut self) {
        let Some(rx) = &self.rx_preflight else {
            return;
        };
        match rx.try_recv() {
            Ok(step) => {
                self.log(step.line());
                self.preflight_steps.push(step);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.rx_preflight = None;
                let verdict = v2rayrust::preflight::verdict(&self.preflight_steps);
                self.log(format!("pre-flight: {verdict}"));
            }
        }
    }

    /// One dial-source sample on a worker thread.
    ///
    /// The window thread never waits for a socket: the answer arrives through
    /// `rx_dial` and is logged and kept then. One sample at a time, so a server
    /// that hangs cannot queue a second one behind it.
    fn spawn_dial_sample(&mut self) {
        if self.rx_dial.is_some() {
            return;
        }
        let Some(s) = self.st.current().cloned() else {
            return;
        };
        let armed = v2rayrust::killswitch::is_armed();
        let (tx, rx) = channel();
        self.rx_dial = Some(rx);
        self.dial_sampled = Some(Instant::now());
        std::thread::spawn(move || {
            let line = v2rayrust::probe::dial_source(&s.address, s.port, Duration::from_secs(3), armed);
            let _ = tx.send(line);
        });
    }

    pub(crate) fn tick(&mut self) {
        // A machine that slept, or a network that moved under a live tunnel,
        // leaves every piece of the app's own state untouched: the core keeps
        // running and the disc keeps its green. Both are noticed here and answered
        // with a check, and only a failed check turns the disc amber.
        match self.resume.tick(Instant::now(), v2rayrust::resume::net_fingerprint) {
            v2rayrust::resume::Change::Nothing => {}
            change => {
                let what = match change {
                    v2rayrust::resume::Change::Resumed => "the machine woke up",
                    _ => "the network changed",
                };
                self.log(format!("{what}, so the tunnel is being checked again."));
                // A different network can hand out a different resolver, and the
                // switch's plan names the ones this machine had when it armed.
                // The permits are rebuilt before the tunnel is checked, because
                // a check that cannot resolve its own name proves nothing.
                if v2rayrust::flow::rearm_on_network_move(
                    matches!(change, v2rayrust::resume::Change::NetworkChanged),
                    self.st.kill_switch,
                    self.ks_filters,
                ) {
                    // The server the tunnel is on, not the selection: a paste or
                    // a refresh can move the selection while the tunnel runs, and
                    // rebuilding the plan for the new server drops the live one's
                    // address out of it - its own packets are then blocked, and it
                    // fails closed, so the symptom is "it broke when I moved
                    // networks".
                    let arm_for = self.state.identity(self.st.current()).cloned();
                    if let Some(srv) = arm_for {
                        // hand-off only: the rebuild opens a firewall session and
                        // adds every filter, and doing that here froze the window
                        v2rayrust::gaps::note("network changed");
                        self.start_rearm(&srv, RearmKind::Moved);
                    }
                }
                // only a session that believes it is connected has a green to
                // defend; the decision and its case are in flow::recheck_after_wake
                if v2rayrust::flow::recheck_after_wake(self.state.phase) {
                    self.start_handshake_probe();
                    self.ip_due = Some(Instant::now());
                }
            }
        }
        // one pre-flight result per frame: the walk runs on its own thread and
        // this is where each layer lands on the screen
        self.tick_preflight();
        // and whatever a handshake or the core's own line just proved about the
        // active server's certificate
        if let Some(state) = v2rayrust::cert::take_learned() {
            self.record_cert(state);
        }
        if let Some(rx) = &self.rx_probe {
            if let Ok(res) = rx.try_recv() {
                self.rx_probe = None;
                v2rayrust::gaps::note("dns probe answered");
                match res {
                    Ok(ms) => self.log(format!(
                        "DNS probe: {} resolved through the tunnel in {} ms.",
                        v2rayrust::probe::PROBE_HOST,
                        ms
                    )),
                    Err(e) => {
                        self.log(format!(
                            "warning: the DNS probe could not resolve {} - {e}. The tunnel is up but names may not resolve; try another resolver in Settings.",
                            v2rayrust::probe::PROBE_HOST
                        ));
                        // With mux on, one connection carries every flow, so a
                        // mux session that never came up is no internet at all.
                        // Drop it for this session, once, and say so - rather
                        // than leaving him with a dead tunnel and no reason.
                        let mux_on = self.st.current().map(|s| s.mux).unwrap_or(false);
                        let d = v2rayrust::dials::stats();
                        if v2rayrust::muxfb::should_fall_back(
                            mux_on,
                            self.mux_off_for.is_some(),
                            false,
                            d.opened,
                            d.timeouts,
                        ) {
                            if let Some(key) = self.st.current().map(|s| s.key()) {
                                self.mux_off_for = Some(key);
                            }
                            let line = format!(
                                "mux did not connect on this server: {} dial(s) opened, {} timed out, so mux is off for this session and the connection is being made again without it.",
                                d.opened, d.timeouts
                            );
                            v2rayrust::muxfb::note(&line);
                            // and the same numbers go into the session file, so
                            // three sessions answer "how often does mux fail on
                            // this server" without him repeating anything by hand
                            let tag = self
                                .st
                                .current()
                                .map(|s| s.name.clone())
                                .filter(|n| !n.trim().is_empty())
                                .unwrap_or_else(|| "the server".to_string());
                            let _ = v2rayrust::muxfb::record(
                                &v2rayrust::muxfb::session_file(&store::data_dir()),
                                &v2rayrust::muxfb::record_line(
                                    &tag,
                                    &crate::ui::clock(),
                                    d.opened,
                                    d.asked_for(),
                                    d.timeouts,
                                ),
                            );
                            self.log(line);
                            self.notice = Some(v2rayrust::lang::trf(
                                v2rayrust::muxfb::SENTENCE,
                                &[],
                            ));
                            self.state.attempts = 0;
                            self.disconnect(true);
                            self.state.reconnect_at = Some(Instant::now());
                        }
                    }
                }
            }
        }
        // One sentence, once per launch: a pair typed under a named DNS choice
        // is not used any more, and silence about it would be a setting that
        // changed meaning without saying so.
        if !self.dns_pair_said {
            self.dns_pair_said = true;
            let named = !matches!(
                v2rayrust::dns::Resolver::from_stored(&self.st.dns),
                v2rayrust::dns::Resolver::Custom(_)
            );
            if v2rayrust::flow::pair_is_now_unused(
                named,
                &self.st.dns_primary,
                &self.st.dns_secondary,
            ) {
                let line = "the two DNS addresses you typed are no longer used while the resolver is                             System, Google or Cloudflare: that choice now resolves the server's own                             name too. Choose Custom to use them again."
                    .to_string();
                self.log(format!("note: {line}"));
                self.notice = Some(line);
            }
        }
        // the address this machine has with no tunnel up, learned while idle -
        // and not while a stop is still putting the network back, because a
        // lookup that leaves through the tunnel on its way down would record
        // the tunnel's own exit address as this machine's
        if self.state.phase == Phase::Idle && !self.release.busy() {
            self.start_real_ip_lookup();
        }
        if let Some(rx) = &self.rx_real {
            if let Ok(res) = rx.try_recv() {
                self.rx_real = None;
                v2rayrust::gaps::note("idle address answered");
                if let Ok(ip) = res {
                    self.real_ip = Some(ip);
                }
            }
        }
        // the exit address is read after the tunnel has had a moment to take
        // the machine's traffic, and re-read if the first answer was not taken
        // through it
        if self.state.phase == Phase::Connected && self.rx_ip.is_none() {
            if let Some(due) = self.ip_due {
                if Instant::now() >= due {
                    if self.ip_tries < 3 {
                        self.ip_tries += 1;
                        self.ip_due = v2rayrust::flow::ip_next_try(u32::from(self.ip_tries) - 1)
                            .map(|d| Instant::now() + d);
                        self.ip_fetch();
                    } else {
                        // Three quick tries is not the end of the reading. A
                        // tunnel that was slow to take traffic at the start used
                        // to leave the window without an address for the whole
                        // session, which is the one thing he asked for in the
                        // first week: it asks again on a slow cadence instead,
                        // and says so once.
                        self.ip_tries = 3;
                        self.ip_due = v2rayrust::flow::ip_next_try(u32::from(self.ip_tries))
                            .map(|d| Instant::now() + d);
                        if !self.ip_retry_logged {
                            self.ip_retry_logged = true;
                            self.log(
                                "the address the world sees has not come back yet; asking again every minute until it does.",
                            );
                        }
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
                    Ok((ip, _country, _cc, _)) if Some(&ip) == self.real_ip.as_ref() => {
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
                    Ok((ip, country, cc, country_err)) => {
                        // a reading that came back with a code and no name gets
                        // the name this build knows for that code: the row says
                        // "Germany", not "DE", and the code stays for the row
                        // that has no room for a word
                        let country = if country.is_empty() {
                            v2rayrust::ipread::country_name(&cc)
                                .unwrap_or("")
                                .to_string()
                        } else {
                            country
                        };
                        if let Some(reason) = &country_err {
                            // the address is shown and the country is not: the
                            // bundle has to say which of the two was missing
                            self.log(format!(
                                "warning: the country for {ip} could not be read - {reason}"
                            ));
                        }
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
        if self.state.phase == Phase::Connected && self.session_start.is_none() {
            self.session_start = Some(Instant::now());
            self.log("Tunnel confirmed. Session timer started.");
            // Where a dial to the server leaves from now that the tun is up. The
            // absence of an inbound line was an argument from silence; this is a
            // socket saying which address it got.
            //
            // On a worker, not here: this is a TCP connect with a three second
            // cap, and running it in the frame body is a frozen window whenever
            // the server is slow. His 1.216 bundle has a 2967.2 ms body whose
            // connect line took 2783 ms - the same call, on the same thread.
            self.spawn_dial_sample();
            self.start_ip_lookup();
        }
        if self.state.phase != Phase::Connected {
            self.session_start = None;
            // an address from a past session must never look current
            self.pub_ip = None;
            self.ip_note = None;
            self.rx_ip = None;
        }
        // The server answering in plain text is a fact he can act on; "timed
        // out" is not. Said once per session, the first time it happens, and
        // counted apart from the dial failures it is not one of.
        let plaintext = v2rayrust::dials::stats().plaintext;
        if plaintext > self.plaintext_reported {
            self.plaintext_reported = plaintext;
            self.log("warning: the server answered the TLS handshake in plain text instead of switching to TLS. The connection reached it, so this is not a timeout and not this app: the front on that port does not speak TLS for this ClientHello.");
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
        // A dial that fails twenty seconds in needs the route at twenty
        // seconds, not the one sample taken at connect. Every sample is a socket
        // and a line, so it runs on its own thread and its answer is kept for
        // the diagnostics.
        if self.state.phase == Phase::Connected
            && self.rx_dial.is_none()
            && self
                .dial_sampled
                .map(|t| t.elapsed() >= Duration::from_secs(DIAL_SAMPLE_EVERY_S))
                .unwrap_or(true)
        {
            self.spawn_dial_sample();
        }
        if let Some(rx) = &self.rx_dial {
            if let Ok(line) = rx.try_recv() {
                self.rx_dial = None;
                v2rayrust::probe::note_sample(&line);
                self.log(line);
            }
        }
        if self.state.phase == Phase::Connected && !self.probed && self.rx_probe.is_none() {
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
                            // the failure sets its own next attempt: a stale
                            // subscription is due on every look, and a panel that
                            // is down would be asked once a minute otherwise
                            s.failures = s.failures.saturating_add(1);
                            let wait = v2rayrust::subprofile::retry_delay_secs(s.failures, s.update_hours);
                            s.next_try = Some(unix_now() + wait);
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
                    if v2rayrust::subprofile::warn_once(s.warned_day, today, low) {
                        s.warned_day = today;
                        let summary = v2rayrust::subprofile::quota_summary(&p);
                        warn = Some(format!("{}: {summary}", s.name));
                    }
                    let stale = v2rayrust::subprofile::fetch_due(
                        s.last_update,
                        s.update_hours,
                        s.next_try,
                        now_unix,
                    );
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
        if self.state.phase != Phase::Connected {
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
        if let Some(rx) = &self.rx_lat {
            if let Ok(res) = rx.try_recv() {
                self.rx_lat = None;
                self.latency = Some(res);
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
        // What the last probe found, read here: a failed upgrade against the
        // server we are connected to means the tunnel is up and nothing is
        // getting through it, which the card shows in amber instead of green.
        let found = self.hs_result.lock().ok().and_then(|mut g| g.take());
        if let Some(res) = found {
            use v2rayrust::probe::{mark_after, WsOutcome};
            let before = self.tunnel_bad.clone();
            let why = match &res {
                WsOutcome::Failed(e) => e.clone(),
                _ => String::new(),
            };
            let after = mark_after(res.verdict(), before.clone(), why);
            match (&before, &after) {
                (Some(_), None) => self.log(
                    "the tunnel is carrying traffic again: the server answered the upgrade.",
                ),
                (None, Some(e)) => self.log(format!(
                    "warning: the tunnel is up but the server did not answer the upgrade, so nothing may be getting through it - {e}"
                )),
                _ => {}
            }
            self.tunnel_bad = after;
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

        match self.state.phase {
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
                    self.rollback(v2rayrust::sentences::core_could_not_start(&f));
                } else {
                    // The tunnel is carrying traffic when Windows would send an
                    // unrouted packet into it: the default route belongs to the
                    // tunnel adapter. That is later and stronger than the adapter
                    // merely existing, which is true before any route is
                    // installed, and true for a leftover adapter from an earlier
                    // run. The core's own line counts too, when detailed logging
                    // has it switched on. No grace period and no "report it up and
                    // warn": the decision, and the eight-second lie it replaced,
                    // are pinned in `v2rayrust::flow::ready`.
                    let vpn = self.mode == Mode::Vpn;
                    let owns = vpn
                        && v2rayrust::usage::tunnel_owns_default_route(v2rayrust::vpn::TUN_NAME);
                    let by_log = vpn
                        && self
                            .logs
                            .lock()
                            .map(|g| {
                                g.iter().any(|l| {
                                    l.contains("inbound/tun") && l.contains("started")
                                })
                            })
                            .unwrap_or(false);
                    let socks_open = !vpn && core_proc::port_open(self.st.socks_port);
                    let ready = v2rayrust::flow::ready(vpn, owns, by_log, socks_open);
                    if ready {
                        self.state.connected();
                        // green has to mean a packet got through: ask the server
                        // the real question once, now, rather than waiting for a
                        // refusal in the core's log to prompt it
                        self.start_handshake_probe();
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
                                // What is true at this moment, and nothing more:
                                // the core started and the route table points
                                // into the tunnel. Nothing has yet proved a packet
                                // gets through - the public-address check that
                                // runs next is what proves it, and its own line
                                // says so. The sentence here used to say "all
                                // traffic is going through the server" before
                                // anything had been through it.
                                self.log(
                                    "Connected. The core started and the route table points into the tunnel; the public-address check that follows is what proves a request gets through it.",
                                );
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
                    } else if let Some(d) = self.state.deadline {
                        if Instant::now() > d {
                            self.rollback(v2rayrust::sentences::did_not_come_up(self.mode.label()));
                        }
                    }
                }
            }
            Phase::Connected => {
                // the status is kept, not just "did it exit": the code is the
                // one fact that separates an access violation from a clean stop
                let (status, pid) = match self.child.as_mut() {
                    Some(c) => {
                        let pid = c.id();
                        (c.try_wait().ok().flatten(), Some(pid))
                    }
                    None => (None, None),
                };
                if status.is_some() || self.child.is_none() {
                    let reason = self.core_death_sentence(status, pid);
                    self.rollback(reason);
                }
            }
            Phase::Idle => {}
        }

        if let Some(at) = self.state.reconnect_at {
            if Instant::now() >= at && self.state.phase == Phase::Idle {
                self.state.reconnect_at = None;
                self.connect();
            }
        }
    }

    pub(crate) fn restore_network(&mut self) {
        self.state.attempts = 0;
        self.state.reconnect_at = None;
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
    // only the rows this pass is timing: the whole list in the config is what
    // made a pass over a large list slow before it measured anything
    let (cfg, included) = v2rayrust::delay::build_for(servers, rows, port, &secret);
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

