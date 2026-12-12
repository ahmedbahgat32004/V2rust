//! The window's end of the service pipe.
//!
//! `svcwire` says what a message is; this file is the only part that needs
//! Windows, and it is deliberately small: connect, say one line, read one line,
//! close. No threads, no shared state, no queue - a connect or a disconnect is
//! one round trip, and a status read is one round trip on the tick that already
//! exists.
//!
//! When service mode is off nothing listens, the open fails, and the window
//! treats that as "there is no service", not as an error to show: it is the
//! normal state for every user who has not turned service mode on.

use crate::svcwire::{Rep, Req, VERSION};

/// The pipe's name. One pipe, one service, and the name says which app owns it.
pub const PIPE: &str = r"\\.\pipe\v2rayrust-service";

/// Why a call to the service did not produce an answer, in words the window can
/// put in front of a person.
#[derive(Debug, Clone, PartialEq)]
pub enum Unreachable {
    /// Nothing is listening: service mode is off, or the service is not running.
    NoService,
    /// Something answered, but not with a line this window understands.
    Garbled,
    /// The service is running at a different version than this window.
    Version { service: String },
}

impl Unreachable {
    pub fn sentence(&self) -> String {
        match self {
            Unreachable::NoService => {
                "Service mode is not running. Turn it on in Settings to connect without a prompt."
                    .to_string()
            }
            Unreachable::Garbled => {
                "The service answered something this window does not understand. The log has the \
                 line it sent."
                    .to_string()
            }
            Unreachable::Version { service } => format!(
                "The service is version {service} and this window is {VERSION}. Update the \
                 service from Settings so the two match."
            ),
        }
    }
}

/// What came back from one exchange: the reply, or why there is none.
pub fn parse_reply(line: &str, window: &str) -> Result<Rep, Unreachable> {
    let rep = Rep::parse(line).ok_or(Unreachable::Garbled)?;
    if let Rep::Hello { version, compatible } = &rep {
        if !compatible || version != window {
            return Err(Unreachable::Version { service: version.clone() });
        }
    }
    Ok(rep)
}

/// The request that opens every exchange: the window says which version it is
/// before it asks for anything.
pub fn hello() -> Req {
    Req::Hello { version: VERSION.to_string() }
}

#[cfg(windows)]
pub fn ask(req: &Req) -> Result<Rep, Unreachable> {
    use std::io::{BufRead, BufReader, Write};
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE)
        .map_err(|_| Unreachable::NoService)?;
    f.write_all(req.encode().as_bytes())
        .map_err(|_| Unreachable::NoService)?;
    f.flush().map_err(|_| Unreachable::NoService)?;
    let mut line = String::new();
    BufReader::new(f)
        .read_line(&mut line)
        .map_err(|_| Unreachable::Garbled)?;
    parse_reply(&line, VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_at_another_version_is_a_version_problem_not_a_garbled_one() {
        let line = Rep::Hello { version: "1.85.0".to_string(), compatible: false }.encode();
        assert_eq!(
            parse_reply(&line, "1.86.0"),
            Err(Unreachable::Version { service: "1.85.0".to_string() })
        );
    }

    #[test]
    fn a_service_that_says_compatible_but_names_another_version_is_still_refused() {
        // the flag is the service's opinion; the version is the fact
        let line = Rep::Hello { version: "1.85.0".to_string(), compatible: true }.encode();
        assert!(matches!(
            parse_reply(&line, "1.86.0"),
            Err(Unreachable::Version { .. })
        ));
    }

    #[test]
    fn the_same_version_is_accepted_and_so_is_a_status_reply() {
        let hello = Rep::Hello { version: VERSION.to_string(), compatible: true }.encode();
        assert!(parse_reply(&hello, VERSION).is_ok());
        let status = Rep::Status {
            phase: "idle".to_string(),
            server: String::new(),
            detail: String::new(),
        }
        .encode();
        assert_eq!(
            parse_reply(&status, VERSION),
            Ok(Rep::Status { phase: "idle".to_string(), server: String::new(), detail: String::new() })
        );
    }

    #[test]
    fn rubbish_is_garbled_and_never_guessed() {
        assert_eq!(parse_reply("", VERSION), Err(Unreachable::Garbled));
        assert_eq!(parse_reply("WHAT\n", VERSION), Err(Unreachable::Garbled));
    }

    #[test]
    fn every_unreachable_has_a_sentence_a_person_can_read() {
        for u in [
            Unreachable::NoService,
            Unreachable::Garbled,
            Unreachable::Version { service: "1.80.0".to_string() },
        ] {
            let s = u.sentence();
            assert!(s.len() > 30 && s.ends_with('.'), "{s}");
        }
    }
}
