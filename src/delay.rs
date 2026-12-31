//! Per-server latency from the core's own delay test.
//!
//! The number next to a server used to come from an echo to the server's
//! address. That measures whatever answers that address — a CDN edge, a load
//! balancer, a machine that is up while its proxy is not — and says nothing
//! about whether the server can carry a request. It also produced one number
//! for every server behind the same CDN.
//!
//! Here the core itself makes a real HTTP request through one server's outbound
//! and times it. One process holds an outbound per server, and the core's
//! Clash-compatible API times each one on demand, so the number that comes back
//! is what that server did with real traffic, and a server that cannot carry
//! the request reports a failure instead of a number.

use crate::link::Server;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::Duration;

/// What the core fetches through each server: the smallest answer that proves
/// a request crossed the network and came back.
pub const TEST_URL: &str = "http://www.gstatic.com/generate_204";
/// How long the core may take before it calls the server dead.
pub const TEST_TIMEOUT_MS: u32 = 5000;
/// How long we wait for the core's answer, ever. The core honours the timeout
/// asked for on a server that blackholes traffic (measured: an answer at the
/// requested 5 s, two dead servers in parallel in 5 s of wall time), so this is
/// a ceiling for the cases the core cannot bound itself — a name that has to
/// resolve first, an API that stops answering — and nothing waits past it.
pub const ROW_WAIT_MS: u64 = 8_000;

/// How many servers a pass times at once. Every probe is a handshake from his
/// own address: a list of forty started at the same moment is forty handshakes
/// in the same second, which is what a provider reads as an attack and answers
/// by resetting the subscription.
pub const PING_IN_FLIGHT: usize = 16;

/// How long a pass over `n` servers may take before the rows still waiting are
/// marked failed. The window means a pass takes one timeout per sixteen
/// servers, so the deadline has to move with the list: a fixed twelve seconds
/// would fail the tail of a long list that is working perfectly well.
pub fn pass_deadline(n: usize) -> std::time::Duration {
    let batches = n.div_ceil(PING_IN_FLIGHT.max(1)) as u64;
    let worst = batches * TEST_TIMEOUT_MS as u64 + 2_000;
    std::time::Duration::from_millis(worst.max(12_000))
}

/// One measurement, ready for the row.
#[derive(Clone, Debug)]
pub struct Delay {
    pub ms: u32,
    /// where the request went, for the tooltip
    pub target: String,
}

/// The outbound tag for a server's position in the list.
pub fn tag(i: usize) -> String {
    format!("srv-{i}")
}

/// The outbound tag a row is timed through while a core is already running:
/// the connected server is that core's own proxy outbound, and every other
/// server rides along as one of the test outbounds the running config carries.
pub fn tag_while_connected(i: usize, connected: usize) -> String {
    if i == connected {
        "proxy".to_string()
    } else {
        tag(i)
    }
}

/// A config that holds one outbound per server plus the API that times them,
/// and no inbound: nothing is proxied through this process, it only makes the
/// requests the test asks for. The indices of the servers whose outbound could
/// be built come back with it; the rest are left out and reported by the caller.
pub fn build(servers: &[Server], api_port: u16, secret: &str) -> (Value, Vec<usize>) {
    let all: Vec<usize> = (0..servers.len()).collect();
    build_for(servers, &all, api_port, secret)
}

/// The same config, for the rows a pass is actually timing.
///
/// The whole list used to be written into the test config on every pass: a
/// 2,680-server list meant a config with 2,680 outbounds, megabytes of JSON, and
/// a second core that parsed all of them before it could answer about sixteen.
/// The tag is the server's own index, not its position in this list, so a row's
/// tag does not change because another row was left out.
pub fn build_for(
    servers: &[Server],
    rows: &[usize],
    api_port: u16,
    secret: &str,
) -> (Value, Vec<usize>) {
    let mut outbounds = Vec::new();
    let mut included = Vec::new();
    for i in rows.iter().copied() {
        let Some(srv) = servers.get(i) else {
            continue;
        };
        if let Ok(mut ob) = crate::vpn::outbound(srv) {
            ob["tag"] = json!(tag(i));
            outbounds.push(ob);
            included.push(i);
        }
    }
    outbounds.push(json!({ "type": "direct", "tag": "direct" }));
    let cfg = json!({
        "log": { "level": "error" },
        "experimental": {
            "clash_api": {
                "external_controller": format!("127.0.0.1:{api_port}"),
                "secret": secret
            }
        },
        "outbounds": outbounds
    });
    (cfg, included)
}

/// The API call that times one outbound.
pub fn url_for(tag: &str, timeout_ms: u32) -> String {
    format!(
        "/proxies/{tag}/delay?timeout={timeout_ms}&url={}",
        pct(TEST_URL)
    )
}

/// Percent-encode the query value, so the API reads the URL and not its own
/// parameters out of it.
fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The delay the core measured, or the reason it has none.
pub fn parse(body: &str) -> Result<u32, String> {
    let v: Value = serde_json::from_str(body.trim())
        .map_err(|_| "the core's answer was not JSON".to_string())?;
    if let Some(ms) = v.get("delay").and_then(|d| d.as_u64()) {
        return Ok(ms as u32);
    }
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        return Err(match msg {
            "Timeout" => "no answer inside the core's timeout".to_string(),
            "An error occurred in the delay test" => {
                "the request through this server failed".to_string()
            }
            other => other.to_string(),
        });
    }
    Err("the core's answer had no delay in it".to_string())
}

/// One request to the core's API on loopback. The secret only guards a loopback
/// port and is generated per run.
pub fn http_get(port: u16, secret: &str, path: &str) -> Result<(u16, String), String> {
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(400))
        .map_err(|e| format!("the core's API port: {e}"))?;
    let wait = Duration::from_millis(ROW_WAIT_MS);
    let _ = s.set_read_timeout(Some(wait));
    let _ = s.set_write_timeout(Some(Duration::from_millis(1000)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {secret}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > 100_000 {
                    break;
                }
            }
            Err(e) => return Err(format!("no answer from the core's API: {e}")),
        }
    }
    let raw = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| "short answer from the core's API".to_string())?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok((status, body.to_string()))
}

/// Time one outbound. A non-200 answer carries the core's reason, not a number.
pub fn query(port: u16, secret: &str, tag: &str, timeout_ms: u32) -> Result<u32, String> {
    let (status, body) = http_get(port, secret, &url_for(tag, timeout_ms))?;
    let ms = parse(&body)?;
    if status != 200 {
        return Err(format!("the core answered {status}"));
    }
    Ok(ms)
}

/// Whether the API is up yet: the config is accepted before the port answers,
/// so the caller waits for this instead of sleeping a fixed time.
pub fn api_ready(port: u16, secret: &str) -> bool {
    match http_get(port, secret, "/version") {
        Ok((status, _)) => status == 200,
        Err(_) => false,
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::*;

    /// A list that fits in one window keeps the old twelve seconds.
    #[test]
    fn a_short_list_keeps_the_old_deadline() {
        assert_eq!(pass_deadline(1), std::time::Duration::from_secs(12));
        assert_eq!(pass_deadline(16), std::time::Duration::from_secs(12));
    }

    /// A longer one gets the time the window needs: one timeout per sixteen
    /// servers, plus the margin. Sixteen fit in a window; seventeen need two.
    #[test]
    fn a_long_list_gets_the_time_its_window_needs() {
        // two windows: 2 x 5 s + 2 s = 12 s, still the old floor
        assert_eq!(pass_deadline(17), std::time::Duration::from_secs(12));
        // three windows: 15 + 2 = 17 s
        assert_eq!(pass_deadline(40), std::time::Duration::from_secs(17));
        // seven windows: 35 + 2 = 37 s
        assert_eq!(pass_deadline(100), std::time::Duration::from_secs(37));
    }

    /// The deadline never shrinks as the list grows, so a list that is working
    /// cannot be cut off earlier than a shorter one.
    #[test]
    fn the_deadline_never_shrinks() {
        let mut last = std::time::Duration::ZERO;
        for n in 0..200 {
            let d = pass_deadline(n);
            assert!(d >= last, "{n}: {d:?} < {last:?}");
            assert!(d >= std::time::Duration::from_secs(12), "{n}: {d:?}");
            last = d;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_api_cannot_hold_a_row_past_the_ceiling() {
        // a port that accepts and then says nothing: exactly the case where the
        // core stops answering, which used to leave a row pending with no end
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let held: Vec<_> = (0..4).filter_map(|_| l.accept().ok()).collect();
            std::thread::sleep(Duration::from_secs(30));
            drop(held);
        });
        let started = std::time::Instant::now();
        let r = query(port, "s", "srv-0", TEST_TIMEOUT_MS);
        let took = started.elapsed();
        assert!(r.is_err(), "a silent API must not produce a number");
        assert!(
            took >= Duration::from_millis(ROW_WAIT_MS - 500)
                && took <= Duration::from_millis(ROW_WAIT_MS + 3000),
            "the wait must end at the ceiling, took {took:?}"
        );
    }

    #[test]
    // Both sides are constants, and the relationship between them is the rule.
    #[allow(clippy::assertions_on_constants)]
    fn the_ceiling_is_above_the_cores_own_timeout_and_below_the_pass_cap() {
        assert!(ROW_WAIT_MS as u32 > TEST_TIMEOUT_MS);
        assert!(ROW_WAIT_MS <= 10_000);
    }

    fn srv(address: &str, port: u16) -> Server {
        Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            address: address.into(),
            port,
            network: "ws".into(),
            security: "tls".into(),
            path: "/ws".into(),
            ..Default::default()
        }
    }

    #[test]
    fn every_server_gets_its_own_outbound_and_a_tag() {
        let list = vec![srv("a.example", 443), srv("b.example", 8443), srv("c.example", 80)];
        let (cfg, included) = build(&list, 47811, "s3cr3t");
        assert_eq!(included, vec![0, 1, 2]);
        let obs = cfg["outbounds"].as_array().unwrap();
        // three servers plus direct
        assert_eq!(obs.len(), 4);
        assert_eq!(obs[0]["tag"], json!("srv-0"));
        assert_eq!(obs[0]["server"], json!("a.example"));
        assert_eq!(obs[1]["server_port"], json!(8443));
        assert_eq!(cfg["experimental"]["clash_api"]["external_controller"], json!("127.0.0.1:47811"));
        assert_eq!(cfg["experimental"]["clash_api"]["secret"], json!("s3cr3t"));
        // nothing is proxied through this process
        assert!(cfg.get("inbounds").is_none());
    }

    #[test]
    fn a_server_that_cannot_be_built_is_left_out_not_guessed() {
        let mut bad = srv("d.example", 443);
        bad.network = "kcp".into();
        let (cfg, included) = build(&[srv("a.example", 443), bad], 47811, "x");
        assert_eq!(included, vec![0]);
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_query_carries_the_test_url_encoded() {
        let u = url_for("srv-2", 5000);
        assert_eq!(
            u,
            "/proxies/srv-2/delay?timeout=5000&url=http%3A%2F%2Fwww.gstatic.com%2Fgenerate_204"
        );
    }

    #[test]
    fn a_delay_parses_and_a_timeout_does_not_become_a_number() {
        assert_eq!(parse(r#"{"delay":41}"#), Ok(41));
        assert!(parse(r#"{"delay":"41"}"#).is_err());
        let e = parse(r#"{"message":"Timeout"}"#).unwrap_err();
        assert!(e.contains("timeout"), "{e}");
        let e = parse(r#"{"message":"An error occurred in the delay test"}"#).unwrap_err();
        assert!(e.contains("failed"), "{e}");
        assert!(parse("not json").is_err());
    }
    /// A pass writes a config for the rows it is timing, and a row's tag is its
    /// own index so a shorter config never renumbers the rows it does hold.
    #[test]
    fn a_pass_writes_only_the_rows_it_is_timing() {
        let srv = |n: &str| Server {
            name: n.to_string(),
            address: format!("{n}.example"),
            port: 443,
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            ..Default::default()
        };
        let servers = vec![srv("a"), srv("b"), srv("c"), srv("d")];
        let rows = vec![1, 3];
        let (cfg, included) = build_for(&servers, &rows, 1080, "s");
        assert_eq!(included, vec![1, 3], "the included rows are not the ones asked for");
        let tags: Vec<String> = cfg["outbounds"]
            .as_array()
            .expect("outbounds")
            .iter()
            .filter_map(|o| o["tag"].as_str().map(|t| t.to_string()))
            .collect();
        assert!(tags.contains(&tag(1)) && tags.contains(&tag(3)), "the tags are not the rows': {tags:?}");
        assert!(!tags.contains(&tag(0)) && !tags.contains(&tag(2)), "a row that was not asked for is in the config: {tags:?}");
        assert!(tags.contains(&"direct".to_string()), "the direct outbound went missing");

        // and the whole list is still what the old call means
        let (all, included_all) = build(&servers, 1080, "s");
        assert_eq!(included_all, vec![0, 1, 2, 3]);
        assert_eq!(all["outbounds"].as_array().unwrap().len(), 5, "four servers and direct");
    }

}

