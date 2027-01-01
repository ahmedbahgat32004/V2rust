//! One DNS lookup through whatever the connection is actually using, so a
//! resolver that is well formed but dead shows up as a log line instead of as
//! "the internet is broken".

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Where a dial to the server leaves from, once the tunnel is up.
///
/// This is the app's own socket, not the core's - the app cannot see inside the
/// core's dialer - but the same routing table decides both. If the local address
/// this connect gets is the tunnel's own address, then the server's address is
/// being taken into the tunnel, and the core's dial is going the same way. That
/// is the difference between "the network does not answer" and "we sent it into
/// our own tunnel", which the absence of a log line cannot settle.
///
/// With the kill switch armed the app's own socket is not the core's and the
/// filters will drop it, so the line says that instead of pretending to know.
pub fn dial_source(addr: &str, port: u16, cap: std::time::Duration, switch_armed: bool) -> String {
    use std::net::ToSocketAddrs;
    let target = match (addr, port).to_socket_addrs() {
        Ok(mut it) => match it.find(|a| a.is_ipv4()).or_else(|| it.next()) {
            Some(a) => a,
            None => return format!("the app could not look up {addr} to test where a dial to it leaves from."),
        },
        Err(e) => return format!("the app could not look up {addr} to test where a dial to it leaves from: {e}"),
    };
    if switch_armed {
        return format!(
            "where a dial to {target} leaves from is not measurable here: the kill switch is armed and \
             the filters permit the core's process, not this one, so the app's own test socket would be \
             dropped by design."
        );
    }
    let t0 = std::time::Instant::now();
    match TcpStream::connect_timeout(&target, cap) {
        Ok(sock) => {
            let local = sock
                .local_addr()
                .map(|l| l.ip().to_string())
                .unwrap_or_else(|_| "?".to_string());
            let ms = t0.elapsed().as_millis();
            let tun = crate::vpn::TUN_ADDRESS.split('/').next().unwrap_or("");
            let where_ = if local == tun {
                "the tunnel's own address, so the server is being taken into the tunnel"
            } else {
                "the machine's own address, so the dial leaves the tunnel alone"
            };
            format!("a dial to {target} from this app left from {local} in {ms} ms: {where_}.")
        }
        Err(e) => format!(
            "a dial to {target} from this app did not connect within {} ms: {e}. \
             The core's dial takes the same route, so this is what it meets.",
            cap.as_millis()
        ),
    }
}

/// The last few dial-source samples.
///
/// The single probe at connect said the route was right at one moment. A dial
/// that fails twenty seconds later needs the moment it failed, so the probe
/// runs on a cadence while the tunnel is up and every answer is kept here for
/// the diagnostics.
pub const SAMPLE_KEEP: usize = 24;

static SAMPLES: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

pub fn note_sample(line: &str) {
    if let Ok(mut q) = SAMPLES.lock() {
        q.push_back(line.to_string());
        while q.len() > SAMPLE_KEEP {
            q.pop_front();
        }
    }
}

pub fn samples() -> Vec<String> {
    SAMPLES
        .lock()
        .map(|q| q.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn reset_samples() {
    if let Ok(mut q) = SAMPLES.lock() {
        q.clear();
    }
}

pub const PROBE_HOST: &str = "example.com";

/// VPN mode: the tunnel hijacks DNS, so the system resolver is the tunnel.
pub fn via_system(host: &str) -> Result<u32, String> {
    let t0 = Instant::now();
    let addrs: Vec<_> = (host, 443)
        .to_socket_addrs()
        .map_err(|e| format!("{e}"))?
        .collect();
    if addrs.is_empty() {
        return Err("no address came back".into());
    }
    Ok(t0.elapsed().as_millis() as u32)
}

/// Proxy mode: ask the core to resolve the name by opening a SOCKS5 connection
/// to it by hostname. That forces the core's own resolver, which is the one the
/// DNS setting changes; the system resolver would prove nothing here.
pub fn via_socks(socks_port: u16, host: &str) -> Result<u32, String> {
    let t0 = Instant::now();
    let addr = format!("127.0.0.1:{socks_port}");
    let sa = addr
        .to_socket_addrs()
        .map_err(|e| format!("{e}"))?
        .next()
        .ok_or("no local proxy port")?;
    let mut s = TcpStream::connect_timeout(&sa, Duration::from_secs(4))
        .map_err(|e| format!("local proxy port: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(6))).ok();
    s.set_write_timeout(Some(Duration::from_secs(4))).ok();

    s.write_all(&[5, 1, 0]).map_err(|e| e.to_string())?;
    let mut hello = [0u8; 2];
    s.read_exact(&mut hello).map_err(|e| e.to_string())?;
    if hello[0] != 5 || hello[1] != 0 {
        return Err("the local proxy refused a plain handshake".into());
    }
    let mut req = vec![5u8, 1, 0, 3, host.len() as u8];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&443u16.to_be_bytes());
    s.write_all(&req).map_err(|e| e.to_string())?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).map_err(|e| e.to_string())?;
    if head[1] != 0 {
        return Err(format!("the proxy could not reach {host} (code {})", head[1]));
    }
    Ok(t0.elapsed().as_millis() as u32)
}


#[cfg(test)]
mod verdict_tests {
    use super::*;

    fn server(network: &str) -> crate::link::Server {
        let mut s = crate::link::Server {
            protocol: "trojan".into(),
            address: "127.0.0.1".into(),
            port: 9,
            password: "x".into(),
            security: "tls".into(),
            network: network.into(),
            ..Default::default()
        };
        s.normalize();
        s
    }

    /// The false alarm his bundle caught: after a wake, a tcp server was told
    /// "the tunnel is up but the server did not answer the upgrade, so nothing
    /// may be getting through it" - about a check that does not apply to it,
    /// while the public address check a second later went through the tunnel.
    ///
    /// There is no upgrade to ask for on a tcp server, so the honest verdict is
    /// that nothing was verified, never that the tunnel is suspect.
    #[test]
    fn a_tcp_server_is_not_suspect_because_a_check_does_not_apply() {
        for network in ["tcp", "grpc", "h2"] {
            let v = ws_probe_outcome(&server(network), false).verdict();
            assert_eq!(
                v,
                Verdict::Unknown,
                "a {network} server was called {:?} by a check that does not apply to it",
                v
            );
        }
    }

    /// And the mark itself: proof clears it, a failure sets it, and "nothing to
    /// ask" leaves it exactly as it was - neither setting an amber nor clearing
    /// one an earlier failure set.
    #[test]
    fn nothing_to_check_leaves_the_tunnel_mark_alone() {
        let amber = Some("the earlier failure".to_string());
        assert_eq!(
            mark_after(Verdict::Unknown, amber.clone(), String::new()),
            amber,
            "a check that does not apply cleared an amber that an earlier failure set"
        );
        assert_eq!(
            mark_after(Verdict::Unknown, None, String::new()),
            None,
            "a check that does not apply set an amber"
        );
        assert_eq!(mark_after(Verdict::Carrying, amber.clone(), String::new()), None);
        assert_eq!(
            mark_after(Verdict::Suspect, None, "boom".to_string()),
            Some("boom".to_string())
        );
    }

    /// A check that runs and fails is still a suspicion: the amber state has to
    /// keep working, or this fix would have removed the warning entirely.
    #[test]
    fn a_websocket_probe_that_fails_is_still_suspect() {
        // nothing listens on port 9 of the loopback, so the probe runs and fails
        let v = ws_probe_outcome(&server("ws"), false).verdict();
        assert_eq!(v, Verdict::Suspect, "a failed probe no longer marks the tunnel");
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_line_is_an_answer_and_stray_bytes_are_not() {
        assert!(http_answer(b"HTTP/1.1 204 No Content\r\n"));
        assert!(!http_answer(b"\x16\x03\x01\x00\x05"));
        assert!(!http_answer(b"SSH-2.0-OpenSSH"));
    }

    #[test]
    fn a_millisecond_answer_is_refused_instead_of_shown() {
        assert_eq!(plausible(1), Err(RttErr::TooFast(1)));
        assert_eq!(plausible(4), Err(RttErr::TooFast(4)));
        assert_eq!(plausible(5), Ok(5));
        assert_eq!(plausible(48), Ok(48));
    }

    #[test]
    fn the_request_asks_for_the_endpoint_by_name() {
        assert_eq!(RTT_HOST, "www.google.com");
        assert_eq!(RTT_PORT, 443);
        assert_eq!(RTT_PATH, "/generate_204");
    }

    /// Not part of the normal run: it needs a live path to the site.
    #[test]
    #[ignore]
    fn a_real_request_gets_a_real_answer() {
        let ms = https_rtt(None).expect("a direct round trip");
        println!("direct round trip to {RTT_HOST}{RTT_PATH}: {ms} ms");
        assert!(ms >= MIN_PLAUSIBLE_MS);
    }

    #[test]
    fn system_lookup_works_for_a_real_name() {
        assert!(via_system(PROBE_HOST).is_ok());
    }
}

/// What the ping button measures: a real HTTPS request to a real site, timed
/// from the moment it is issued until that site's answer starts coming back.
///
/// HTTPS and not plain HTTP, because the answer has to prove more than "some
/// bytes came back". A plain request can be answered by anything sitting on the
/// path, including a machine-in-the-middle, and a ping that says "healthy" for
/// an intercepted tunnel is worse than no ping. This is TLS to Google with the
/// certificate chain and the host name checked, so only Google can produce the
/// answer.
///
/// The server's own transport does not matter here: a plain ws server on port
/// 80 is only the carriage. The request inside it is still TLS from this
/// machine to Google, end to end.
pub const RTT_HOST: &str = "www.google.com";
pub const RTT_PORT: u16 = 443;
pub const RTT_PATH: &str = "/generate_204";

/// Below this, an answer cannot have come from the far side of a tunnel. It is
/// a measurement bug, and it is reported as one instead of as a number: a
/// local socket accepting a connection takes about a millisecond, and that is
/// exactly the number this must never show.
pub const MIN_PLAUSIBLE_MS: u32 = 5;

/// Why a tunnel round trip came back with no time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RttErr {
    /// the far end never answered inside the timeout
    Timeout,
    /// an answer arrived too fast to have crossed the tunnel: a bug, not a time
    TooFast(u32),
    /// something answered, and it was not the site
    Other(String),
}

/// One real HTTPS request through the tunnel, timed until the response arrives.
///
/// The timer starts before the socket exists and stops when the first bytes of
/// the response come back, so a socket that a local stack accepts in a
/// millisecond cannot produce a number: only the site answering can. The TLS
/// handshake is inside the measured time, because it is part of what the tunnel
/// has to carry.
pub fn https_rtt(socks: Option<u16>) -> Result<u32, RttErr> {
    let t0 = Instant::now();
    let tcp = dial(socks, RTT_PORT)?;
    let req = format!(
        "GET {RTT_PATH} HTTP/1.1\r\nHost: {RTT_HOST}\r\nConnection: close\r\nUser-Agent: V2RayRust\r\n\r\n"
    );
    let mut got = 0usize;
    let mut buf = [0u8; 64];
    {
        // certificate chain and host name are checked against the system trust
        // store; there is no setting here that turns that off
        let mut tls = tls_connect(tcp)?;
        tls.write_all(req.as_bytes())
            .map_err(|e| classify(&e.to_string(), &e))?;
        // read until there is enough to recognise a response, or the deadline
        while got < 5 {
            match tls.read(&mut buf[got..]) {
                Ok(0) => {
                    return Err(RttErr::Other("the far end closed without answering".into()))
                }
                Ok(n) => got += n,
                Err(e) => return Err(classify(&e.to_string(), &e)),
            }
        }
    }
    let ms = t0.elapsed().as_millis() as u32;
    if !http_answer(&buf[..got]) {
        return Err(RttErr::Other(
            "the answer was not an HTTP response, so the path is not carrying the request".into(),
        ));
    }
    plausible(ms)
}

/// Wrap the socket in TLS. On Windows this is the system's own SChannel: it
/// validates the chain and the host name against the Windows trust store, and a
/// failure is reported as the reason rather than as a number.
#[cfg(windows)]
fn tls_connect(
    tcp: TcpStream,
) -> Result<native_tls::TlsStream<TcpStream>, RttErr> {
    let connector = native_tls::TlsConnector::builder()
        .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
        .build()
        .map_err(|e| RttErr::Other(format!("TLS could not be set up: {e}")))?;
    connector.connect(RTT_HOST, tcp).map_err(|e| {
        let why = e.to_string();
        if why.to_ascii_lowercase().contains("certificate") {
            RttErr::Other(format!(
                "the certificate was not accepted, so this is not {RTT_HOST}: {why}"
            ))
        } else {
            RttErr::Other(format!("the TLS handshake failed: {why}"))
        }
    })
}

/// Not Windows: the app ships for Windows only, and the tests on this platform
/// do not reach the network.
#[cfg(not(windows))]
fn tls_connect(_tcp: TcpStream) -> Result<TlsStream, RttErr> {
    Err(RttErr::Other(
        "TLS is only wired up in the Windows build".into(),
    ))
}

/// The stand-in type the non-Windows build names, so the same code compiles
/// everywhere the tests run.
#[cfg(not(windows))]
pub struct TlsStream(
    #[cfg_attr(not(windows), allow(dead_code))] std::net::TcpStream,
);
#[cfg(not(windows))]
impl Read for TlsStream {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}
#[cfg(not(windows))]
impl Write for TlsStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A response line, not stray bytes: the site has to have spoken HTTP.
fn http_answer(b: &[u8]) -> bool {
    b.starts_with(b"HTTP/")
}

/// A number this low did not come across a tunnel. Refuse it.
fn plausible(ms: u32) -> Result<u32, RttErr> {
    if ms < MIN_PLAUSIBLE_MS {
        Err(RttErr::TooFast(ms))
    } else {
        Ok(ms)
    }
}

/// Open the socket the request will go out on. In proxy mode the core resolves
/// the name and dials it, so nothing here touches the local resolver; in VPN
/// mode the system resolver is already the tunnel.
fn dial(socks: Option<u16>, port: u16) -> Result<TcpStream, RttErr> {
    match socks {
        Some(port) => {
            let sa = format!("127.0.0.1:{port}");
            let local = sa
                .to_socket_addrs()
                .map_err(|e| RttErr::Other(format!("{e}")))?
                .next()
                .ok_or_else(|| RttErr::Other("no local proxy port".into()))?;
            let mut s = TcpStream::connect_timeout(&local, Duration::from_secs(4))
                .map_err(|e| classify(&format!("local proxy port: {e}"), &e))?;
            s.set_read_timeout(Some(Duration::from_secs(8))).ok();
            s.set_write_timeout(Some(Duration::from_secs(4))).ok();
            s.write_all(&[5, 1, 0])
                .map_err(|e| classify(&e.to_string(), &e))?;
            let mut hello = [0u8; 2];
            s.read_exact(&mut hello)
                .map_err(|e| classify(&e.to_string(), &e))?;
            if hello[0] != 5 || hello[1] != 0 {
                return Err(RttErr::Other(
                    "the local proxy refused a plain handshake".into(),
                ));
            }
            // ATYP 3: the name goes to the core, which resolves it out there
            let name = RTT_HOST.as_bytes();
            let mut req = vec![5u8, 1, 0, 3, name.len() as u8];
            req.extend_from_slice(name);
            req.extend_from_slice(&port.to_be_bytes());
            s.write_all(&req).map_err(|e| classify(&e.to_string(), &e))?;
            let mut head = [0u8; 4];
            s.read_exact(&mut head)
                .map_err(|e| classify(&e.to_string(), &e))?;
            if head[1] != 0 {
                return Err(RttErr::Other(format!(
                    "the tunnel could not reach {RTT_HOST} (code {})",
                    head[1]
                )));
            }
            Ok(s)
        }
        None => {
            let addrs = (RTT_HOST, port)
                .to_socket_addrs()
                .map_err(|e| RttErr::Other(format!("could not resolve {RTT_HOST}: {e}")))?;
            let mut last: Option<std::io::Error> = None;
            for a in addrs {
                match TcpStream::connect_timeout(&a, Duration::from_secs(6)) {
                    Ok(s) => return Ok(s),
                    Err(e) => last = Some(e),
                }
            }
            Err(match last {
                Some(e) => classify(&format!("could not reach {RTT_HOST}: {e}"), &e),
                None => RttErr::Other(format!("{RTT_HOST} has no address")),
            })
        }
    }
}

fn classify(msg: &str, e: &std::io::Error) -> RttErr {
    match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => RttErr::Timeout,
        _ => RttErr::Other(msg.to_string()),
    }
}

// ---------------------------------------------------------------------------
// The handshake check.
//
// The core says only "unexpected HTTP response status: 308". That code on its
// own says nothing about where the request was sent or who answered it, and
// those two facts are the whole diagnosis. So the app sends one upgrade of its
// own, the same request the core sends, and reads the answer: the status line,
// where it points, and the server that answered.
// ---------------------------------------------------------------------------

/// What one upgrade came back with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WsAnswer {
    pub status: String,
    pub location: String,
    pub server: String,
    pub ms: u32,
}

impl WsAnswer {
    /// One line for the log: the code, where it was sent, who answered.
    pub fn summary(&self) -> String {
        let mut parts = vec![if self.status.is_empty() {
            "no status line".to_string()
        } else {
            self.status.clone()
        }];
        if !self.location.is_empty() {
            parts.push(format!("Location: {}", self.location));
        }
        if !self.server.is_empty() {
            parts.push(format!("Server: {}", self.server));
        }
        format!("{} (in {} ms)", parts.join(" | "), self.ms)
    }

    /// The answer a working tunnel gets.
    pub fn is_switching(&self) -> bool {
        self.status.contains(" 101 ")
    }
}

/// A run of refusals, and how it is judged.
///
/// A front that answers 520 or 404 instead of 101 refuses every connection it
/// is asked for, and a browser opens many at once. The client cannot fix the
/// server, but it can stop adding to the pile and say one sentence about what
/// it is seeing instead of leaving a wall of identical errors.
pub const BURST_COUNT: usize = 3;
pub const BURST_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
/// How long the handshake check keeps quiet while a burst is going on: it is a
/// real handshake to the same server, and during a refusal it only adds to it.
pub const BURST_PROBE_HOLD: std::time::Duration = std::time::Duration::from_secs(60);

/// True when `times` holds `count` refusals inside the `window` before `now`.
pub fn is_burst(
    times: &[std::time::Instant],
    now: std::time::Instant,
    count: usize,
    window: std::time::Duration,
) -> bool {
    times
        .iter()
        .filter(|t| now.duration_since(**t) <= window)
        .count()
        >= count
}

/// The status code a refusal line carries, for the one line the log gets.
/// `connection: open connection to ...: unexpected HTTP response status: 520`
/// gives `520`.
pub fn refusal_code(line: &str) -> Option<&str> {
    let rest = line.split("unexpected HTTP response status:").nth(1)?;
    let code = rest.split_whitespace().next()?;
    if (code.len() == 3 || code.len() == 2) && code.chars().all(|c| c.is_ascii_digit()) {
        Some(code)
    } else {
        None
    }
}

/// The running count of refused upgrades, and the one report per run.
///
/// It lives here rather than in the window so the counting can be tested: the
/// window only asks "anything new to say" and "is a run still going".
#[derive(Debug, Default)]
pub struct Refusals {
    times: Vec<std::time::Instant>,
    reported: bool,
    scanned: usize,
}

impl Refusals {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fold the log lines this tick has not seen yet into the count, and say
    /// whether this tick completes a run that has not been reported.
    pub fn scan(
        &mut self,
        lines: &std::collections::VecDeque<String>,
        now: std::time::Instant,
    ) -> Option<(usize, Option<String>)> {
        for line in lines.iter().skip(self.scanned.min(lines.len())) {
            if refusal_code(line).is_some() {
                self.times.push(now);
            }
        }
        self.scanned = lines.len();
        self.times
            .retain(|t| now.duration_since(*t) <= BURST_WINDOW);
        if self.times.is_empty() {
            self.reported = false;
            return None;
        }
        if self.reported || !is_burst(&self.times, now, BURST_COUNT, BURST_WINDOW) {
            return None;
        }
        self.reported = true;
        let code = lines
            .iter()
            .rev()
            .find_map(|l| refusal_code(l))
            .map(|c| c.to_string());
        Some((self.times.len(), code))
    }

    /// A run is still going: the handshake check stays quiet.
    pub fn active(&self, now: std::time::Instant) -> bool {
        !self.times.is_empty() && is_burst(&self.times, now, BURST_COUNT, BURST_WINDOW)
    }
}

/// The one line a refusal run gets, so the window does not have to build it.
pub fn burst_line(count: usize, code: &str) -> String {
    format!(
        "warning: {count} connections were refused by the server's front in the last {} s, the last one with HTTP {code}. The front answered instead of switching protocols, so nothing was tunnelled: this is the server, not this app. The handshake check now waits {} s before trying again so it does not add to it.",
        BURST_WINDOW.as_secs(),
        BURST_PROBE_HOLD.as_secs()
    )
}

/// Read a response head into the three facts worth keeping. Separate from the
/// socket so it can be tested against real answers.
pub fn parse_ws_answer(head: &str, ms: u32) -> WsAnswer {
    let mut a = WsAnswer { ms, ..Default::default() };
    for (i, line) in head.split("\r\n").enumerate() {
        if i == 0 {
            a.status = line.trim().to_string();
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_string();
            match k.as_str() {
                "location" if a.location.is_empty() => a.location = v,
                "server" if a.server.is_empty() => a.server = v,
                _ => {}
            }
        }
    }
    a
}

/// A socket the probe can talk over, plain or wrapped in TLS.
trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

/// Every address a name answered with, duplicates dropped, IPv4 before IPv6,
/// and the resolver's own order kept inside each family.
///
/// The Resolver tab shows all of them, so the list has to be complete and the
/// two families must not interleave: a reader comparing an answer with what the
/// tunnel dialled needs to see the IPv4 group as one group.
pub fn order_answers(addrs: Vec<std::net::IpAddr>) -> Vec<std::net::IpAddr> {
    let mut seen: Vec<std::net::IpAddr> = Vec::new();
    for a in addrs {
        if !seen.contains(&a) {
            seen.push(a);
        }
    }
    let mut out: Vec<std::net::IpAddr> = seen.iter().copied().filter(|a| a.is_ipv4()).collect();
    out.extend(seen.iter().copied().filter(|a| a.is_ipv6()));
    out
}

/// Send one real WebSocket upgrade to this server and report the answer.
///
/// It dials the same address the tunnel dials, sends the same path and the same
/// headers the core sends, and reads only the response head. It is a read: it
/// opens one connection, asks, and closes.
pub fn ws_probe(srv: &crate::link::Server, insecure_allowed: bool) -> Result<WsAnswer, String> {
    match ws_probe_outcome(srv, insecure_allowed) {
        WsOutcome::Answered(a) => Ok(a),
        WsOutcome::NotApplicable(why) | WsOutcome::Failed(why) => Err(why),
    }
}

/// What a WebSocket probe can answer: an upgrade to read, no upgrade to ask for,
/// or a failure.
///
/// The distinction is the whole point. A server on the tcp transport has no
/// upgrade to check, and a caller that treats "nothing to check" as "the check
/// failed" tells the user his tunnel may be carrying nothing when the truth is
/// that nothing was verified - which is what happened on the wake path, in a
/// sentence that contradicted itself.
/// What a probe's outcome says about the tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The server answered the upgrade: the tunnel is carrying.
    Carrying,
    /// The check ran and failed: the tunnel may be up with nothing passing.
    Suspect,
    /// There was nothing to ask, so nothing was proved either way. This is not
    /// a suspicion and must never be shown as one.
    Unknown,
}

pub enum WsOutcome {
    Answered(WsAnswer),
    /// This server has no WebSocket upgrade: there is nothing to verify here.
    NotApplicable(String),
    /// The probe ran and did not get what it needed.
    Failed(String),
}

impl WsOutcome {
    /// The tunnel state this outcome supports, and nothing more.
    pub fn verdict(&self) -> Verdict {
        match self {
            WsOutcome::Answered(_) => Verdict::Carrying,
            WsOutcome::Failed(_) => Verdict::Suspect,
            WsOutcome::NotApplicable(_) => Verdict::Unknown,
        }
    }
}

/// The tunnel mark after a probe's verdict: cleared by proof, set by a failure,
/// and untouched when there was nothing to ask.
///
/// This is the rule the false alarm broke. "Nothing to check" is not evidence
/// in either direction: it must not set the amber, and it must not clear an
/// amber an earlier failure set.
pub fn mark_after(verdict: Verdict, current: Option<String>, why: String) -> Option<String> {
    match verdict {
        Verdict::Carrying => None,
        Verdict::Suspect => Some(why),
        Verdict::Unknown => current,
    }
}

pub fn ws_probe_outcome(srv: &crate::link::Server, insecure_allowed: bool) -> WsOutcome {
    if !matches!(srv.network.as_str(), "ws" | "") {
        return WsOutcome::NotApplicable(format!(
            "this server uses the {} transport, so there is no WebSocket upgrade to check",
            srv.network
        ));
    }
    match ws_probe_answer(srv, insecure_allowed) {
        Ok(a) => WsOutcome::Answered(a),
        Err(e) => WsOutcome::Failed(e),
    }
}

/// The probe itself, with the transport already known to be one it can ask.
fn ws_probe_answer(srv: &crate::link::Server, insecure_allowed: bool) -> Result<WsAnswer, String> {
    let (pinned, _how) = crate::vpn::pin_dial(srv)?;
    // the probe sends the server's own path, which is part of its credential, so
    // it only goes over a connection the user has agreed to trust
    let sa = format!("{}:{}", pinned.address, pinned.port);
    let target = sa
        .to_socket_addrs()
        .map_err(|e| format!("{sa}: {e}"))?
        .next()
        .ok_or_else(|| crate::lang::trf_plain("{} has no address", &[&sa]))?;
    let t0 = Instant::now();
    let tcp = TcpStream::connect_timeout(&target, Duration::from_secs(5))
        .map_err(|e| crate::lang::trf_plain("could not connect to {}: {}", &[&sa, &e]))?;
    tcp.set_read_timeout(Some(Duration::from_secs(8))).ok();
    tcp.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let mut io: Box<dyn ReadWrite> = match pinned.security.as_str() {
        "tls" | "reality" => {
            let name = if pinned.sni.trim().is_empty() {
                pinned.address.clone()
            } else {
                pinned.sni.clone()
            };
            Box::new(tls_probe(tcp, &name, insecure_allowed)?)
        }
        _ => Box::new(tcp),
    };
    let mut req = format!("GET {} HTTP/1.1\r\n", crate::vpn::upgrade_path(&pinned));
    for (k, v) in crate::vpn::upgrade_headers(&pinned) {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    // the key is the one from the protocol's own example: a server checks that
    // it is a valid key, not that it is fresh
    req.push_str(
        "Connection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
    );
    io.write_all(req.as_bytes())
        .map_err(|e| crate::lang::trf_plain("could not send the upgrade: {}", &[&e]))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        match io.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 8192 {
                    break;
                }
            }
            Err(e) => {
                if buf.is_empty() {
                    return Err(crate::lang::trf_plain("no answer came back: {}", &[&e]));
                }
                break;
            }
        }
    }
    let ms = t0.elapsed().as_millis() as u32;
    if buf.is_empty() {
        return Err(crate::lang::tr_plain("the server closed the connection without answering").to_string());
    }
    Ok(parse_ws_answer(&String::from_utf8_lossy(&buf), ms))
}


/// The TLS handshake on its own, for the pre-flight: one connection, one
/// handshake, closed. The certificate is not enforced here - the tunnel's own
/// connection still validates what it always validated - so this layer answers
/// "does the server complete a handshake at this address", which is the question
/// a failure has to be sorted into.
/// One verifying handshake, for the certificate state: the chain and the name
/// are checked the way the tunnel's own connection checks them, and the answer is
/// the state rather than a sentence.
///
/// This is the check that can see an expired certificate even when the app is
/// running insecure: with the check off, the core never reports one, so the only
/// honest way to know is to ask once, verifying, and record what came back.
#[cfg(windows)]
pub fn cert_check(srv: &crate::link::Server) -> Result<crate::cert::CertState, String> {
    let (pinned, _) = crate::vpn::pin_dial(srv)?;
    let sa = format!("{}:{}", pinned.address, pinned.port);
    let target = sa
        .to_socket_addrs()
        .map_err(|e| format!("{sa}: {e}"))?
        .next()
        .ok_or_else(|| crate::lang::trf_plain("{} has no address", &[&sa]))?;
    let tcp = TcpStream::connect_timeout(&target, Duration::from_secs(5))
        .map_err(|e| crate::lang::trf_plain("could not connect to {}: {}", &[&sa, &e]))?;
    tcp.set_read_timeout(Some(Duration::from_secs(8))).ok();
    let name = if pinned.sni.trim().is_empty() { pinned.address.clone() } else { pinned.sni.clone() };
    let connector = match native_tls::TlsConnector::new() {
        Ok(c) => c,
        Err(e) => return Err(crate::lang::trf_plain("TLS could not be set up: {}", &[&e])),
    };
    match connector.connect(&name, tcp) {
        Ok(_) => Ok(crate::cert::CertState::Ok),
        // the error text is the platform's, and `from_core_line` reads the same
        // three shapes from it: expired, wrong name, no trusted authority
        Err(e) => match crate::cert::CertState::from_core_line(&e.to_string()) {
            Some(state) => Ok(state),
            None => Err(crate::lang::trf_plain("the handshake failed: {}", &[&e])),
        },
    }
}

#[cfg(not(windows))]
pub fn cert_check(_srv: &crate::link::Server) -> Result<crate::cert::CertState, String> {
    Err(crate::lang::tr_plain("the certificate can only be checked in the Windows build.").to_string())
}

#[cfg(windows)]
pub fn tls_only(srv: &crate::link::Server) -> Result<String, String> {
    let (pinned, _) = crate::vpn::pin_dial(srv)?;
    let sa = format!("{}:{}", pinned.address, pinned.port);
    let target = sa
        .to_socket_addrs()
        .map_err(|e| format!("{sa}: {e}"))?
        .next()
        .ok_or_else(|| crate::lang::trf_plain("{} has no address", &[&sa]))?;
    let t0 = Instant::now();
    let tcp = TcpStream::connect_timeout(&target, Duration::from_secs(5))
        .map_err(|e| crate::lang::trf_plain("could not connect to {}: {}", &[&sa, &e]))?;
    tcp.set_read_timeout(Some(Duration::from_secs(8))).ok();
    let name = if pinned.sni.trim().is_empty() { pinned.address.clone() } else { pinned.sni.clone() };
    // no path goes over this one - it asks for a handshake and hangs up - so an
    // unverified certificate costs nothing here, and the line it prints says the
    // certificate is not what this check is about
    tls_probe(tcp, &name, true)?;
    Ok(crate::lang::trf_plain(
        "the handshake with {} completed in {} ms (the certificate is checked by the tunnel itself, not by this check).",
        &[&name, &t0.elapsed().as_millis()],
    ))
}

#[cfg(not(windows))]
pub fn tls_only(_srv: &crate::link::Server) -> Result<String, String> {
    Err(crate::lang::tr_plain("the TLS handshake can only be checked in the Windows build.").to_string())
}

/// TLS for the probe only. A certificate the probe does not like is something
/// to see and report, not a reason to show nothing, so the chain and the name
/// are not enforced here. This probe decides nothing about trust: the tunnel's
/// own connection still validates what it always validated.
#[cfg(windows)]
/// A TLS connection for the probe, verified unless this server is allowed to be
/// insecure.
///
/// The probe asks the real server the real WebSocket question, which means the
/// real path goes over this connection - and the path is part of the credential.
/// Accepting any certificate would hand that path to anyone who can answer on the
/// server's address. So the probe verifies like the tunnel does, and only relaxes
/// where the user has already said this server is insecure: then it is their
/// decision being carried out, not ours being skipped.
fn tls_probe(
    tcp: TcpStream,
    name: &str,
    insecure_allowed: bool,
) -> Result<native_tls::TlsStream<TcpStream>, String> {
    let mut b = native_tls::TlsConnector::builder();
    if insecure_allowed {
        b.danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true);
    }
    let c = b.build().map_err(|e| crate::lang::trf_plain("TLS could not be set up: {}", &[&e]))?;
    c.connect(name, tcp).map_err(|e| {
        if insecure_allowed {
            crate::lang::trf_plain("the TLS handshake failed: {}", &[&e])
        } else {
            crate::lang::trf_plain(
                "the certificate did not verify, so the probe stopped before sending the \
                 server's path over it: {}. Allow insecure for this server if you want the \
                 probe to go ahead anyway",
                &[&e],
            )
        }
    })
}

#[cfg(not(windows))]
pub struct NoTls;
#[cfg(not(windows))]
impl Read for NoTls {
    fn read(&mut self, _b: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}
#[cfg(not(windows))]
impl Write for NoTls {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[cfg(not(windows))]
fn tls_probe(_tcp: TcpStream, _name: &str, _insecure_allowed: bool) -> Result<NoTls, String> {
    Err("TLS is only wired up in the Windows build".into())
}

#[cfg(test)]
mod handshake_tests {
    use super::*;

    #[test]
    fn a_redirect_says_where_it_points_and_who_answered() {
        let head = "HTTP/1.1 308 Permanent Redirect\r\nContent-Length: 0\r\n\
                    Location: https://www.example.com/ws\r\n\
                    Server: cloudflare\r\nUpgrade: websocket\r\n\r\n";
        let a = parse_ws_answer(head, 268);
        assert_eq!(a.status, "HTTP/1.1 308 Permanent Redirect");
        assert_eq!(a.location, "https://www.example.com/ws");
        assert_eq!(a.server, "cloudflare");
        assert!(!a.is_switching());
        assert_eq!(
            a.summary(),
            "HTTP/1.1 308 Permanent Redirect | Location: https://www.example.com/ws | Server: cloudflare (in 268 ms)"
        );
    }

    #[test]
    fn a_working_upgrade_is_recognised_and_says_nothing_it_does_not_know() {
        let head = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                    Connection: upgrade\r\nSec-Websocket-Accept: abc=\r\n\r\n";
        let a = parse_ws_answer(head, 301);
        assert!(a.is_switching());
        assert!(a.location.is_empty() && a.server.is_empty());
        assert_eq!(a.summary(), "HTTP/1.1 101 Switching Protocols (in 301 ms)");
    }

    #[test]
    fn every_answer_is_kept_and_the_families_stay_apart() {
        use std::net::IpAddr;
        let a: IpAddr = "104.26.15.217".parse().unwrap();
        let b: IpAddr = "172.67.69.52".parse().unwrap();
        let c: IpAddr = "2606:4700:20::681a:ed9".parse().unwrap();
        let out = order_answers(vec![c, a, c, b]);
        assert_eq!(out, vec![a, b, c]);
        assert!(order_answers(vec![]).is_empty());
        // one address is still one address, and the order is the resolver's
        assert_eq!(order_answers(vec![b, a]), vec![b, a]);
    }

    #[test]
    fn header_case_does_not_matter() {
        let head = "HTTP/1.1 308 Permanent Redirect\r\nLOCATION: https://x/y\r\nserver: nginx\r\n\r\n";
        let a = parse_ws_answer(head, 5);
        assert_eq!(a.location, "https://x/y");
        assert_eq!(a.server, "nginx");
    }

    #[test]
    fn a_burst_is_three_refusals_inside_the_window() {
        let now = std::time::Instant::now();
        let at = |s: u64| now.checked_sub(std::time::Duration::from_secs(s)).unwrap();
        let w = std::time::Duration::from_secs(10);
        assert!(is_burst(&[at(0), at(2), at(9)], now, 3, w), "three inside");
        assert!(!is_burst(&[at(0), at(11), at(22)], now, 3, w), "spread out");
        assert!(!is_burst(&[at(1), at(2)], now, 3, w), "two is not a burst");
        assert!(!is_burst(&[], now, 3, w), "nothing is not a burst");
    }

    #[test]
    fn the_refusal_code_is_read_out_of_the_cores_line() {
        let line = "+0200 2026-12-11 20:13:42 ERROR [4192315804 12.83s] connection: open connection to 149.154.175.60:80 using outbound/vless[proxy]: unexpected HTTP response status: 520";
        assert_eq!(refusal_code(line), Some("520"));
        let line = "connection: listen packet connection using outbound/vless[proxy]: unexpected HTTP response status: 404";
        assert_eq!(refusal_code(line), Some("404"));
        assert_eq!(refusal_code("connection: something else entirely"), None);
        assert_eq!(refusal_code("unexpected HTTP response status: nope"), None);
    }

    #[test]
    fn a_refusal_run_is_reported_once_and_goes_quiet_when_it_ends() {
        let mut r = Refusals::new();
        let now = std::time::Instant::now();
        let line = "connection: open connection to 1.2.3.4:80 using outbound/vless[proxy]: unexpected HTTP response status: 520";
        let mut log: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        log.push_back(line.to_string());
        // one refusal: nothing to say yet
        assert_eq!(r.scan(&log, now), None);
        // two: still nothing
        log.push_back(line.to_string());
        assert_eq!(r.scan(&log, now), None);
        // the third completes the run, and it is said once
        log.push_back(line.to_string());
        let said = r.scan(&log, now).expect("a run is reported");
        assert_eq!(said.0, 3);
        assert_eq!(said.1.as_deref(), Some("520"));
        assert!(r.active(now));
        // the same lines are never counted or reported twice
        assert_eq!(r.scan(&log, now), None);
        // once the window has passed the run is over
        let later = now + BURST_WINDOW + std::time::Duration::from_secs(1);
        assert!(!r.active(later));
        assert_eq!(r.scan(&log, later), None);
        // and the next run is reported again
        for _ in 0..3 {
            log.push_back(line.to_string());
        }
        let again = r.scan(&log, later).expect("the next run is reported");
        assert_eq!(again.0, 3);
    }
}

#[cfg(test)]
mod dial_source_tests {
    use super::dial_source;
    use std::time::Duration;

    /// With the switch armed the line says it cannot measure, instead of opening
    /// a socket the filters will drop and reporting that as a network fault.
    #[test]
    fn an_armed_switch_is_named_instead_of_measured() {
        let line = dial_source("127.0.0.1", 9, Duration::from_millis(200), true);
        assert!(
            line.contains("not measurable here") && line.contains("kill switch is armed"),
            "the line has to say why it is not a measurement: {line}"
        );
        assert!(!line.contains("left from"), "and it must not claim a source: {line}");
    }

    /// A name that does not resolve is said, not guessed at.
    #[test]
    fn a_name_that_does_not_resolve_is_said() {
        let line = dial_source("this name is not a host.invalid", 443, Duration::from_millis(50), false);
        assert!(
            line.contains("could not look up"),
            "the line names the lookup as the failure: {line}"
        );
    }
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    /// The diagnostics carry a series, so the ring has to keep the newest ones
    /// and drop the oldest rather than growing without a bound.
    #[test]
    fn the_samples_ring_keeps_the_newest_and_resets() {
        reset_samples();
        assert!(samples().is_empty(), "a fresh session has no samples");
        for i in 0..(SAMPLE_KEEP + 5) {
            note_sample(&format!("sample {i}"));
        }
        let got = samples();
        assert_eq!(got.len(), SAMPLE_KEEP, "the ring is bounded");
        assert_eq!(got.last().unwrap(), &format!("sample {}", SAMPLE_KEEP + 4), "the newest is kept");
        assert_eq!(got.first().unwrap(), &"sample 5".to_string(), "the oldest five are gone");
        reset_samples();
        assert!(samples().is_empty(), "a new session starts clean");
    }
}
