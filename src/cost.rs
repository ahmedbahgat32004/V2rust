//! What a connection cost the window, in parts.
//!
//! The review called `connect()` a place where the UI thread blocks through a
//! name lookup, a config check and the firewall arm, and the honest way to
//! answer that is to time the parts rather than read the code. The timing itself
//! is a few `Instant`s in the connection path; the decision about what is worth a
//! line in the log lives here, where it can be tested without a window.

/// The one line the log gets, or nothing when the connection was quick.
///
/// Fifty milliseconds is the line: below it nothing is worth saying, because
/// most connections are below it and a line per connection would bury the log
/// the user is meant to read. Above it the parts are named in the order they
/// happened, so the answer is "the arm cost 300 ms" rather than "connecting was
/// slow".
pub fn line(parts: &[(&str, f64)]) -> Option<String> {
    let total: f64 = parts.iter().map(|(_, ms)| *ms).sum();
    if total < 50.0 {
        return None;
    }
    let each = parts
        .iter()
        .map(|(name, ms)| format!("{name} {ms:.0} ms"))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "Connecting took {total:.0} ms before the core was asked for: {each}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quick connection says nothing at all.
    #[test]
    fn a_quick_connection_says_nothing() {
        assert_eq!(line(&[("lookup", 2.0), ("config", 1.0), ("write", 3.0)]), None);
        assert_eq!(line(&[]), None);
    }

    /// At the line it speaks, and names every part in order.
    #[test]
    fn a_slow_connection_names_the_parts_in_order() {
        let l = line(&[
            ("lookup", 1500.0),
            ("config", 4.0),
            ("write", 2.0),
            ("check", 1.0),
            ("arm", 320.0),
        ])
        .expect("a line");
        assert!(l.starts_with("Connecting took 1827 ms"), "{l}");
        let order: Vec<usize> = ["lookup", "config", "write", "check", "arm"]
            .iter()
            .map(|n| l.find(n).unwrap_or_else(|| panic!("{n} missing from {l}")))
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{l}");
    }

    /// The line is exactly at fifty: fifty counts, forty-nine does not.
    #[test]
    fn the_line_is_at_fifty_milliseconds() {
        assert!(line(&[("arm", 49.9)]).is_none());
        assert!(line(&[("arm", 50.0)]).is_some());
    }
}
