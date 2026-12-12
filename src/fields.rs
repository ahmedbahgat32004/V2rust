//! Text that came from outside, made safe to draw, log and write.
//!
//! A server's name, address and path arrive from a share link, a subscription
//! or a pasted config file, and nothing stops one of them carrying a newline, a
//! carriage return, an escape sequence or a bidirectional override. Every one of
//! those does something in a place a person reads:
//!
//! - a newline in a name writes a line in the log the app never wrote, and in a
//!   diagnostics file it looks like a line of the file;
//! - an escape sequence can move the cursor over text that matters, or colour a
//!   line as if it were an error;
//! - a bidirectional override can make a host name read as a different host
//!   name, which is the one thing a VPN client must never do.
//!
//! The audit called this "control characters in server fields". The rule is that
//! a field that reaches a screen, a log line or the config carries printable
//! characters only. What must be kept is kept: the joiner characters Arabic
//! shaping needs are not controls and are left alone, and so is every ordinary
//! character of every script.

/// Is this a character that can change how a line looks rather than be one?
fn is_hidden(c: char) -> bool {
    if c.is_control() {
        // C0 and C1 controls, DEL, and the C1 block
        return true;
    }
    matches!(
        c,
        // line and paragraph separators: a newline by another name
        '\u{2028}' | '\u{2029}'
        // bidirectional embeddings, overrides and isolates: these can reorder a
        // host name on screen so that it reads as another one
        | '\u{202A}'..='\u{202E}'
        | '\u{2066}'..='\u{2069}'
    )
}

/// The text with every character that can change how a line looks removed.
/// Everything else, including the joiners Arabic shaping uses, is kept exactly.
pub fn clean(s: &str) -> String {
    if !s.chars().any(is_hidden) {
        return s.to_string();
    }
    s.chars().filter(|c| !is_hidden(*c)).collect()
}

/// Whether this text is already clean, so a caller can skip the copy.
pub fn is_clean(s: &str) -> bool {
    !s.chars().any(is_hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_name_is_untouched() {
        for s in [
            "Amsterdam-01",
            "سيرفر القاهرة",
            "東京",
            "a b c",
            "vless://x@y:443",
        ] {
            assert_eq!(clean(s), s);
            assert!(is_clean(s), "{s}");
        }
    }

    /// The one that writes a line the app never wrote.
    #[test]
    fn a_newline_in_a_name_is_removed() {
        assert_eq!(clean("Berlin\n12:00:00 Connected."), "Berlin12:00:00 Connected.");
        assert_eq!(clean("a\r\nb"), "ab");
        assert_eq!(clean("a\tb"), "ab");
        assert!(!is_clean("a\nb"));
    }

    /// An escape sequence, and a null.
    #[test]
    fn escape_sequences_and_nulls_are_removed() {
        assert_eq!(clean("\u{1b}[31mred\u{1b}[0m"), "[31mred[0m");
        assert_eq!(clean("a\0b"), "ab");
        assert_eq!(clean("a\u{7f}b"), "ab");
    }

    /// The one that can make a host name read as another host name.
    #[test]
    fn a_bidirectional_override_is_removed() {
        // "evil.com" written right-to-left so it reads as "moc.live"
        let s = "\u{202E}moc.live\u{202C}";
        assert_eq!(clean(s), "moc.live");
        assert!(!is_clean(s));
    }

    /// The joiners Arabic shaping depends on are not controls, and a cleaner
    /// that ate them would break the window's own text.
    #[test]
    fn the_joiners_arabic_needs_are_kept() {
        let s = "\u{200C}\u{200D}";
        assert_eq!(clean(s), s);
        assert!(is_clean(s));
    }
}
