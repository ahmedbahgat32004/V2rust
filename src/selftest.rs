//! The app's own check-up: `V2RayRust.exe --selftest`.
//!
//! Runs without a window, without administrator rights, and without touching
//! the user's network settings. It starts the bundled core on the config this
//! app generates, asks the core for its connection table, matches it to a
//! process, stops the core, and proves the single-instance hand-off and the
//! traffic history work. Every step prints PASS or FAIL with the reason, and
//! the report goes to a file the user can send instead of a screenshot.
//!
//! It uses a made-up server (127.0.0.1:1) on purpose: nothing here needs the
//! user's own config, and no credential can end up in the report.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use v2rayrust::diag;
use v2rayrust::instance;
use v2rayrust::link;
use v2rayrust::stats;
use v2rayrust::{admin, core_proc, dns, store, vpn};

use crate::apps;

/// A server that exists only for the test: no address, no credential, nothing
/// that can be confused with a real one.
const SYNTHETIC_LINK: &str =
    "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:1?type=ws&path=%2F&security=none#selftest";
const SECRET: &str = "selftest-secret";

struct Ctx {
    exe_dir: PathBuf,
    core: Option<PathBuf>,
    dir: PathBuf,
    child: Option<std::process::Child>,
    socks: u16,
    http: u16,
    stats: u16,
    logs: core_proc::Logs,
}

impl Ctx {
    fn new(exe_dir: &Path) -> Self {
        let dir = store::data_dir().join("selftest");
        Ctx {
            exe_dir: exe_dir.to_path_buf(),
            core: None,
            dir,
            child: None,
            socks: 0,
            http: 0,
            stats: 0,
            logs: core_proc::new_logs(),
        }
    }

    fn recent_log(&self) -> String {
        let g = match self.logs.lock() {
            Ok(g) => g,
            Err(_) => return String::new(),
        };
        g.iter()
            .rev()
            .take(6)
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(0)
}

fn stamp() -> String {
    let (y, m, d, _) = apps::today();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|s| s.as_secs())
        .unwrap_or(0);
    let secs = now % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} (local)",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// Run every step and write the report. Returns the process exit code.
pub fn run() -> i32 {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("V2RayRust.exe"));
    let exe_dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let mut out = String::new();
    out.push_str("V2RayRust self-test\n");
    out.push_str("===================\n\n");
    out.push_str(&format!("when: {}\n", stamp()));
    out.push_str(&format!("exe: {}\n", exe.display()));
    out.push_str(&format!(
        "administrator: {}\n",
        if admin::is_elevated() { "yes" } else { "no" }
    ));
    out.push_str("note: this test uses a made-up server and never changes the system proxy,\n");
    out.push_str("      the routes or the DNS settings.\n\n");

    let mut ctx = Ctx::new(&exe_dir);
    let mut results: Vec<(bool, &str, String)> = Vec::new();
    let steps: [(&str, fn(&mut Ctx) -> Result<String, String>); 9] = [
        ("app data folder", step_data_dir),
        ("core files", step_core),
        ("config the app generates", step_config),
        ("core starts", step_start),
        ("stats endpoint and per-app matching", step_stats),
        ("core stops", step_stop),
        ("single instance", step_instance),
        ("traffic history on disk", step_traffic),
        ("settings file", step_settings),
    ];
    for (name, f) in steps {
        let r = f(&mut ctx);
        match r {
            Ok(detail) => results.push((true, name, detail)),
            Err(why) => results.push((false, name, why)),
        }
    }
    // whatever happened above, the core must not be left running
    if let Some(mut c) = ctx.child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_dir_all(&ctx.dir);

    for (i, (ok, name, detail)) in results.iter().enumerate() {
        out.push_str(&format!(
            "{} {:>2}. {:<38} {}\n",
            if *ok { "PASS" } else { "FAIL" },
            i + 1,
            name,
            detail
        ));
    }
    let passed = results.iter().filter(|(ok, _, _)| *ok).count();
    out.push('\n');
    if passed == results.len() {
        out.push_str(&format!("RESULT: PASS ({passed} of {} steps)\n", results.len()));
    } else {
        out.push_str(&format!(
            "RESULT: FAIL ({passed} of {} steps passed)\n",
            results.len()
        ));
        out.push_str("\nThe failing steps above carry the reason. The app log shows the\n");
        out.push_str("core's own lines if a step needed them.\n");
    }

    let path = write_report(&out);
    print!("{out}");
    let verdict = if passed == results.len() {
        format!("PASS: all {} steps passed.", results.len())
    } else {
        format!(
            "FAIL: {} of {} steps passed. The failing step names the reason.",
            results.len() - passed,
            results.len()
        )
    };
    let where_to = match &path {
        Some(p) => format!("\n\nReport saved to:\n{}", p.display()),
        None => "\n\nThe report could not be saved to a file.".to_string(),
    };
    println!("\n{verdict}{where_to}");
    // The box is for a person who double-clicked the exe: it waits for a click,
    // and in CI there is nobody to click it, so the run hangs instead of
    // finishing. The printed report above is the same text.
    if std::env::var_os("CI").is_none() {
        crate::win::message_box(
            "V2RayRust self-test",
            &format!("{verdict}{where_to}"),
        );
    }
    if passed == results.len() {
        0
    } else {
        1
    }
}

/// The app data folder first, because that is where the app keeps everything,
/// then next to the exe, then the temp folder. A locked-down folder is exactly
/// the kind of thing this test exists to catch.
fn write_report(body: &str) -> Option<PathBuf> {
    let mut tries = vec![store::data_dir().join("selftest.log")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            tries.push(d.join("selftest.log"));
        }
    }
    tries.push(std::env::temp_dir().join("V2RayRust-selftest.log"));
    for p in tries {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&p, body).is_ok() {
            return Some(p);
        }
    }
    None
}

fn step_data_dir(ctx: &mut Ctx) -> Result<String, String> {
    let dir = store::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| diag::plain(&format!("cannot create {dir:?}: {e}")))?;
    let probe = dir.join("selftest-probe.txt");
    std::fs::write(&probe, b"ok").map_err(|e| diag::plain(&format!("cannot write: {e}")))?;
    let back = std::fs::read_to_string(&probe).map_err(|e| diag::plain(&format!("cannot read: {e}")))?;
    let _ = std::fs::remove_file(&probe);
    if back != "ok" {
        return Err("the file came back different from what was written".into());
    }
    let _ = std::fs::create_dir_all(&ctx.dir);
    Ok(format!("wrote and read back a probe file in {}", dir.display()))
}

fn step_core(ctx: &mut Ctx) -> Result<String, String> {
    let core = core_proc::find_vpn_core(&ctx.exe_dir)
        .ok_or("sing-box.exe was not found next to V2RayRust.exe")?;
    let version = core_proc::core_version(&core);
    let wintun = core_proc::find_wintun(&ctx.exe_dir);
    // The digest of the file that is about to be started, measured through the
    // handle that stops anything changing it while it is measured. This is the
    // line that lets the pipeline prove the binary it built is the binary the
    // app runs: the workflow compares it with the digest of the artifact it
    // uploaded and with the pin in src/coresrc.rs.
    let digest = v2rayrust::coreinstall::Pinned::open(&core)
        .and_then(|mut p| p.measure())
        .map(|(size, hex)| format!("{hex} ({size} bytes)"))
        .unwrap_or_else(|e| format!("(digest could not be read: {e})"));
    let pinned = digest.starts_with(v2rayrust::coresrc::SHA256);
    ctx.core = Some(core.clone());
    let mut d = format!(
        "{} {}",
        core.file_name().and_then(|f| f.to_str()).unwrap_or("core"),
        version.clone().unwrap_or_else(|| "(version did not answer)".into())
    );
    d.push_str(&format!(
        ", core sha256 {digest}, {}",
        if pinned {
            "which is the digest this build pins"
        } else {
            "which is NOT the digest this build pins"
        }
    ));
    match &wintun {
        Some(_) => d.push_str(", wintun.dll present"),
        None => d.push_str(", wintun.dll MISSING (VPN mode cannot work)"),
    }
    if version.is_none() {
        return Err(format!(
            "the core is there but did not answer when asked for its version: antivirus may be blocking it ({d})"
        ));
    }
    Ok(d)
}

fn step_config(ctx: &mut Ctx) -> Result<String, String> {
    let core = ctx.core.clone().ok_or("no core to check with")?;
    let srv = link::parse_link(SYNTHETIC_LINK).map_err(|e| format!("test link: {e}"))?;
    let resolver = dns::Resolver::from_stored("auto");
    ctx.socks = free_port();
    ctx.http = free_port();
    ctx.stats = free_port();
    if ctx.socks == 0 || ctx.http == 0 || ctx.stats == 0 {
        return Err("no free loopback port".into());
    }
    let cfg = vpn::build_proxy_config(&srv, ctx.socks, ctx.http, &resolver)?;
    let tun = vpn::build_config(&srv, &resolver, false, false)?;
    std::fs::create_dir_all(&ctx.dir).map_err(|e| e.to_string())?;

    // the app's own proxy config, exactly as connect() writes it
    let mut checked = cfg.clone();
    vpn::with_stats(&mut checked, ctx.stats, SECRET);
    let p1 = ctx.dir.join("proxy.json");
    std::fs::write(&p1, serde_json::to_string_pretty(&checked).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    if let Err(e) = core_proc::check_singbox(&core, &p1) {
        return Err(diag::core_failure(&e).unwrap_or(e));
    }

    // and the full-tunnel one, which the core can validate without admin
    let p2 = ctx.dir.join("tun.json");
    std::fs::write(&p2, serde_json::to_string_pretty(&tun).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    if let Err(e) = core_proc::check_singbox(&core, &p2) {
        return Err(diag::core_failure(&e).unwrap_or(e));
    }

    // what actually runs here: the same config with a direct outbound, so a
    // real request can be made and real counters seen without a server
    let mut run = checked;
    run["outbounds"] = serde_json::json!([{ "type": "direct", "tag": "direct" }]);
    run["dns"] = serde_json::json!({
        "servers": [{ "type": "local", "tag": "local" }],
        "final": "local"
    });
    run["route"] = serde_json::json!({ "final": "direct" });
    let p3 = ctx.dir.join("run.json");
    std::fs::write(&p3, serde_json::to_string_pretty(&run).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    if let Err(e) = core_proc::check_singbox(&core, &p3) {
        return Err(diag::core_failure(&e).unwrap_or(e));
    }
    Ok(format!(
        "proxy and full-tunnel configs pass the core's check; the run copy uses a direct outbound"
    ))
}

fn step_start(ctx: &mut Ctx) -> Result<String, String> {
    let core = ctx.core.clone().ok_or("no core to start")?;
    let cfg = ctx.dir.join("run.json");
    let started = Instant::now();
    let child = core_proc::start(&core, &cfg, ctx.logs.clone(), false)
        .map_err(|e| diag::plain(&e))?;
    ctx.child = Some(child);
    let mut up = false;
    while started.elapsed() < Duration::from_secs(20) {
        if core_proc::port_open(ctx.socks) && core_proc::port_open(ctx.http) {
            up = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    if !up {
        let log = ctx.recent_log();
        let why = diag::core_failure(&log).unwrap_or_else(|| format!("core output: {log}"));
        return Err(format!("the core did not open its ports in 20 s: {why}"));
    }
    // The two halves of a start, measured on the machine that runs this: the
    // digest through the held handle, and the process creation. His connect line
    // carried one number for both, and they are fixed differently, so a CI run
    // now reports them rather than waiting on a bundle from him.
    let parts = match core_proc::last_start_parts() {
        Some((hash_ms, spawn_ms)) => format!(
            "; core start: digest {hash_ms:.0} ms through the held handle, spawn {spawn_ms:.0} ms"
        ),
        None => String::new(),
    };
    Ok(format!(
        "core up in {} ms, listening on {} (socks) and {} (http){parts}",
        started.elapsed().as_millis(),
        ctx.socks,
        ctx.http
    ))
}

fn step_stats(ctx: &mut Ctx) -> Result<String, String> {
    // One real connection through the core's own socks port, and it is held
    // open until the socket table has been read. The first version closed it
    // before reading, so the row was already gone from the table and the step
    // reported "0 matched" even though the matcher was fine.
    let (body, probe) = socks_get_held(ctx.socks, ctx.stats, "/connections", SECRET)?;
    let local_port = probe.local_addr().map(|a| a.port()).unwrap_or(0);
    let parsed = stats::parse(&body)
        .map_err(|e| format!("the core's answer was not readable: {e}"))?;
    let conns = parsed.conns;
    if conns.is_empty() {
        return Err(
            "the endpoint answered and parsed, but the connection table was empty".into(),
        );
    }

    // the table is a snapshot; give Windows a moment to have the row
    let mut owners = std::collections::HashMap::new();
    for _ in 0..12 {
        owners = apps::socket_owners();
        if conns.iter().any(|c| apps::owner_of(&owners, c.ip, c.port).is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if owners.is_empty() {
        return Err(format!(
            "the connection table parsed ({} rows) but the socket table came back empty, so no program can be named",
            conns.len()
        ));
    }

    let mut matched = 0;
    let mut names: Vec<String> = Vec::new();
    for c in &conns {
        if let Some(pid) = apps::owner_of(&owners, c.ip, c.port) {
            matched += 1;
            let n = apps::program_name(pid);
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let mut d = format!(
        "{} connection(s) in the table, {} matched to a program",
        conns.len(),
        matched
    );
    if !names.is_empty() {
        d.push_str(&format!(" ({})", names.join(", ")));
    }
    if matched == 0 {
        let ours = conns.iter().find(|c| c.port == local_port);
        let why = match ours {
            Some(_) => format!(
                "our own probe socket (local port {local_port}) is in the core's table but not in the socket table, which lists {} sockets",
                owners.len()
            ),
            None => format!(
                "our own probe socket (local port {local_port}) never reached the core's table, which lists {} sockets in the process table",
                owners.len()
            ),
        };
        return Err(format!("{d}; {why}"));
    }
    drop(probe);
    Ok(d)
}

fn step_stop(ctx: &mut Ctx) -> Result<String, String> {
    let mut child = match ctx.child.take() {
        Some(c) => c,
        None => return Err("the core was not running, so stopping it proved nothing".into()),
    };
    let started = Instant::now();
    let _ = child.kill();
    let _ = child.wait();
    while started.elapsed() < Duration::from_secs(5) {
        if !core_proc::port_open(ctx.socks) && !core_proc::port_open(ctx.http) {
            return Ok(format!(
                "the core stopped and its ports closed in {} ms",
                started.elapsed().as_millis()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("the core's ports were still open 5 s after stopping it".into())
}

fn step_instance(_ctx: &mut Ctx) -> Result<String, String> {
    let port = free_port();
    if port == 0 {
        return Err("no free port to test with".into());
    }
    let key = "selftest";
    let listener = match instance::claim(port, Some(key)) {
        instance::Claim::First(l) => l,
        instance::Claim::AlreadyRunning => return Err("a running app already owns the test port".into()),
        instance::Claim::Taken => return Err("something else holds the test port".into()),
    };
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let a = asked.clone();
    instance::serve(listener, Some(key), move || {
        a.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    std::thread::sleep(Duration::from_millis(120));
    let answered = instance::ask(port, Some(key));
    std::thread::sleep(Duration::from_millis(120));
    let hits = asked.load(std::sync::atomic::Ordering::SeqCst);
    let real = match instance::claim(instance::PORT, instance::key(&store::data_dir()).as_deref()) {
        instance::Claim::First(_) => "the app's own port is free",
        instance::Claim::AlreadyRunning => "another copy of the app is running",
        instance::Claim::Taken => "another program holds the app's port",
    };
    if !answered || hits != 1 {
        return Err(format!(
            "a second launch was not detected (answered: {answered}, requests seen: {hits})"
        ));
    }
    Ok(format!(
        "a second launch is detected and asks the running one to come forward; {real}"
    ))
}

fn step_traffic(ctx: &mut Ctx) -> Result<String, String> {
    let dir = ctx.dir.join("traffic");
    let _ = std::fs::create_dir_all(&dir);
    let mut s = apps::Store::new_in(dir.clone());
    s.add("selftest-a", 1000, 200);
    s.add("selftest-b", 5, 7);
    s.flush(true);
    let back = apps::Store::new_in(dir.clone());
    let a = back.totals().get("selftest-a").copied().unwrap_or_default();
    let b = back.totals().get("selftest-b").copied().unwrap_or_default();
    if a != (1000, 200) || b != (5, 7) {
        return Err(format!(
            "what came back from disk did not match what was written (a={a:?}, b={b:?})"
        ));
    }
    let files = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(format!(
        "two programs written, {files} day file on disk, both read back exactly"
    ))
}

fn step_settings(ctx: &mut Ctx) -> Result<String, String> {
    let path = ctx.dir.join("state-test.json");
    let mut st = store::AppState::default();
    st.socks_port = 12345;
    st.http_port = 12346;
    st.mode = "proxy".into();
    st.window = Some(store::WinRect {
        x: 120.0,
        y: 90.0,
        w: 1040.0,
        h: 720.0,
        maximized: false,
    });
    st.save(&path).map_err(|e| diag::plain(&format!("could not save: {e}")))?;
    let back = store::AppState::load(&path);
    if back.socks_port != 12345 || back.http_port != 12346 || back.mode != "proxy" {
        return Err("the settings did not come back as they were saved".into());
    }
    if back.window.map(|w| (w.w, w.h)) != Some((1040.0, 720.0)) {
        return Err("the window position did not come back".into());
    }
    // a damaged file must not stop the app: it falls back to defaults
    std::fs::write(&path, b"{ this is not json").map_err(|e| e.to_string())?;
    let broken = store::AppState::load(&path);
    if broken.socks_port != 10808 || broken.mode != "vpn" {
        return Err("a damaged settings file did not fall back to the defaults".into());
    }
    let _ = std::fs::remove_file(&path);
    Ok("settings and window position survive a save and a load; a damaged file falls back to defaults".into())
}

/// One HTTP request through the core's SOCKS port, so the core itself makes the
/// connection we then read about.
/// The same request, but the connection is returned still open, so the socket
/// table can be read while the row exists.
fn socks_get_held(
    socks: u16,
    target: u16,
    path: &str,
    secret: &str,
) -> Result<(String, TcpStream), String> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], socks));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1000))
        .map_err(|e| format!("socks port: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    s.write_all(&[5, 1, 0]).map_err(|e| e.to_string())?;
    let mut hello = [0u8; 2];
    s.read_exact(&mut hello).map_err(|e| format!("socks greeting: {e}"))?;
    if hello != [5, 0] {
        return Err("the core refused the socks greeting".into());
    }
    let mut req = vec![5, 1, 0, 1, 127, 0, 0, 1];
    req.extend_from_slice(&target.to_be_bytes());
    s.write_all(&req).map_err(|e| e.to_string())?;
    let mut rep = [0u8; 10];
    s.read_exact(&mut rep).map_err(|e| format!("socks reply: {e}"))?;
    if rep[1] != 0 {
        return Err(format!("the core could not open the connection (code {})", rep[1]));
    }
    let get = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {secret}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    s.write_all(get.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > 8_000_000 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let body = stats::parse_http(&String::from_utf8_lossy(&buf))?;
    Ok((body, s))
}
