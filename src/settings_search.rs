//! The Settings page's search, as a pure rule: which rows and which sections
//! answer what was typed. Kept beside the page rather than inside it so the
//! matching can be checked without a window.

/// The words a section is found by: its own name and the things it holds. A row
/// decides for itself from its own title and description; this list only decides
/// whether a section has anything to show.
pub const SECTION_WORDS: &[(&str, &str)] = &[
    (
        "Appearance",
        "language theme dark light per-app refresh arabic english interface colours \
         لغة ثيم شكل مظهر عربي انجليزي تحديث البرامج",
    ),
    (
        "Connection",
        "kill switch fail closed ipv6 quic bypass local network tls insecure ciphers certificate \
         اقفال قفل تام كيل سويتش تجاوز الشبكة المحلية شهادة شفرات",
    ),
    (
        "DNS",
        "dns resolver protocol address custom lookup name fake ip ad domains block primary \
         secondary server name \
         دنس ريسولفر بروتوكول عنوان اعلانات دومينات اسم اساسي احتياطي",
    ),
    (
        "Servers",
        "servers subscriptions update automatically refresh interval sort ping \
         سيرفرات اشتراكات تحديث تلقائي بنج ترتيب",
    ),
    ("Startup", "start with windows connect on launch autostart يبدأ مع ويندوز اتصال تلقائي"),
    (
        "Diagnostics",
        "diagnostics detailed log troubleshooting restore network core rule set version about \
         data folder self-test تشخيص لوج سجل مفصّل رجّع الشبكة كور قواعد اصدار",
    ),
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
        assert!(section_on("kill switch", "Connection"));
        assert!(!section_on("kill switch", "Diagnostics"));
        assert!(section_on("theme", "Interface"));
        assert!(!section_on("theme", "DNS"));
    }

    #[test]
    fn an_arabic_word_finds_the_section_it_belongs_to() {
        // the window is Arabic, so the box is typed in Arabic: a section whose
        // words are only English is a section that cannot be found
        assert!(section_on("\u{0634}\u{0628}\u{0643}\u{0629}", "Connection"));
        assert!(section_on("\u{0644}\u{063a}\u{0629}", "Interface"));
        assert!(!section_on("\u{0644}\u{063a}\u{0629}", "Connection"));
        assert!(anything("\u{062f}\u{0646}\u{0633}"));
    }

    #[test]
    fn nothing_matches_is_a_real_state() {
        assert!(!anything("zzzz"));
        assert!(anything("dns"));
        // the section's own name counts, so a search for a heading finds it
        assert!(section_on("restore", "Diagnostics"));
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    /// The page's order, as a list a person can read: what he touches while
    /// using the app first, the set-once things after it, diagnostics last.
    ///
    /// The sections are drawn in this order in `draw_settings`. The list lives
    /// here so that moving a card is a decision with a diff, not a copy-paste
    /// that leaves the search index pointing at the old order.
    pub const PAGE_ORDER: &[&str] = &[
        "Connection",
        "DNS",
        "Appearance",
        "Servers",
        "Startup",
        "Diagnostics",
    ];

    #[test]
    fn the_sections_are_the_ones_the_page_draws_and_each_has_a_name_in_his_language() {
        for name in PAGE_ORDER {
            assert!(
                SECTION_WORDS.iter().any(|(n, _)| n == name),
                "{name} is drawn but the search index has no words for it"
            );
            assert!(
                crate::lang::table_has(name),
                "{name} is a heading with no entry in the language table, so an Arabic window draws it in English"
            );
        }
        assert_eq!(
            SECTION_WORDS.len(),
            PAGE_ORDER.len(),
            "the search index has a section the page does not draw, or the other way round"
        );
    }

    /// Every section still answers its own words: the order changed, the search
    /// did not stop finding things.
    #[test]
    fn every_section_still_answers_a_word_from_its_own_list() {
        for (name, words) in SECTION_WORDS {
            let first = words.split_whitespace().next().expect("a word");
            assert!(
                section_on(first, name),
                "{name} does not answer its own word {first:?}"
            );
        }
        // and the heading itself, in both languages
        assert!(section_on("appearance", "Appearance"));
        assert!(section_on("مظهر", "Appearance"), "the word in the list is مظهر, without the article");
    }
}
