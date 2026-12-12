//! The wire between the window and the service.
//!
//! Service mode moves the privileged half of the app - the core process, the
//! adapter, the routes, the filters - into a service that outlives the window.
//! The two talk over one named pipe, and this module is the only thing that
//! knows what a message looks like: the framing, the verbs, and the rule that
//! decides whether the two ends may work together at all.
//!
//! It is text, one message per line, because a failure inside a LocalSystem
//! process leaves no window and no console: whatever crosses this pipe can also
//! go into a log and be read by a person. Nothing here touches Windows, so the
//! rules are tested off Windows and the pipe is the only part that needs a
//! machine.
//!
//! What a client may say is a small, closed set. It names a server by the id it
//! already holds; it never sends a config, a path or a command line. The service
//! builds the config itself with the same code the app uses, so a compromised
//! window cannot hand it something else to run.

/// This build's version, the one the service and the window compare.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the window may ask for.
#[derive(Debug, Clone, PartialEq)]
pub enum Req {
    /// Always the first line on a fresh pipe: the version the window is.
    Hello { version: String },
    Status,
    Connect { server: String },
    Disconnect,
}

/// What the service answers with.
#[derive(Debug, Clone, PartialEq)]
pub enum Rep {
    /// The service's own version, and whether it will work with the window's.
    Hello { version: String, compatible: bool },
    Status { phase: String, server: String, detail: String },
    Ok,
    /// A refusal or a failure, in words a person can read.
    Err { message: String },
}

/// A field that goes on the wire must not be able to end its own line or be
/// read as another field. Ids are opaque and versions are dotted numbers, so
/// anything with a control character in it is not one of ours.
fn clean(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > 200 {
        return None;
    }
    if s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(s.to_string())
}

impl Req {
    pub fn encode(&self) -> String {
        match self {
            Req::Hello { version } => format!("HELLO {version}\n"),
            Req::Status => "STATUS\n".to_string(),
            Req::Connect { server } => format!("CONNECT {server}\n"),
            Req::Disconnect => "DISCONNECT\n".to_string(),
        }
    }

    /// `None` for a line this protocol does not define. The caller answers with
    /// a refusal sentence rather than closing the pipe, so a person sees why.
    pub fn parse(line: &str) -> Option<Req> {
        let line = line.trim_end_matches(['\r', '\n']);
        let mut parts = line.splitn(2, ' ');
        match (parts.next()?, parts.next()) {
            ("HELLO", Some(v)) => Some(Req::Hello { version: clean(v)? }),
            ("STATUS", None) => Some(Req::Status),
            ("CONNECT", Some(s)) => Some(Req::Connect { server: clean(s)? }),
            ("DISCONNECT", None) => Some(Req::Disconnect),
            _ => None,
        }
    }
}

impl Rep {
    pub fn encode(&self) -> String {
        match self {
            Rep::Hello { version, compatible } => {
                format!("HELLO {version} {}\n", if *compatible { "ok" } else { "no" })
            }
            Rep::Status { phase, server, detail } => {
                format!("STATUS {phase} {server} {detail}\n")
            }
            Rep::Ok => "OK\n".to_string(),
            Rep::Err { message } => format!("ERR {message}\n"),
        }
    }

    pub fn parse(line: &str) -> Option<Rep> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (verb, rest) = match line.find(' ') {
            Some(i) => (&line[..i], &line[i + 1..]),
            None => (line, ""),
        };
        match verb {
            "HELLO" => {
                let mut it = rest.splitn(2, ' ');
                let version = clean(it.next()?)?;
                let compatible = match it.next()? {
                    "ok" => true,
                    "no" => false,
                    _ => return None,
                };
                Some(Rep::Hello { version, compatible })
            }
            "STATUS" => {
                let mut it = rest.splitn(3, ' ');
                Some(Rep::Status {
                    phase: it.next()?.to_string(),
                    server: it.next()?.to_string(),
                    detail: it.next().unwrap_or("").to_string(),
                })
            }
            "OK" if rest.is_empty() => Some(Rep::Ok),
            "ERR" => Some(Rep::Err { message: rest.to_string() }),
            _ => None,
        }
    }
}

/// Whether a window and a service may work together: the same major and minor
/// version, whatever the patch. A zip is unpacked by hand, so an app can be
/// replaced while an older service keeps running; refusing early and saying so
/// is better than a new window talking to an old service and half-working.
pub fn compatible(window: &str, service: &str) -> bool {
    let cut = |v: &str| {
        let mut p = v.trim().split('.');
        (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string())
    };
    let (wa, wb) = cut(window);
    let (sa, sb) = cut(service);
    !wa.is_empty() && wa == sa && wb == sb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_survives_the_round_trip() {
        for r in [
            Req::Hello { version: VERSION.to_string() },
            Req::Status,
            Req::Connect { server: "01J8Z3K4Q5".to_string() },
            Req::Disconnect,
        ] {
            assert_eq!(Req::parse(&r.encode()), Some(r));
        }
    }

    #[test]
    fn every_reply_survives_the_round_trip() {
        for r in [
            Rep::Hello { version: VERSION.to_string(), compatible: true },
            Rep::Status {
                phase: "connected".to_string(),
                server: "01J8Z3K4Q5".to_string(),
                detail: "Berlin".to_string(),
            },
            Rep::Ok,
            Rep::Err { message: "the core did not start".to_string() },
        ] {
            assert_eq!(Rep::parse(&r.encode()), Some(r));
        }
    }

    #[test]
    fn a_line_this_protocol_does_not_define_is_refused_not_guessed() {
        for line in ["", "CONNECT", "STATUS now", "hello", "RUN calc.exe", "CONNECT ", "HELLO"] {
            assert_eq!(Req::parse(line), None, "{line:?} should not parse");
        }
    }

    #[test]
    fn a_field_cannot_end_its_own_line() {
        // a server id with a newline in it would smuggle a second verb through
        assert_eq!(Req::parse("CONNECT abc\nDISCONNECT\n"), None);
        assert_eq!(Req::parse("CONNECT abc\rDISCONNECT"), None);
        assert_eq!(Req::parse(&format!("CONNECT {}", "x".repeat(201))), None);
    }

    #[test]
    fn the_window_and_the_service_must_share_a_major_and_minor() {
        assert!(compatible("1.86.0", "1.86.3"));
        assert!(compatible("1.86.0", "1.86.0"));
        assert!(!compatible("1.86.0", "1.85.9"));
        assert!(!compatible("1.86.0", "2.0.0"));
        assert!(!compatible("", "1.86.0"));
        assert!(!compatible("1.86.0", ""));
    }

    #[test]
    fn a_hello_that_disagrees_says_no_and_still_carries_the_version() {
        let rep = Rep::Hello { version: "1.85.0".to_string(), compatible: false };
        assert_eq!(
            Rep::parse(&rep.encode()),
            Some(Rep::Hello { version: "1.85.0".to_string(), compatible: false })
        );
    }
}
