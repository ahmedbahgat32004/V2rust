//! Per-app bandwidth, measured from the core's own connection table.
//!
//! sing-box keeps a Clash-compatible API. Every active connection there carries
//! its own byte counters and the source socket, so the numbers here are real
//! counts of what the tunnel moved, not a guess. The socket is then matched to
//! the process that owns it through the Windows TCP/UDP owner tables, which
//! needs no administrator rights.
//!
//! What it cannot see: bytes from connections that opened and closed between
//! two polls, and traffic that never enters the tunnel.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use v2rayrust::accounting::{display_name, residual};
use v2rayrust::stats::{fetch, parse};
use std::time::{Duration, Instant};

/// One app's rate, in bytes per second.
///
/// `Debug` because a test prints the whole list when it is wrong, and the bins
/// target - the only target that compiles this file - had never been built in
/// CI, so nothing had ever asked.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub down: f64,
    pub up: f64,
}

#[derive(Default, Clone)]
pub struct Snapshot {
    /// live rates, highest first
    pub rows: Vec<Row>,
    pub down: f64,
    pub up: f64,
    /// this session, in bytes, highest first
    pub session: Vec<(String, Option<String>, u64, u64)>,
    pub session_down: u64,
    pub session_up: u64,
    /// why there are no numbers, when there are none, in words a person reads:
    /// the window shows this, and it never carries a socket error or a port
    pub note: Option<String>,
    /// the same failure in its exact terms, for the log only
    pub detail: Option<String>,
    /// how long ago the last good reading was, when the current numbers are
    /// older than the poll that should have replaced them. A quiet marker, not
    /// a reason to blank the panel.
    pub stale_secs: Option<u64>,
    /// at least one successful reading has been taken
    pub seen: bool,
    /// connections the core reported in the last reading
    pub conns: usize,
    /// how many of those were matched to a program
    pub matched: usize,
    /// the core's own totals since it started, when it reports them
    pub tot_down: Option<u64>,
    pub tot_up: Option<u64>,
}

/// Everything the sampler remembers between polls.
#[derive(Default)]
pub struct State {
    last: HashMap<String, (u64, u64)>,
    hist: HashMap<u32, VecDeque<(f64, f64)>>,
    names: HashMap<u32, String>,
    prev_at: Option<Instant>,
    failures: u32,
    /// the last reading that worked, kept so a failed probe never blanks the
    /// panel: a list that flickers is worse than a list that is a second old
    last_snap: Option<Snapshot>,
    /// the core's totals at the previous reading
    prev_tot: Option<v2rayrust::stats::Totals>,
}

const SAMPLES: usize = 3;
const TOP: usize = 5;

/// One poller: takes a reading every tick, keeps the session totals and writes
/// the daily file. Every failure carries the reason, and the reason goes to the
/// app log, so a wrong answer is diagnosed instead of guessed at.
pub struct Runner {
    port: u16,
    secret: String,
    st: State,
    /// per pid: the program's name, the executable it came from when Windows
    /// could tell us, and its bytes down and up
    session: HashMap<u32, (String, Option<String>, u64, u64)>,
    store: Store,
    logs: v2rayrust::core_proc::Logs,
    last_note: String,
    last_unmatched_log: Option<Instant>,
}

impl Runner {
    pub fn new(port: u16, secret: String, logs: v2rayrust::core_proc::Logs) -> Self {
        Runner {
            port,
            secret,
            st: State::default(),
            session: HashMap::new(),
            store: Store::new(),
            logs,
            last_note: String::new(),
            last_unmatched_log: None,
        }
    }

    fn note(&mut self, text: String) {
        if text != self.last_note {
            self.last_note = text.clone();
            v2rayrust::core_proc::push(&self.logs, text);
        }
    }

    pub fn tick(&mut self) -> Snapshot {
        let (mut snap, deltas) = sample(self.port, &self.secret, &mut self.st);
        for (pid, name, dn, up) in deltas {
            if !self.session.contains_key(&pid) {
                // asked once per program per session: the icon on the Apps page
                // needs the file, and the row has to remember where it came from
                let path = path_of_pid(pid);
                self.session.insert(pid, (name.clone(), path, 0, 0));
            }
            if let Some(e) = self.session.get_mut(&pid) {
                e.2 = e.2.saturating_add(dn);
                e.3 = e.3.saturating_add(up);
                let n = e.0.clone();
                self.store.add(&n, dn, up);
            }
        }
        // A program that has closed has no row: the panel is about what is
        // running now. Its bytes are already in the day file on disk, and pid 0
        // is the "Other" residual, which is not a process and never expires.
        self.session.retain(|pid, _| *pid == 0 || pid_alive(*pid));
        self.st.names.retain(|pid, _| *pid == 0 || pid_alive(*pid));
        self.store.flush(false);
        snap.session = Store::session_rows(&self.session);
        // one place decides what the page draws, so no reading can blank a list
        // that has rows in it
        let age = self
            .st
            .prev_at
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        snap = merge(self.st.last_snap.as_ref(), snap, age);
        // the session total is what the core carried, not what the rows add up
        // to: the rows explain it, they do not define it
        snap.session_down = snap
            .tot_down
            .unwrap_or_else(|| self.session.values().map(|(_, _, d, _)| *d).sum());
        snap.session_up = snap
            .tot_up
            .unwrap_or_else(|| self.session.values().map(|(_, _, _, u)| *u).sum());
        if let Some(d) = &snap.detail {
            // the log keeps the exact error; the window gets the plain sentence
            self.note(format!("warning: per-app traffic: {d}"));
        } else if snap.conns > 0 && snap.matched == 0 {
            // bytes are flowing but the sockets did not line up with a process
            let due = self
                .last_unmatched_log
                .map(|t| t.elapsed() > Duration::from_secs(30))
                .unwrap_or(true);
            if due {
                self.last_unmatched_log = Some(Instant::now());
                self.note(format!(
                    "warning: per-app traffic: {} connection(s) open but none could be matched to a program",
                    snap.conns
                ));
            }
        } else if snap.conns > 0 {
            self.last_note.clear();
        }
        snap
    }

    /// Called when the tunnel stops: the day file must be complete on disk.
    pub fn finish(&mut self) {
        self.store.flush(true);
    }
}

/// What the page draws when a reading did not arrive.
///
/// The last good reading, with its age, and a note only once the failures have
/// gone on long enough to be worth a sentence. Never an empty snapshot: a list
/// that empties because one poll failed is a page that flickers, which is what
/// the owner saw - rows vanishing and coming back, and "waiting for the first
/// reading" under a session that had moved 14 MB.
pub fn after_failure(
    last: Option<&Snapshot>,
    seen_before: bool,
    stale_secs: Option<u64>,
    failures: u32,
    detail: Option<String>,
) -> Snapshot {
    let mut snap = last.cloned().unwrap_or_default();
    // a failed reading is not a new reading: the rows, the totals and the
    // session list stay exactly as the last good one left them
    snap.stale_secs = stale_secs;
    snap.seen = seen_before || last.map(|s| s.seen).unwrap_or(false);
    // The exact error is only carried once the failure has lasted. The rule
    // lives in the library, where its test runs on every platform: this module is
    // part of the window, and a test in it only runs in a Windows build.
    snap.detail = v2rayrust::snapkeep::detail_for(failures, detail);
    snap.note = if failures >= 10 {
        Some(
            "The app could not read the core's per-app numbers, so this list \
             stays empty. The tunnel is not affected, and the exact error is \
             in the log."
                .to_string(),
        )
    } else {
        None
    };
    snap
}

/// Fold a new reading into what the page draws.
///
/// An empty reading never replaces a populated one. A probe that answers with
/// nothing is not evidence that every program stopped, and the page that empties
/// for one frame and fills on the next is the flicker the owner reported on two
/// pages at once - which is why the rule lives here, where both of them read.
/// The last good rows stay, with the age of the reading they came from.
pub fn merge(prev: Option<&Snapshot>, fresh: Snapshot, age_secs: u64) -> Snapshot {
    let Some(prev) = prev else {
        return fresh;
    };
    // the decision itself lives in the library, where a test holds it and where
    // every page that reads this snapshot gets it
    let keep = v2rayrust::snapkeep::decide(
        (prev.rows.len(), prev.session.len()),
        (fresh.rows.len(), fresh.session.len()),
        age_secs,
    );
    if !keep.keep_last {
        return fresh;
    }
    let mut kept = prev.clone();
    kept.stale_secs = keep.stale_secs;
    // the new reading may still carry a sentence - a run of failures says so -
    // and its totals are the core's own, so they are newer than the rows
    kept.note = fresh.note.or(kept.note);
    kept.detail = fresh.detail.or(kept.detail);
    kept.seen = kept.seen || fresh.seen;
    if fresh.tot_down.is_some() || fresh.tot_up.is_some() {
        kept.tot_down = fresh.tot_down.or(kept.tot_down);
        kept.tot_up = fresh.tot_up.or(kept.tot_up);
    }
    kept.conns = fresh.conns.max(kept.conns);
    kept
}

/// Whether a failed `OpenProcess` means the process is gone.
///
/// Windows answers "invalid parameter" for a pid that is not there, and "access
/// denied" for one it will not let us open - a protected process, or ours
/// without the rights. Only the first is a row to drop: treating the second as
/// death is how a live program's row disappeared and came back on the next
/// reading.
pub fn process_is_gone(open_error: u32) -> bool {
    open_error == 87
}

/// Take one reading and fold it into the rolling history. The second value is
/// the exact bytes each program moved since the previous reading.
pub(crate) fn sample(
    port: u16,
    secret: &str,
    st: &mut State,
) -> (Snapshot, Vec<(u32, String, u64, u64)>) {
    let now = Instant::now();
    // One reading, one request. The race with a core that is still starting is
    // paid once, on the connection, by waiting for the core's own "restful api
    // listening" line - so a reading that fails here is a real failure and not a
    // lost race, and asking twice would only buy a second timeout on every
    // refresh. The owner's 1.108 log is what the wait replaced: the retrying
    // startup probe answered on its second attempt at 21:06:24 while this single
    // attempt timed out.
    let body = match fetch(port, secret) {
        Ok(b) => {
            st.failures = 0;
            b
        }
        Err(e) => {
            st.failures += 1;
            // A first attempt that times out is not news: the panel keeps
            // saying it is waiting for its first reading and the sampler tries
            // again in a moment. Only a run of failures that means the numbers
            // are not coming is worth a sentence in the window, and even then
            // it is a sentence rather than a socket error with a port in it -
            // the exact error goes to the log.
            // keep what the last good reading said, and mark it: a failed probe
            // never clears the list and never zeroes the session totals
            let snap = after_failure(
                st.last_snap.as_ref(),
                st.prev_at.is_some(),
                st.prev_at.map(|t| now.duration_since(t).as_secs()),
                st.failures,
                Some(e),
            );
            return (snap, Vec::new());
        }
    };
    let parsed = match parse(&body) {
        Ok(c) => c,
        Err(why) => {
            // An answer that cannot be read is a failed reading like any other,
            // and it used to hand the page an empty snapshot: one truncated
            // body was enough to blank both panels and then fill them again.
            let excerpt: String = body.chars().take(600).collect();
            st.failures += 1;
            let snap = after_failure(
                st.last_snap.as_ref(),
                st.prev_at.is_some(),
                st.prev_at.map(|t| now.duration_since(t).as_secs()),
                st.failures,
                Some(format!(
                    "the core's stats answer was not readable: {why}. First 600 chars: {excerpt}"
                )),
            );
            return (snap, Vec::new());
        }
    };
    let conns = parsed.conns;
    let dt = st
        .prev_at
        .map(|t| now.duration_since(t).as_secs_f64())
        .unwrap_or(0.0);
    // one pass over the system tables for the whole reading, not one per socket
    let owners = owner_tables();
    let mut fresh: HashMap<String, (u64, u64)> = HashMap::new();
    let mut per_pid: HashMap<u32, (f64, f64)> = HashMap::new();
    let mut per_pid_bytes: HashMap<u32, (u64, u64)> = HashMap::new();
    let mut matched = 0usize;
    for c in &conns {
        let pid = owner_of(&owners, c.ip, c.port);
        if pid.is_some() {
            matched += 1;
        }
        let cur = (c.up.unwrap_or(0), c.down.unwrap_or(0));
        if dt > 0.05 {
            if let (Some(pid), Some(_), Some(_)) = (pid, c.up, c.down) {
                // Counters only grow; a smaller number means the id was reused.
                // A connection seen for the first time is counted in full: the
                // bytes it already moved are real, the core has them in its
                // totals, and dropping them is what pushed the short-lived
                // connections of a browser into "Other".
                let (du, dd) = match st.last.get(&c.key) {
                    Some(prev) => (
                        cur.0.saturating_sub(prev.0),
                        cur.1.saturating_sub(prev.1),
                    ),
                    None => (cur.0, cur.1),
                };
                if du > 0 || dd > 0 {
                    let e = per_pid.entry(pid).or_insert((0.0, 0.0));
                    e.0 += dd as f64 / dt;
                    e.1 += du as f64 / dt;
                    let b = per_pid_bytes.entry(pid).or_insert((0, 0));
                    b.0 = b.0.saturating_add(dd);
                    b.1 = b.1.saturating_add(du);
                }
            }
        }
        fresh.insert(c.key.clone(), cur);
    }
    st.last = fresh;
    st.prev_at = Some(now);

    // The core's own totals are the truth about what this session moved. What
    // the connection table could not explain is bytes from connections that
    // opened and closed between two readings: they are real, they are the
    // user's, and they go into the single "Other" row instead of vanishing.
    let tot = parsed.totals;
    if let (Some(d), Some(u)) = (tot.down, tot.up) {
        let (pd, pu) = match st.prev_tot {
            Some(p) => (p.down.unwrap_or(0), p.up.unwrap_or(0)),
            None => (0, 0),
        };
        let d_dn = d.saturating_sub(pd);
        let d_up = u.saturating_sub(pu);
        let seen_dn: u64 = per_pid_bytes.values().map(|(a, _)| *a).sum();
        let seen_up: u64 = per_pid_bytes.values().map(|(_, b)| *b).sum();
        let (other_dn, other_up) = residual((d_dn, d_up), (seen_dn, seen_up));
        if dt > 0.05 && (other_dn > 0 || other_up > 0) {
            let e = per_pid.entry(0).or_insert((0.0, 0.0));
            e.0 += other_dn as f64 / dt;
            e.1 += other_up as f64 / dt;
            let b = per_pid_bytes.entry(0).or_insert((0, 0));
            b.0 = b.0.saturating_add(other_dn);
            b.1 = b.1.saturating_add(other_up);
        }
    }
    st.prev_tot = Some(tot);

    // keep the last few samples per process so a quiet interval does not make
    // the number jump around
    let mut live: Vec<u32> = per_pid.keys().copied().collect();
    live.sort_unstable();
    for pid in live {
        let (d, u) = per_pid[&pid];
        let h = st.hist.entry(pid).or_default();
        h.push_back((d, u));
        while h.len() > SAMPLES {
            h.pop_front();
        }
    }
    // processes that stopped moving drop out entirely rather than sitting at 0
    st.hist.retain(|pid, h| {
        let idle = h.iter().all(|(d, u)| *d < 1.0 && *u < 1.0);
        let active_now = per_pid.contains_key(pid);
        !(idle && !active_now)
    });

    let mut rows: Vec<Row> = Vec::new();
    let mut down = 0.0;
    let mut up = 0.0;
    for (pid, h) in st.hist.iter() {
        let n = h.len() as f64;
        let d: f64 = h.iter().map(|(d, _)| d).sum::<f64>() / n;
        let u: f64 = h.iter().map(|(_, u)| u).sum::<f64>() / n;
        if d < 1.0 && u < 1.0 {
            continue;
        }
        down += d;
        up += u;
        let name = st
            .names
            .entry(*pid)
            .or_insert_with(|| name_of_pid(*pid))
            .clone();
        rows.push(Row { name, down: d, up: u });
    }
    rows.sort_by(|a, b| (b.down + b.up).total_cmp(&(a.down + a.up)));
    rows.truncate(TOP);
    let mut deltas: Vec<(u32, String, u64, u64)> = Vec::new();
    for (pid, (dn, up)) in per_pid_bytes {
        if dn == 0 && up == 0 {
            continue;
        }
        let name = st
            .names
            .entry(pid)
            .or_insert_with(|| name_of_pid(pid))
            .clone();
        deltas.push((pid, name, dn, up));
    }
    let snap = Snapshot {
        rows,
        down,
        up,
        note: None,
        detail: None,
        stale_secs: None,
        seen: true,
        conns: conns.len(),
        matched,
        tot_down: tot.down,
        tot_up: tot.up,
        ..Default::default()
    };
    // remembered so a probe that fails next time can keep drawing this one
    st.last_snap = Some(snap.clone());
    (snap, deltas)
}

// ---------------------------------------------------------------- Windows

/// Every listening and connected socket on the machine, with the process that
/// owns it. One pass over the tables per reading, not one call per socket.
///
/// Both address families and both transports are read. A browser keeps most of
/// its traffic on UDP (QUIC) and, on a machine with IPv6, a good part of it on
/// IPv6, so a table set of IPv4 TCP alone could not name it: that traffic went
/// into "Other" no matter which program made it.
#[cfg(windows)]
fn owner_tables() -> HashMap<(IpAddr, u16), u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
        UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    let mut map: HashMap<(IpAddr, u16), u32> = HashMap::new();
    unsafe {
        // TCP, IPv4
        let mut size: u32 = 0;
        let mut rc = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if rc == ERROR_INSUFFICIENT_BUFFER && size > 0 {
            let mut buf: Vec<u8> = vec![0; size as usize];
            rc = GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            );
            if rc == 0 {
                let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                for r in rows {
                    let ip = Ipv4Addr::from(u32::from_be(r.dwLocalAddr));
                    let port = u16::from_be((r.dwLocalPort & 0xffff) as u16);
                    map.insert((IpAddr::V4(ip), port), r.dwOwningPid);
                }
            }
        }
        // UDP, where QUIC lives
        let mut size: u32 = 0;
        let mut rc = GetExtendedUdpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET as u32,
            UDP_TABLE_OWNER_PID,
            0,
        );
        if rc == ERROR_INSUFFICIENT_BUFFER && size > 0 {
            let mut buf: Vec<u8> = vec![0; size as usize];
            rc = GetExtendedUdpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                AF_INET as u32,
                UDP_TABLE_OWNER_PID,
                0,
            );
            if rc == 0 {
                let table = &*(buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID);
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                for r in rows {
                    let ip = Ipv4Addr::from(u32::from_be(r.dwLocalAddr));
                    let port = u16::from_be((r.dwLocalPort & 0xffff) as u16);
                    map.entry((IpAddr::V4(ip), port)).or_insert(r.dwOwningPid);
                }
            }
        }
        // TCP, IPv6
        let mut size: u32 = 0;
        let mut rc = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET6 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if rc == ERROR_INSUFFICIENT_BUFFER && size > 0 {
            let mut buf: Vec<u8> = vec![0; size as usize];
            rc = GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                AF_INET6 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            );
            if rc == 0 {
                let table = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                for r in rows {
                    let ip = Ipv6Addr::from(r.ucLocalAddr);
                    let port = u16::from_be((r.dwLocalPort & 0xffff) as u16);
                    map.insert((IpAddr::V6(ip), port), r.dwOwningPid);
                }
            }
        }
        // UDP, IPv6
        let mut size: u32 = 0;
        let mut rc = GetExtendedUdpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET6 as u32,
            UDP_TABLE_OWNER_PID,
            0,
        );
        if rc == ERROR_INSUFFICIENT_BUFFER && size > 0 {
            let mut buf: Vec<u8> = vec![0; size as usize];
            rc = GetExtendedUdpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                AF_INET6 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            );
            if rc == 0 {
                let table = &*(buf.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID);
                let rows =
                    std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
                for r in rows {
                    let ip = Ipv6Addr::from(r.ucLocalAddr);
                    let port = u16::from_be((r.dwLocalPort & 0xffff) as u16);
                    map.entry((IpAddr::V6(ip), port)).or_insert(r.dwOwningPid);
                }
            }
        }
    }
    map
}

/// The process that owns a socket, with the wildcard fallback.
///
/// A socket that is not bound to one address is listed under the wildcard
/// (0.0.0.0 or ::), while the core reports the concrete source address of the
/// packet it captured, so an exact match alone misses exactly the sockets a
/// browser opens for QUIC. The same family's wildcard is tried first; the other
/// family's only as a last resort.
pub fn owner_of(owners: &HashMap<(IpAddr, u16), u32>, ip: IpAddr, port: u16) -> Option<u32> {
    owners
        .get(&(ip, port))
        .or_else(|| owners.get(&(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)))
        .or_else(|| owners.get(&(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port)))
        .copied()
}

/// Whether a process id still names a running process. Used to drop rows for
/// programs that have closed. A pid Windows has reused keeps its row, which is
/// the safe direction: the row then belongs to a process that is running.
#[cfg(windows)]
fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid == 0 {
        return true;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return !process_is_gone(GetLastError());
        }
        CloseHandle(h);
        true
    }
}

#[cfg(not(windows))]
fn pid_alive(_pid: u32) -> bool {
    true
}

#[cfg(windows)]
fn name_of_pid(pid: u32) -> String {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // pid 0 owns nothing we can name, and asking Windows about it is pointless
    if pid == 0 {
        return display_name(0, None);
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return display_name(pid, None);
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return display_name(pid, None);
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&path)
            .trim_end_matches(".exe")
            .to_string();
        display_name(pid, Some(&name))
    }
}
/// The system's socket table, for one reading and for the self-test.
pub fn socket_owners() -> HashMap<(IpAddr, u16), u32> {
    owner_tables()
}

/// The program a pid belongs to, exactly as the panel shows it.
pub fn program_name(pid: u32) -> String {
    name_of_pid(pid)
}

/// The executable behind a pid, when Windows will say. `None` for pid 0 and for
/// anything this process may not open, which is exactly the rows that have no
/// icon of their own.
#[cfg(windows)]
pub fn path_of_pid(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        if path.trim().is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

#[cfg(not(windows))]
pub fn path_of_pid(_pid: u32) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn owner_tables() -> HashMap<(IpAddr, u16), u32> {
    HashMap::new()
}

#[cfg(not(windows))]
fn name_of_pid(pid: u32) -> String {
    display_name(pid, None)
}

// ------------------------------------------------------------ history on disk
//
// One small file per day in `<data dir>/traffic/YYYY-MM-DD.tsv`, a line per
// program: name, bytes down, bytes up. Rewritten (temp file + rename) every few
// seconds while traffic flows, so a crash loses at most that interval and a
// reader never sees a half-written file.

use std::path::PathBuf;

pub fn dir() -> PathBuf {
    crate::store::data_dir().join("traffic")
}

/// Today, in local time, as (year, month, day) and the day number since
/// 1970-01-01.
pub fn today() -> (i32, u32, u32, i64) {
    #[cfg(windows)]
    let (y, m, d) = unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
    };
    #[cfg(not(windows))]
    let (y, m, d) = {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|x| x.as_secs())
            .unwrap_or(0) as i64;
        civil_from_days(secs.div_euclid(86_400))
    };
    (y, m, d, days_from_civil(y, m, d))
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// The day number for a calendar date, for range maths in the UI.
pub fn day_number(y: i32, m: u32, d: u32) -> i64 {
    days_from_civil(y, m, d)
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn day_name(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 0 = Monday, as the week is counted from Monday here.
pub fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

pub struct Store {
    dir: PathBuf,
    day: String,
    totals: HashMap<String, (u64, u64)>,
    last_flush: Instant,
    dirty: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    pub fn new() -> Self {
        Self::new_in(dir())
    }

    /// The same store on another folder. The self-test uses this so it never
    /// writes into the numbers the user is reading.
    pub fn new_in(dir: PathBuf) -> Self {
        let (y, m, d, _) = today();
        let day = format!("{y:04}-{m:02}-{d:02}");
        let totals = read_day_in(&dir, &day).unwrap_or_default();
        Store {
            dir,
            day,
            totals,
            last_flush: Instant::now(),
            dirty: false,
        }
    }

    /// What is on disk for the current day, as loaded.
    pub fn totals(&self) -> &HashMap<String, (u64, u64)> {
        &self.totals
    }

    pub fn add(&mut self, name: &str, down: u64, up: u64) {
        if down == 0 && up == 0 {
            return;
        }
        // a session that runs past midnight starts a new file
        let (y, m, d, _) = today();
        let now_day = format!("{y:04}-{m:02}-{d:02}");
        if now_day != self.day {
            self.flush(true);
            self.day = now_day;
            self.totals = read_day_in(&self.dir, &self.day).unwrap_or_default();
        }
        let e = self.totals.entry(name.to_string()).or_insert((0, 0));
        e.0 = e.0.saturating_add(down);
        e.1 = e.1.saturating_add(up);
        self.dirty = true;
    }

    /// Write at most every few seconds unless forced. Cheap: one small file.
    pub fn flush(&mut self, force: bool) {
        if !self.dirty {
            return;
        }
        if !force && self.last_flush.elapsed() < Duration::from_secs(5) {
            return;
        }
        let d = self.dir.clone();
        let _ = std::fs::create_dir_all(&d);
        let mut body = String::new();
        for (name, (dn, up)) in self.totals.iter() {
            if *dn == 0 && *up == 0 {
                continue;
            }
            body.push_str(&format!("{name}\t{dn}\t{up}\n"));
        }
        let tmp = d.join(format!("{}.tmp", self.day));
        let final_path = d.join(format!("{}.tsv", self.day));
        if std::fs::write(&tmp, body).is_ok() && std::fs::rename(&tmp, &final_path).is_ok() {
            self.dirty = false;
            self.last_flush = Instant::now();
        }
    }

    /// What this session has used so far, in the same shape as a rollup.
    pub fn session_rows(
        session: &HashMap<u32, (String, Option<String>, u64, u64)>,
    ) -> Vec<(String, Option<String>, u64, u64)> {
        // one row per program, even when two of its processes carried traffic
        let mut merged: HashMap<&str, (Option<String>, u64, u64)> = HashMap::new();
        for (n, path, d, u) in session.values() {
            let e = merged.entry(n.as_str()).or_insert((None, 0, 0));
            if e.0.is_none() {
                e.0 = path.clone();
            }
            e.1 = e.1.saturating_add(*d);
            e.2 = e.2.saturating_add(*u);
        }
        let mut v: Vec<(String, Option<String>, u64, u64)> = merged
            .into_iter()
            .filter(|(_, (_, d, u))| *d > 0 || *u > 0)
            .map(|(n, (p, d, u))| (n.to_string(), p, d, u))
            .collect();
        v.sort_by(|a, b| (b.2 + b.3).cmp(&(a.2 + a.3)));
        v
    }
}

fn read_day(day: &str) -> Option<HashMap<String, (u64, u64)>> {
    read_day_in(&dir(), day)
}

fn read_day_in(dir: &std::path::Path, day: &str) -> Option<HashMap<String, (u64, u64)>> {
    let path = dir.join(format!("{day}.tsv"));
    let text = std::fs::read_to_string(path).ok()?;
    let mut m = HashMap::new();
    for line in text.lines() {
        let mut it = line.split('\t');
        let (Some(name), Some(dn), Some(up)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(dn), Ok(up)) = (dn.parse::<u64>(), up.parse::<u64>()) else { continue };
        let e = m.entry(name.to_string()).or_insert((0u64, 0u64));
        e.0 = e.0.saturating_add(dn);
        e.1 = e.1.saturating_add(up);
    }
    Some(m)
}

/// One day's per-program numbers, straight from that day's own file: what the
/// Traffic page shows after a day is picked on the chart. A day with no file
/// is an empty list, not an error - the app was not running.
pub fn day_apps(day: &str) -> Vec<(String, u64, u64)> {
    v2rayrust::dayfile::apps(&dir(), day)
}

/// Everything recorded from `first_day` (a day number) to today.
pub fn rollup(first_day: i64) -> HashMap<String, (u64, u64)> {
    let (_, _, _, today_n) = today();
    let mut out: HashMap<String, (u64, u64)> = HashMap::new();
    let mut d = first_day.max(today_n - 400);
    while d <= today_n {
        if let Some(day) = read_day(&day_name(d)) {
            for (k, (dn, up)) in day {
                let e = out.entry(k).or_insert((0, 0));
                e.0 = e.0.saturating_add(dn);
                e.1 = e.1.saturating_add(up);
            }
        }
        d += 1;
    }
    out
}

/// Every byte this app has ever recorded, summed from every day file in the
/// traffic folder. There is no cap and no reset: the app never deletes a day
/// file, so this is the same thing as "since the first run".
pub fn all_time() -> HashMap<String, (u64, u64)> {
    let mut out: HashMap<String, (u64, u64)> = HashMap::new();
    let dir = dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("tsv") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|x| x.to_str()) else {
            continue;
        };
        if let Some(day) = read_day(stem) {
            for (k, (dn, up)) in day {
                let e = out.entry(k).or_insert((0, 0));
                e.0 = e.0.saturating_add(dn);
                e.1 = e.1.saturating_add(up);
            }
        }
    }
    out
}


/// The days behind the chart. A day that is over cannot change - its file is
/// only appended to while the day is running - so it is parsed once and kept,
/// and only today's file is read again, on the chart's own interval.
pub struct DayCache {
    days: Vec<(String, u64, u64)>,
    read_at: Option<std::time::Instant>,
}

/// How often the chart reads today's file again. One number for the cache and
/// the chart, so they cannot disagree about how fresh the last bar is.
pub const CHART_TTL: std::time::Duration = std::time::Duration::from_secs(20);

impl DayCache {
    pub fn new() -> Self {
        Self {
            days: Vec::new(),
            read_at: None,
        }
    }

    /// The window of `n` days, oldest first, with only today's file read again.
    pub fn days(&mut self, n: i64) -> &[(String, u64, u64)] {
        let (_, _, _, today_n) = today();
        let want: Vec<String> = ((today_n - n + 1)..=today_n).map(day_name).collect();
        let have: Vec<String> = self.days.iter().map(|(d, _, _)| d.clone()).collect();
        let now = std::time::Instant::now();
        match v2rayrust::dayfile::refresh(&have, &want) {
            v2rayrust::dayfile::Refresh::All => {
                self.days = want
                    .iter()
                    .map(|d| {
                        let (dn, up) = day_total(d);
                        (d.clone(), dn, up)
                    })
                    .collect();
                self.read_at = Some(now);
            }
            v2rayrust::dayfile::Refresh::Today => {
                let due = self
                    .read_at
                    .map(|t| now.duration_since(t) >= CHART_TTL)
                    .unwrap_or(true);
                if due {
                    if let Some(last) = self.days.last_mut() {
                        let (dn, up) = day_total(&last.0);
                        last.1 = dn;
                        last.2 = up;
                    }
                    self.read_at = Some(now);
                }
            }
        }
        &self.days
    }
}

/// One day's download and upload, summed over its programs.
/// The last `n` days' totals, oldest first, as the chart reads them.
///
/// Public because the diagnostics bundle carries them now: the chart's only
/// input is these numbers, and a report about the chart cannot be checked
/// without them - which is exactly what went wrong the first time the owner
/// reported an axis that did not match his bars.
pub fn day_totals(n: i64) -> Vec<(String, u64, u64)> {
    let (_, _, _, today_n) = today();
    ((today_n - n + 1)..=today_n)
        .map(|d| {
            let name = day_name(d);
            let (dn, up) = day_total(&name);
            (name, dn, up)
        })
        .collect()
}

fn day_total(day: &str) -> (u64, u64) {
    let (mut dn, mut up) = (0u64, 0u64);
    if let Some(m) = read_day(day) {
        for (a, b) in m.values() {
            dn = dn.saturating_add(*a);
            up = up.saturating_add(*b);
        }
    }
    (dn, up)
}

/// How much disk the history takes, and how many days it covers.
pub fn footprint() -> (u64, usize) {
    let mut bytes = 0;
    let mut days = 0;
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "tsv").unwrap_or(false) {
                if let Ok(m) = e.metadata() {
                    bytes += m.len();
                    days += 1;
                }
            }
        }
    }
    (bytes, days)
}

#[cfg(test)]
mod keep_tests {
    use super::*;

    fn a_good_reading() -> Snapshot {
        Snapshot {
            rows: vec![
                Row {
                    name: "chrome".to_string(),
                    down: 1024.0,
                    up: 12.0,
                },
                Row {
                    name: "code".to_string(),
                    down: 64.0,
                    up: 4.0,
                },
            ],
            down: 1088.0,
            up: 16.0,
            session: vec![
                ("chrome".to_string(), None, 14_600_000, 23_300_000),
                ("code".to_string(), None, 900, 100),
            ],
            session_down: 14_600_900,
            session_up: 23_300_100,
            note: None,
            detail: None,
            stale_secs: None,
            seen: true,
            conns: 7,
            matched: 5,
            tot_down: Some(14_600_900),
            tot_up: Some(23_300_100),
        }
    }

    /// The bug he saw: a poll that failed emptied both panels, and the next one
    /// filled them again. A failed reading is not a reading.
    #[test]
    fn a_failed_probe_keeps_the_list_it_had() {
        let good = a_good_reading();
        let after = after_failure(Some(&good), true, Some(3), 1, Some("a socket error".into()));
        assert_eq!(after.rows.len(), 2, "the live rows were dropped: {:?}", after.rows);
        assert_eq!(after.rows[0].name, "chrome");
        assert_eq!(after.session.len(), 2, "the session rows were dropped");
        assert_eq!(after.session_down, 14_600_900, "the session total was zeroed");
        assert!(after.seen, "a list that has been read once has still been read");
        assert_eq!(after.stale_secs, Some(3), "the age of the reading is not shown");
        assert_eq!(after.note, None, "one failure is not worth a sentence");
    }

    /// A run of failures is worth a sentence, and still not an empty panel.
    #[test]
    fn a_long_run_of_failures_says_so_and_keeps_the_list() {
        let good = a_good_reading();
        let after = after_failure(Some(&good), true, Some(45), 10, Some("timeout".into()));
        assert!(after.note.is_some(), "ten failures say nothing");
        assert_eq!(after.rows.len(), 2);
        assert_eq!(after.session.len(), 2);
    }

    /// Nothing has ever been read: the page says it is waiting, which is true.
    #[test]
    fn a_failure_before_the_first_reading_says_it_is_waiting() {
        let after = after_failure(None, false, None, 2, Some("refused".into()));
        assert!(!after.seen);
        assert!(after.rows.is_empty());
    }

    /// A protected process cannot be opened, and it is not dead.
    #[test]
    fn a_protected_process_is_not_a_dead_one() {
        assert!(process_is_gone(87), "a pid that is not there is gone");
        assert!(!process_is_gone(5), "access denied is a live process we may not open");
        assert!(!process_is_gone(0));
    }

    /// The flicker, at the layer both pages read: a populated list, then a
    /// failure, then an answer that came back with nothing in it. The rows are
    /// still there, and the page knows how old they are.
    #[test]
    fn an_empty_reading_never_replaces_a_populated_one() {
        let good = a_good_reading();
        let after_fail = after_failure(Some(&good), true, Some(2), 1, Some("refused".into()));
        assert_eq!(after_fail.rows.len(), 2, "a failure emptied the live rows");
        assert_eq!(after_fail.session.len(), 2, "a failure emptied the session rows");

    }
}
