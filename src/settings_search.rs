//! The Settings page's search, as a pure rule: which rows and which sections
//! answer what was typed. Kept beside the page rather than inside it so the
//! matching can be checked without a window.

/// The words a section is found by: its own name and the things it holds. A row
/// decides for itself from its own title and description; this list only decides
/// whether a section has anything to show.
pub const SECTION_WORDS: &[(&str, &str)] = &[
    ("LOOK", "new look presentation tinted log rows chips pills proportion bars classic window"),
    ("NETWORK", "fail closed kill switch bypass local network plain dns udp http/3 fake ip block ad domains"),
    ("DNS", "dns resolver protocol address custom"),
    ("SUBSCRIPTIONS", "subscriptions update automatically refresh interval"),
    ("TLS", "allow insecure tls ciphers ipv6 quic udp 443 certificate"),
    ("STARTUP", "start with windows connect on launch autostart"),
    ("LOG", "detailed log troubleshooting core per-connection"),
    ("APPEARANCE", "appearance theme dark light language arabic english"),
    ("RECOVERY", "recovery restore network diagnostics bundle"),
    ("ABOUT", "about version core adapter data folder self-test files"),
];

/// Does this text answer the search? An empty search matches everything, so an
/// untouched page draws exactly as it did before there was a box.
pub fn hit(q: &str, text: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.is_empty() || text.to_lowercase().contains(&q)
}

/// Whether a section has anything to show. A section with no matching row is not
/// drawn at all, heading included: a heading over an empty block is worse than no
/// heading.
pub fn section_on(q: &str, name: &str) -> bool {
    if q.trim().is_empty() {
        return true;
    }
    match SECTION_WORDS.iter().find(|(n, _)| *n == name) {
        Some((_, words)) => hit(q, words) || hit(q, name),
        None => true,
    }
}

/// Whether anything at all on the page answers: the one question behind the
/// "nothing matches" line.
pub fn anything(q: &str) -> bool {
    q.trim().is_empty() || SECTION_WORDS.iter().any(|(n, _)| section_on(q, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_search_shows_everything() {
        assert!(hit("", "Fail closed"));
        assert!(hit("   ", "Fail closed"));
        assert!(anything(""));
        for (n, _) in SECTION_WORDS {
            assert!(section_on("", n), "{n} hidden with no search");
        }
    }

    #[test]
    fn a_word_finds_the_row_that_has_it() {
        assert!(hit("kill switch", "Kill switch (block traffic if the tunnel drops)"));
        assert!(hit("KILL", "kill switch"));
        assert!(hit("dns", "Plain DNS over UDP"));
        assert!(!hit("kill switch", "Start with Windows"));
    }

    #[test]
    fn a_section_with_nothing_matching_is_hidden() {
        assert!(section_on("kill switch", "NETWORK"));
        assert!(!section_on("kill switch", "ABOUT"));
        assert!(section_on("theme", "APPEARANCE"));
        assert!(!section_on("theme", "DNS"));
    }

    #[test]
    fn nothing_matches_is_a_real_state() {
        assert!(!anything("zzzz"));
        assert!(anything("dns"));
        // the section's own name counts, so a search for a heading finds it
        assert!(section_on("recovery", "RECOVERY"));
    }
}
