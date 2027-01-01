//! Starting, watching and stopping the bundled sing-box core on Windows.

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type Logs = crate::Logs;

pub fn new_logs() -> Logs {
    Arc::new(Mutex::new(crate::LogLines::default()))
}

/// Keep what the log holds as a file, then empty it.
///
/// The panel is what the user is looking at, and it has to be this session and
/// nothing else. The lines are not thrown away: they go to `log-previous.txt`
/// in the data folder, which is the file to send after something went wrong.
/// One file, overwritten each time, so a session that logs heavily cannot fill
/// the disk.
pub fn rotate(logs: &Logs) {
    crate::dials::reset();
    if let Ok(mut g) = logs.lock() {
        if g.is_empty() {
            return;
        }
        let mut text = String::with_capacity(g.iter().map(|l| l.len() + 1).sum());
        for line in g.iter() {
            text.push_str(line);
            text.push('\n');
        }
        let dir = crate::store::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("log-previous.txt"), text);
        g.clear();
    }
}

pub fn push(logs: &Logs, line: impl Into<String>) {
    let line = strip_ansi(&line.into());
    crate::dials::feed(&line);
    // a certificate the core refused is a fact about the server, and it belongs
    // on the card rather than in a log line nobody reads
    crate::cert::note_line(&line);
    crate::stats::note_line(&line);
    if let Ok(mut g) = logs.lock() {
        if g.len() > 2000 {
            g.pop_front();
        }
        g.push_back(line);
        // the count is what tells a reader whether a line arrived or one arrived
        // and one left, which the length cannot say once the queue is at its cap
        g.pushed += 1;
    }
}

/// sing-box writes coloured output; the log panel draws plain text, so drop the
/// escape sequences instead of showing them raw.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for n in it.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
                continue;
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Look for a bundled core next to our own exe, or in its `core` subfolder.
///
/// The app data folder used to be in this list and it is gone: this app runs
/// elevated, it starts what it finds here, and it starts it once just to ask
/// the core what version it is - so a `sing-box.exe` dropped in a folder any
/// process running as the user can write would have run with the admin token.
/// The search and the check that the answer really is inside the app's own
/// folder live in `crate::corepath`, where they can be tested.
pub fn find_exe(exe_dir: &Path, name: &str) -> Option<PathBuf> {
    crate::corepath::find(exe_dir, std::env::current_exe().ok().as_deref(), name)
}

pub fn find_vpn_core(exe_dir: &Path) -> Option<PathBuf> {
    find_exe(exe_dir, "sing-box.exe")
}

/// The adapter library the core needs for VPN mode. Its absence is a plain
/// sentence in the window, not a core stack trace.
pub fn find_wintun(exe_dir: &Path) -> Option<PathBuf> {
    find_exe(exe_dir, "wintun.dll")
}

/// The core dies with this process, however this process ends.
///
/// A child is not killed when its parent dies on Windows: it is re-parented and
/// keeps running. That is how a quit during a connect, a crash, or a kill from
/// Task Manager used to leave a sing-box holding the fixed ports, and the next
/// connect then failed with "Port N is already in use by another program". The
/// job object closes that door for every path at once, including the paths that
/// do not exist yet: the job carries JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, so when
/// the last handle to it closes, which happens when this process ends, every
/// process in the job is killed.
#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// The one job this process keeps. Held for the life of the process: the
    /// handle closing is the signal that kills the members.
    static JOB: Mutex<Option<usize>> = Mutex::new(None);

    pub fn adopt(child: &std::process::Child) -> Result<(), String> {
        let mut guard = JOB
            .lock()
            .map_err(|_| "the job object lock is poisoned".to_string())?;
        if guard.is_none() {
            unsafe {
                let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if h == 0 {
                    return Err("could not create the job object".to_string());
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    h,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    CloseHandle(h);
                    return Err("could not set the job's kill-on-close limit".to_string());
                }
                *guard = Some(h as usize);
            }
        }
        let job = guard.unwrap_or(0) as HANDLE;
        let ok = unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            return Err("could not put the core in the job object".to_string());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod job {
    pub fn adopt(_child: &std::process::Child) -> Result<(), String> {
        Ok(())
    }
}

/// The last start's two halves, in milliseconds: the digest taken through the
/// held handle, and the spawn that followed it.
///
/// "start 969 ms" is one number for two very different costs - reading and
/// hashing 58 MB of exe, and asking Windows to create a process out of it - and
/// they are fixed in different ways. Kept here rather than threaded through the
/// return type so every caller reports it without changing its signature.
static LAST_START_MS: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// `(digest_ms, spawn_ms)` for the most recent start on this thread's process.
pub fn last_start_parts() -> Option<(f64, f64)> {
    LAST_START_MS.lock().ok().and_then(|v| *v)
}

/// The core's digest, hashed once per core file for the life of the process.
///
/// Hashing 58 MB cost 285 ms on a CI runner and the spawn that followed cost 2 ms
/// (the self-test prints both), so the hash is the part of a connect he can feel.
/// The handle taken by `open_pinned` is kept here rather than dropped after the
/// spawn: with `FILE_SHARE_READ` held, nothing can write, rename or delete the
/// file, so the digest taken through it still means the same thing on the next
/// connect. The reuse is not a cache with a weak key; it is the same file, still
/// unswappable, already hashed.
///
/// Where the platform cannot hold a file that way, the pin is not used and every
/// check hashes again. `release_core_pin` is for the update path, which has to
/// replace the file: it drops the handle, and the next connect hashes the new one.
struct PinnedCore {
    path: std::path::PathBuf,
    size: u64,
    digest: String,
    _file: std::fs::File,
}

static PINNED_CORE: std::sync::Mutex<Option<PinnedCore>> = std::sync::Mutex::new(None);

/// What a check decided: reuse the digest taken earlier, or hash now.
#[derive(Debug, PartialEq, Eq)]
enum Check {
    Reuse,
    Hash,
}

/// The rule, in one place so it can be tested: reuse only when the platform can
/// hold the file, and only for the same path.
fn decide(cached: Option<&std::path::Path>, core: &Path, can_pin: bool) -> Check {
    match cached {
        Some(p) if can_pin && p == core => Check::Reuse,
        _ => Check::Hash,
    }
}

/// Drop the held handle, so the file can be replaced. Called by the update path.
pub fn release_core_pin() {
    if let Ok(mut g) = PINNED_CORE.lock() {
        *g = None;
    }
}

/// `(bytes, sha256)` for the core, from the held handle when there is one.
fn verified_core(core: &Path) -> Result<(u64, String), String> {
    let cached_path = PINNED_CORE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|p| p.path.clone()));
    if decide(cached_path.as_deref(), core, crate::hashfile::can_pin()) == Check::Reuse {
        if let Ok(g) = PINNED_CORE.lock() {
            if let Some(p) = g.as_ref() {
                return Ok((p.size, p.digest.clone()));
            }
        }
    }
    let mut pinned = crate::hashfile::open_pinned(core)
        .map_err(|e| format!("the core at {} {e}", core.display()))?;
    let (size, digest) = pinned
        .measure()
        .map_err(|e| format!("the core at {} {e}", core.display()))?;
    if crate::hashfile::can_pin() {
        if let Ok(mut g) = PINNED_CORE.lock() {
            *g = Some(PinnedCore {
                path: core.to_path_buf(),
                size,
                digest: digest.clone(),
                _file: pinned.into_file(),
            });
        }
    }
    Ok((size, digest))
}

/// Run something with the core, but only after the same gate `start` uses.
///
/// Every path that executes the core has to pass through here: `core_version`,
/// the config check, and `start` itself. Before this, only `start` verified the
/// file, so a sing-box.exe dropped next to the app was executed - as
/// Administrator, at every launch, from a thread - by the version query and by
/// the self-test's first step, and the digest check came later, if at all. The
/// check is the pure `coresrc::check` rule, so there is one set of sentences.
pub fn with_verified_core<T>(core: &Path, run: impl FnOnce(&Path) -> T) -> Result<T, String> {
    let (size, digest) = verified_core(core)?;
    if let Err(why) = crate::coresrc::check(size, &digest) {
        return Err(format!(
            "{why} (found at {}, {size} bytes, sha256 {digest})",
            core.display()
        ));
    }
    Ok(run(core))
}

/// The adapter library, checked against its pin before anything loads it.
///
/// A missing wintun.dll is the window's plain sentence, not an error here: the
/// caller already says it. A present one that is not the file we shipped is an
/// error, because the core is about to load it.
pub fn verified_wintun(exe_dir: &Path) -> Result<Option<PathBuf>, String> {
    let Some(dll) = find_wintun(exe_dir) else {
        return Ok(None);
    };
    let (size, digest) = crate::hashfile::measure(&dll)
        .map_err(|e| format!("wintun.dll at {} {e}", dll.display()))?;
    crate::coresrc::check_wintun(size, &digest)
        .map_err(|why| format!("{why} (found at {}, {size} bytes, sha256 {digest})", dll.display()))?;
    Ok(Some(dll))
}

pub fn start(core: &Path, config: &Path, logs: Logs, insecure_ciphers: bool) -> Result<Child, String> {
    // The file that runs is the file that was verified. Everything below this
    // line ends in Administrator: this process creates the adapter, rewrites the
    // routes and is the one thing on the machine allowed past the filters, and
    // until now any sing-box.exe that happened to sit next to the app was started
    // without a look at it. The check is the same pure `coresrc::check` the
    // update path uses, so there is one rule and one set of sentences.
    // One open, not two. Measuring and then starting by path would hash one file
    // and run whatever is at that path a moment later; this handle is held until
    // the child exists, and on Windows it cannot be written, renamed or deleted
    // while it is held, so the bytes that were checked are the bytes that run.
    // The adapter library is loaded by the core a moment from now, so it is
    // checked first: a replaced dll used to run with the core's rights and was
    // never looked at.
    if let Some(dir) = core.parent() {
        verified_wintun(dir)?;
    }
    let hash_t0 = std::time::Instant::now();
    let (size, digest) = verified_core(core)?;
    if let Err(why) = crate::coresrc::check(size, &digest) {
        return Err(format!(
            "{why} (found at {}, {size} bytes, sha256 {digest})",
            core.display()
        ));
    }
    push(
        &logs,
        format!(
            "Core verified before starting: {size} bytes, sha256 {}.",
            &digest[..16]
        ),
    );
    // a new core knows nothing yet: the wait for its stats endpoint starts from
    // "it has not said anything"
    crate::stats::reset_listening();
    let mut cmd = Command::new(core);
    cmd.arg("run")
        .arg("--disable-color")
        .arg("-c")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    if insecure_ciphers {
        // Go disables static-RSA key exchange by default; this is the switch
        // that puts it back. Verified: without it the server sees no shared
        // cipher, with it the RSA handshake completes.
        cmd.env("GODEBUG", "tlsrsakex=1");
    }
    let digest_ms = hash_t0.elapsed().as_secs_f64() * 1000.0;
    let spawn_t0 = std::time::Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start the core: {e}"))?;
    let spawn_ms = spawn_t0.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut v) = LAST_START_MS.lock() {
        *v = Some((digest_ms, spawn_ms));
    }
    // The handle stays held, in PINNED_CORE, for the next connect: the digest
    // above is only worth reusing while nothing can swap the file, and holding it
    // is what guarantees that. The update path calls release_core_pin first.
    // Before anything reads its output: a core that is not in the job is a core
    // that can outlive this process, and that is the orphan the fixed ports
    // belong to. A failure here is said rather than swallowed, because the
    // guarantee is then only as good as the next quit path.
    if let Err(e) = job::adopt(&child) {
        push(&logs, format!("warning: {e}; the core will not be killed if this window dies."));
    }
    if let Some(out) = child.stdout.take() {
        pump(out, logs.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, logs);
    }
    Ok(child)
}

fn pump<R: std::io::Read + Send + 'static>(r: R, logs: Logs) {
    crate::cpuprof::spawn_named("core-log", move || {
        let br = BufReader::new(r);
        for line in br.lines().map_while(Result::ok) {
            // the core's own words, with anything that looks like a credential
            // taken out: this line goes to the log and to the bundle he sends
            let l = crate::scrub::scrub(line.trim());
            if !l.is_empty() {
                push(&logs, l);
            }
        }
    });
}

pub fn port_open(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

/// `xray version` first line, for the About row.
pub fn core_version(core: &Path) -> Option<String> {
    // The version query used to run whatever file was at that path, on a thread,
    // at every launch, in the elevated process - before any digest was checked.
    with_verified_core(core, |_| ()).ok()?;
    let run = |args: &[&str]| -> Option<String> {
        let out = Command::new(core)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let t = crate::scrub::scrub(String::from_utf8_lossy(&out.stdout).trim());
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    };
    // `version -n` prints the bare version number
    if let Some(v) = run(&["version", "-n"]) {
        let v = v.lines().next().unwrap_or("").trim().to_string();
        if !v.is_empty() && v != "unknown" {
            return Some(v);
        }
    }
    let full = run(&["version"])?;
    let first = full.lines().next().unwrap_or("").trim().to_string();
    let tok = first.split_whitespace().last().unwrap_or("").to_string();
    if tok.is_empty() || tok == "unknown" {
        None
    } else {
        Some(tok)
    }
}

/// Validate a sing-box config with `sing-box check`.
pub fn check_singbox(core: &Path, config: &Path) -> Result<(), String> {
    check_with(core, &["check", "-c"], config)
}

/// The same check, but returning what the core said when it accepted the
/// config: a core can take a config and warn that a field in it no longer means
/// what it used to, and that warning is the only place it says so.
pub fn check_output(core: &Path, config: &Path) -> Result<String, String> {
    with_verified_core(core, |_| ())?;
    let out = Command::new(core)
        .arg("check")
        .arg("-c")
        .arg(config)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run the core to test the config: {e}"))?;
    let mut msg = crate::scrub::scrub(&String::from_utf8_lossy(&out.stderr));
    msg.push_str(&String::from_utf8_lossy(&out.stdout));
    if out.status.success() {
        Ok(msg.trim().to_string())
    } else {
        Err(format!("the core rejected this config: {}", msg.trim()))
    }
}

fn check_with(core: &Path, args: &[&str], config: &Path) -> Result<(), String> {
    with_verified_core(core, |_| ())?;
    let mut cmd = Command::new(core);
    for a in args {
        cmd.arg(a);
    }
    let out = cmd
        .arg(config)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run the core to test the config: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let mut msg = crate::scrub::scrub(&String::from_utf8_lossy(&out.stderr));
        msg.push_str(&String::from_utf8_lossy(&out.stdout));
        Err(format!("the core rejected this config: {}", msg.trim()))
    }
}


/// Ask the Application log about this process. Windows only, and quiet: a
/// record that is not there (no EventID 1000, or a log this account cannot
/// read) is `None`, not an error to show.
#[cfg(windows)]
pub fn windows_fault(pid: u32) -> Option<crate::crash::Fault> {
    let out = std::process::Command::new("wevtutil")
        .args([
            "qe",
            "Application",
            "/q:*[System[(EventID=1000)]]",
            "/c:5",
            "/rd:true",
            "/f:text",
        ])
        .output()
        .ok()?;
    let text = crate::scrub::scrub(&String::from_utf8_lossy(&out.stdout));
    crate::crash::faulting_module(&text, pid)
}

/// Nothing to ask on anything that is not Windows.
#[cfg(not(windows))]
pub fn windows_fault(_pid: u32) -> Option<crate::crash::Fault> {
    None
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    /// The reuse rule: only for the same path, and only where the platform can
    /// hold the file open against replacement. Anywhere else the check hashes
    /// again rather than trusting a digest that could describe another file.
    #[test]
    fn a_digest_is_reused_only_where_it_still_means_the_same_file() {
        let p = std::path::Path::new("C:/app/core/sing-box.exe");
        let other = std::path::Path::new("C:/app/core/other.exe");
        assert_eq!(decide(Some(p), p, true), Check::Reuse);
        assert_eq!(decide(Some(p), other, true), Check::Hash, "a different core is a different file");
        assert_eq!(
            decide(Some(p), p, false),
            Check::Hash,
            "without a handle that stops replacement, the digest is not worth reusing"
        );
        assert_eq!(decide(None, p, true), Check::Hash, "nothing hashed yet");
    }

    /// A core that is not the one this build expects is not executed at all.
    ///
    /// The defect this pins: `core_version` ran the file first and asked
    /// afterwards - if it asked at all - so a dropped sing-box.exe ran as
    /// Administrator at every launch. The gate has to come before the process, and
    /// the way to prove it is a file that is not the core and a closure that must
    /// not run.
    #[test]
    fn an_unpinned_core_never_runs() {
        let dir = std::env::temp_dir().join(format!("v2r-gate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let fake = dir.join("sing-box.exe");
        std::fs::write(&fake, b"not the core").unwrap();
        let mut ran = false;
        let out = with_verified_core(&fake, |_| {
            ran = true;
        });
        assert!(out.is_err(), "a file that is not the pinned core must be refused");
        assert!(!ran, "the core ran before the digest was checked");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Releasing the pin is what lets an update replace the file, and the next
    /// check hashes again.
    #[test]
    fn releasing_the_pin_makes_the_next_check_hash_again() {
        release_core_pin();
        assert!(PINNED_CORE.lock().map(|g| g.is_none()).unwrap_or(false));
    }
}
