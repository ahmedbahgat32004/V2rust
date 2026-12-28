//! Reading the core's connection table.
//!
//! sing-box answers its Clash-compatible `/connections` endpoint with JSON whose
//! numeric fields are sometimes numbers and sometimes strings, so every field is
//! read on its own: one unexpected type costs that field, never the payload.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::Duration;

/// One live connection as the core reports it.
#[derive(Debug)]
pub struct Conn {
    pub key: String,
    /// The source address of the connection as the core reports it. Both
    /// families are kept: a machine with IPv6 has most of a browser's traffic
    /// on IPv6, and dropping it here put all of that into "Other".
    pub ip: IpAddr,
    pub port: u16,
    /// `None` when the core left the counter out or sent something that is not
    /// a number: an absent counter is absent, not a zero, and it never adds
    /// bytes to a program's total.
    pub up: Option<u64>,
    pub down: Option<u64>,
}


/// The core's own running totals since it started.
///
/// These count every byte the core carried, including connections that opened
/// and closed between two readings, which is why the session numbers are taken
/// from here and not from the sum of the live table. `None` means the core did
/// not report that counter at all, which is not the same as zero.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub down: Option<u64>,
    pub up: Option<u64>,
}

/// One reading of the stats endpoint.
#[derive(Debug, Default)]
pub struct Parsed {
    pub totals: Totals,
    pub conns: Vec<Conn>,
}

/// Just the totals, for the accounting check.
pub fn totals(port: u16, secret: &str) -> Result<Totals, String> {
    let body = fetch(port, secret)?;
    Ok(parse(&body)?.totals)
}

/// Has this core said its stats endpoint is up?
///
/// sing-box prints a line when the restful api starts listening, and that line is
/// the only fact anyone has about when the endpoint is ready. The first fetch
/// after a connection waits for it - once - instead of timing out against a
/// listener that is still starting. That is the whole reason the first reading
/// used to cost a timeout and a second attempt on every connection: nothing was
/// waiting for the one piece of evidence the core itself prints.
static LISTENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A new core is about to start: nothing is known about its endpoint yet.
pub fn reset_listening() {
    LISTENING.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// Note a line from the core. Only the one that says the endpoint is listening
/// counts, and it is matched on the core's own words rather than on a guess.
pub fn note_line(line: &str) {
    let low = line.to_ascii_lowercase();
    if low.contains("restful api") && low.contains("listen") {
        LISTENING.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

pub fn listening() -> bool {
    LISTENING.load(std::sync::atomic::Ordering::SeqCst)
}

/// Wait for the core to say the endpoint is up, up to `budget`.
///
/// `false` is not a failure: it means the line did not come, and the caller asks
/// the endpoint anyway. It exists so that the wait is paid here, once, against a
/// fact, instead of every reading paying for a timeout.
pub fn wait_listening(budget: Duration) -> bool {
    let end = std::time::Instant::now() + budget;
    loop {
        if listening() {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Ask the core a few times before believing it is unreachable.
///
/// The core prints "restful api listening" and this probe can land in the same
/// second, so the first attempt can lose the race with a listener that is
/// still starting. A single attempt cannot tell that apart from a filter that
/// is blocking loopback, and both look identical in the log. Every attempt is
/// returned as its own line, so one run answers the question: if the second
/// attempt answers, it was a race; if all of them time out, the connection is
/// being blocked.
pub fn fetch_with_retries(
    port: u16,
    secret: &str,
    attempts: u32,
    delay: std::time::Duration,
) -> (Result<String, String>, Vec<String>) {
    let n = attempts.max(1);
    let mut lines = Vec::new();
    let mut last = Err(format!("could not reach 127.0.0.1:{port}"));
    for i in 1..=n {
        let r = fetch(port, secret);
        match &r {
            Ok(_) => {
                lines.push(format!(
                    "per-app stats: attempt {i} of {n} answered on 127.0.0.1:{port}."
                ));
                return (r, lines);
            }
            Err(e) => {
                lines.push(format!(
                    "per-app stats: attempt {i} of {n} to 127.0.0.1:{port} failed: {e}"
                ));
                last = Err(e.clone());
            }
        }
        if i < n {
            std::thread::sleep(delay);
        }
    }
    (last, lines)
}

/// Ask the core for its connection table. The secret is generated per session
/// and only ever guards a loopback port.
pub fn fetch(port: u16, secret: &str) -> Result<String, String> {
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    // A loopback port answers in a millisecond on an idle machine, but this
    // runs while a browser is loading a page, and a quarter of a second is not
    // a budget a loaded machine can always meet. The timeouts are wide enough
    // to stop inventing failures, and the error says which one it was, because
    // "refused" and "timed out" mean different things: nothing is listening, or
    // something is listening and not answering.
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::ConnectionRefused {
            format!("nothing is listening on 127.0.0.1:{port}")
        } else {
            format!("could not reach 127.0.0.1:{port}: {e}")
        }
    })?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(3000)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(1500)));
    let req = format!(
        "GET /connections HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {secret}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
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
            Err(e) => return Err(e.to_string()),
        }
    }
    parse_http(&String::from_utf8_lossy(&buf))
}

fn head_of(s: &str) -> String {
    s.chars().take(120).collect()
}

/// Split a raw HTTP answer into its body, de-chunked when the core streamed it.
pub fn parse_http(raw: &str) -> Result<String, String> {
    let (head, body) = match raw.split_once("\r\n\r\n") {
        Some(x) => x,
        None => return Err(format!("short answer from the stats port: {}", head_of(raw))),
    };
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        let line = head.lines().next().unwrap_or("").to_string();
        return Err(format!("stats port said {line}"));
    }
    let chunked = head.to_lowercase().contains("transfer-encoding: chunked");
    Ok(if chunked { dechunk(body) } else { body.to_string() })
}

/// Read the core's connection list. A field with an unexpected type is
/// skipped on its own; only a payload that is not JSON at all, or has no
/// connection list, is a failure, and the reason travels back for the log.
pub fn parse(body: &str) -> Result<Parsed, String> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("the answer was not JSON ({e})"))?;
    let totals = Totals {
        down: v.get("downloadTotal").and_then(num),
        up: v.get("uploadTotal").and_then(num),
    };
    let arr = v
        .get("connections")
        .ok_or("the answer had no connections field")?
        .as_array()
        .ok_or("connections was not a list")?;
    let mut out = Vec::with_capacity(arr.len());
    for c in arr {
        let Some(m) = c.get("metadata") else { continue };
        let Some(src) = m.get("sourceIP").and_then(|x| x.as_str()) else { continue };
        let Ok(ip) = src.parse::<IpAddr>() else { continue };
        let Some(port) = m.get("sourcePort").and_then(num) else { continue };
        let up = c.get("upload").and_then(num);
        let down = c.get("download").and_then(num);
        let key = c
            .get("id")
            .and_then(|x| {
                x.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| num(x).map(|n| n.to_string()))
            })
            .unwrap_or_else(|| format!("{src}:{port}"));
        out.push(Conn {
            key,
            ip,
            port: port as u16,
            up,
            down,
        });
    }
    Ok(Parsed { totals, conns: out })
}

/// The core streams a large connection list chunked, so the body arrives as
/// hex-sized pieces rather than plain JSON.
pub fn dechunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((line, tail)) = rest.split_once("\r\n") {
        let size_txt = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_txt, 16) else { break };
        if size == 0 {
            break;
        }
        if tail.len() < size {
            out.push_str(tail);
            break;
        }
        out.push_str(&tail[..size]);
        rest = tail[size..].strip_prefix("\r\n").unwrap_or(&tail[size..]);
    }
    out
}

/// The core sends some numbers as JSON strings. Accept both, per field.
fn num(v: &serde_json::Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Copied byte for byte from a running core (1.14.8, clash api on), with a
    /// real connection in it. Note `sourcePort` is a JSON string there.
    const REAL: &str = r#"{"connections":[{"chains":["direct"],"download":935,"id":"a864a82c-6b0e-4f0e-9a8f-3a1d0c2b7e51","metadata":{"destinationIP":"172.66.147.243","destinationPort":"80","dnsMode":"normal","host":"","network":"tcp","processPath":"","sourceIP":"127.0.0.1","sourcePort":"60308","type":"socks/socks-in"},"rule":"final","rulePayload":"","start":"2026-12-10T02:32:27.737260819+02:00","upload":75}],"downloadTotal":935,"memory":2727936,"uploadTotal":75}"#;

    /// The first fetch after a connection waits for the core's own line about its
    /// endpoint, and that wait is a fact rather than a clock: the line sets it,
    /// and nothing else does.
    #[test]
    fn the_endpoint_is_ready_when_the_core_says_so() {
        reset_listening();
        assert!(!listening());
        // a line that is not the core's says nothing about the endpoint
        note_line("12:00:00 connected to ams1.example.net");
        note_line("12:00:01 warning: the resolver answered slowly");
        assert!(!listening(), "a line about something else marked the endpoint ready");
        // the wait gives up rather than hanging, and says it gave up
        assert!(
            !wait_listening(Duration::from_millis(40)),
            "the wait did not give up on a core that never said it was listening"
        );
        // the core's own line is the one that counts
        note_line("12:00:02 restful api: listening on 127.0.0.1:9090");
        assert!(listening());
        assert!(wait_listening(Duration::from_millis(40)));
        // and a new core starts knowing nothing
        reset_listening();
        assert!(!listening());
    }

    #[test]
    fn reads_the_payload_a_real_core_sends() {
        let p = parse(REAL).expect("the real payload must parse");
        let c = p.conns;
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].port, 60308, "sourcePort arrives as a string");
        assert_eq!(c[0].ip, IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)));
        assert_eq!(c[0].down, Some(935));
        assert_eq!(c[0].up, Some(75));
        assert_eq!(c[0].key, "a864a82c-6b0e-4f0e-9a8f-3a1d0c2b7e51");
    }

    #[test]
    fn keeps_a_connection_whose_source_is_ipv6() {
        let body = r#"{"connections":[{"id":"x","upload":10,"download":20,
            "metadata":{"sourceIP":"2606:4700:4700::1111","sourcePort":"443"}}]}"#;
        let p = parse(body).expect("an IPv6 source must not drop the connection");
        assert_eq!(p.conns.len(), 1, "the IPv6 connection must be kept");
        assert_eq!(p.conns[0].ip, "2606:4700:4700::1111".parse::<IpAddr>().unwrap());
        assert_eq!(p.conns[0].port, 443);
    }

    #[test]
    fn a_number_may_be_a_string() {
        let body = r#"{"connections":[{"id":"x","upload":"1200","download":"3400",
            "metadata":{"sourceIP":"127.0.0.1","sourcePort":"50123"}}]}"#;
        let p = parse(body).expect("string numbers must parse");
        let c = p.conns;
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].up, c[0].down), (Some(1200), Some(3400)));
        assert_eq!(c[0].port, 50123);
    }

    #[test]
    fn one_bad_field_does_not_empty_the_panel() {
        let body = r#"{"connections":[
          {"id":"good","upload":10,"download":20,
           "metadata":{"sourceIP":"127.0.0.1","sourcePort":40001}},
          {"id":"odd","upload":{"nested":true},"download":"not a number","whatever":[1,2],
           "metadata":{"sourceIP":"127.0.0.1","sourcePort":"40002","host":null}},
          {"id":"nosocket","upload":1,"download":1,"metadata":{"sourceIP":"nonsense"}}
        ]}"#;
        let c = parse(body)
            .expect("a bad field must not fail the whole payload")
            .conns;
        assert_eq!(c.len(), 2, "the socketless entry drops out on its own");
        assert_eq!(c[0].down, Some(20));
        assert_eq!(c[1].port, 40002);
        assert_eq!(c[1].up, None, "an unreadable counter is absent, not zero");
        assert_eq!(c[1].down, None);
    }

    #[test]
    fn unknown_top_level_fields_are_ignored() {
        let body = r#"{"connections":[],"downloadTotal":0,"uploadTotal":0,"memory":2875392,
            "somethingNew":{"a":1},"version":3}"#;
        assert!(parse(body).expect("unknown fields are fine").conns.is_empty());
    }

    #[test]
    fn a_payload_without_a_list_says_why() {
        let e = parse(r#"{"error":"no"}"#).unwrap_err();
        assert!(e.contains("no connections field"), "{e}");
        let e = parse("<html>not json</html>").unwrap_err();
        assert!(e.contains("not JSON"), "{e}");
    }

    #[test]
    fn chunked_bodies_are_put_back_together() {
        // the real core streams the list chunked when it is long
        let raw = "4\r\n{\"co\r\ne\r\nnnections\":[]}\r\n0\r\n\r\n";
        assert_eq!(dechunk(raw), "{\"connections\":[]}");
        // a body cut short keeps what did arrive instead of losing all of it
        assert_eq!(dechunk("10\r\nabc"), "abc");
    }

    #[test]
    fn a_plain_http_answer_is_unwrapped() {
        let raw = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"connections\":[]}";
        assert_eq!(parse_http(raw).unwrap(), "{\"connections\":[]}");
    }

    #[test]
    fn a_chunked_http_answer_is_unwrapped() {
        let raw = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"co\r\ne\r\nnnections\":[]}\r\n0\r\n\r\n";
        assert_eq!(parse_http(raw).unwrap(), "{\"connections\":[]}");
    }

    #[test]
    fn a_refusal_is_reported_with_its_status() {
        let e = parse_http("HTTP/1.1 401 Unauthorized\r\n\r\n").unwrap_err();
        assert!(e.contains("401"), "{e}");
        let e = parse_http("nothing useful").unwrap_err();
        assert!(e.contains("short answer"), "{e}");
    }
}

#[cfg(test)]
mod cost {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::Instant;

    fn payload(n: usize) -> String {
        let mut conns = Vec::new();
        for i in 0..n {
            conns.push(format!(
                r#"{{"chains":["direct"],"download":{d},"id":"a864a82c-6b0e-4f0e-9a8f-3a1d0c2b7e{i:02}","metadata":{{"destinationIP":"172.66.147.243","destinationPort":"80","dnsMode":"normal","host":"","network":"tcp","processPath":"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe","sourceIP":"127.0.0.1","sourcePort":"{sp}","type":"socks/socks-in"}},"rule":"final","rulePayload":"","start":"2026-12-10T02:32:27.737260819+02:00","upload":{u}}}"#,
                d = 935 + i * 7,
                u = 75 + i,
                sp = 60300 + i
            ));
        }
        format!(
            r#"{{"connections":[{}],"downloadTotal":935,"memory":2727936,"uploadTotal":75}}"#,
            conns.join(",")
        )
    }

    /// The race his log showed: a probe lands on the stats port before the core
    /// can answer it. The next attempt has to answer, and the first has to be on
    /// the record.
    ///
    /// This test's own listener holds the port from the first moment and closes
    /// the first connection without answering. An earlier shape of it freed a
    /// port and started a server on that port 250ms later, which assumed nothing
    /// else in the process would take the port in between: true on this machine,
    /// and not true on the Windows runner, where the first attempt came back
    /// answered and the test failed with nothing wrong in the code it tests.
    #[test]
    fn a_probe_that_lands_before_the_core_answers_is_retried() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let body = payload(2);
        std::thread::spawn(move || {
            for (n, s) in l.incoming().take(2).enumerate() {
                let mut s = match s {
                    Ok(s) => s,
                    Err(_) => return,
                };
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                // the first probe is heard and dropped: the core is not ready
                if n == 0 {
                    continue;
                }
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let (r, lines) = fetch_with_retries(port, "s", 4, Duration::from_millis(50));
        assert!(r.is_ok(), "the second attempt should have answered: {lines:?}");
        assert!(
            lines.len() >= 2,
            "the first attempt has to be on the record: {lines:?}"
        );
        assert!(lines[0].contains("failed"), "{lines:?}");
        assert!(lines.last().unwrap().contains("answered"), "{lines:?}");
    }

    /// The real cost of one reading, so the refresh rate can be argued with
    /// numbers instead of a feeling. Run with --nocapture.
    #[test]
    fn one_reading_costs_this_much() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let body = payload(30);
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = match s {
                    Ok(s) => s,
                    Err(_) => return,
                };
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        // warm up
        for _ in 0..10 {
            let _ = fetch(port, "s");
        }
        let n = 200;
        let t0 = Instant::now();
        let mut total = 0usize;
        for _ in 0..n {
            let b = fetch(port, "s").expect("fetch");
            total += parse(&b).expect("parse").conns.len();
        }
        let per = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!(
            "COST one reading of {} connections: {:.3} ms ({} rows total)",
            total / n,
            per,
            total
        );
        assert!(total > 0);
    }
}
