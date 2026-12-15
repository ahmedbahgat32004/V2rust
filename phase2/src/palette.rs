//! The palette: the one place a colour value is written down.
//!
//! The UI asks for a colour by name. The theme supplies the value and the user's
//! saved overrides sit on top of it, keyed by the same name. The key names are
//! stable because the settings file stores overrides under them: renaming one would
//! orphan a colour he picked. Nothing outside this file may write a colour literal,
//! which `ci/test-colours.sh` checks.
//!
//! Colours are [r, g, b, a], so a translucent role such as the halo keeps its alpha
//! through a save and a reload.

use std::collections::BTreeMap;

/// A group in the colour editor, in the order he asked for.
pub struct Group {
    /// Stable id, used in logs and as the editor's section key.
    pub name: &'static str,
    /// Arabic heading the editor draws.
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

pub const GROUPS: [Group; 4] = [
    Group {
        name: "surfaces",
        label: "الأسطح",
        keys: &["bg", "card", "card_hi", "line", "line_soft", "tint"],
    },
    Group { name: "text", label: "النصوص", keys: &["ink", "quiet", "on"] },
    Group {
        name: "state",
        label: "حالات الاتصال",
        keys: &["connected", "connecting", "idle", "error", "stopped"],
    },
    Group {
        name: "accent",
        label: "اللون المميز وعلاماته",
        keys: &["accent", "accent_soft", "accent_line", "disc", "disc_halo", "shield"],
    },
];

/// Dark is the reference palette he approved: a navy page, cards one step lighter,
/// and one green accent. Light keeps the same roles on a pale page.
pub fn defaults(light: bool) -> [(&'static str, [u8; 4]); 20] {
    if light {
        [
            ("bg", [0xf5, 0xf7, 0xfb, 0xff]),
            ("card", [0xff, 0xff, 0xff, 0xff]),
            ("card_hi", [0xf9, 0xfb, 0xfd, 0xff]),
            ("line", [0xdd, 0xe3, 0xec, 0xff]),
            ("line_soft", [0x0e, 0x15, 0x23, 12]),
            ("tint", [0xe9, 0xee, 0xf6, 0xff]),
            ("ink", [0x0e, 0x15, 0x23, 0xff]),
            ("quiet", [0x5d, 0x68, 0x78, 0xff]),
            ("on", [0xff, 0xff, 0xff, 0xff]),
            ("connected", [0x11, 0xa8, 0x6a, 0xff]),
            ("connecting", [0x11, 0xa8, 0x6a, 150]),
            ("idle", [0xb8, 0x79, 0x1f, 0xff]),
            ("error", [0xc9, 0x38, 0x4f, 0xff]),
            ("stopped", [0x5d, 0x68, 0x78, 0xff]),
            ("accent", [0x11, 0xa8, 0x6a, 0xff]),
            ("accent_soft", [0x11, 0xa8, 0x6a, 24]),
            ("accent_line", [0x11, 0xa8, 0x6a, 80]),
            ("disc", [0xff, 0xff, 0xff, 0xff]),
            ("disc_halo", [0x0e, 0x15, 0x23, 10]),
            ("shield", [0x0f, 0x8f, 0x5b, 0xff]),
        ]
    } else {
        [
            ("bg", [0x08, 0x0c, 0x17, 0xff]),
            ("card", [0x0a, 0x11, 0x21, 0xff]),
            ("card_hi", [0x0d, 0x16, 0x28, 0xff]),
            ("line", [0x1c, 0x25, 0x37, 0xff]),
            ("line_soft", [0xff, 0xff, 0xff, 14]),
            ("tint", [0x10, 0x1a, 0x2c, 0xff]),
            ("ink", [0xee, 0xee, 0xee, 0xff]),
            ("quiet", [0x9a, 0xa4, 0xb2, 0xff]),
            ("on", [0x08, 0x11, 0x1f, 0xff]),
            ("connected", [0x4c, 0xd4, 0x92, 0xff]),
            ("connecting", [0x4c, 0xd4, 0x92, 140]),
            ("idle", [0xe6, 0xb3, 0x4d, 0xff]),
            ("error", [0xf2, 0x63, 0x7e, 0xff]),
            ("stopped", [0x9a, 0xa4, 0xb2, 0xff]),
            ("accent", [0x4c, 0xd4, 0x92, 0xff]),
            ("accent_soft", [0x4c, 0xd4, 0x92, 26]),
            ("accent_line", [0x4c, 0xd4, 0x92, 90]),
            ("disc", [0xff, 0xff, 0xff, 0xff]),
            ("disc_halo", [0xff, 0xff, 0xff, 9]),
            ("shield", [0x12, 0xa8, 0x6e, 0xff]),
        ]
    }
}

/// Every key, in editor order, each with the colour it resolves to: the theme
/// default unless he overrode it. A saved key the theme does not know is ignored
/// rather than crashing the screen.
pub fn resolve(light: bool, overrides: &BTreeMap<String, [u8; 4]>) -> Vec<(&'static str, [u8; 4])> {
    let mut out = Vec::with_capacity(20);
    for group in GROUPS.iter() {
        for key in group.keys.iter() {
            let colour = overrides
                .get(*key)
                .copied()
                .unwrap_or_else(|| default_for(key, light).expect("every key has a default"));
            out.push((*key, colour));
        }
    }
    out
}

/// The colour a key has in a theme when nothing is overridden.
pub fn default_for(key: &str, light: bool) -> Option<[u8; 4]> {
    if !is_key(key) {
        return None;
    }
    defaults(light)
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, colour)| *colour)
}

/// True when the key is one the palette and the editor know.
pub fn is_key(key: &str) -> bool {
    GROUPS.iter().any(|group| group.keys.contains(&key))
}

/// The Arabic name the editor shows for a key.
pub fn key_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "bg" => "الخلفية",
        "card" => "البطاقة",
        "card_hi" => "البطاقة المرتفعة",
        "line" => "الحدود",
        "line_soft" => "حدود خفيفة",
        "tint" => "الصبغة",
        "ink" => "النص الأساسي",
        "quiet" => "النص الثانوي",
        "on" => "نص فوق اللون",
        "connected" => "متصل",
        "connecting" => "جارٍ الاتصال",
        "idle" => "خامل",
        "error" => "خطأ",
        "stopped" => "متوقف",
        "accent" => "المميز",
        "accent_soft" => "المميز الخفيف",
        "accent_line" => "خط المميز",
        "disc" => "القرص",
        "disc_halo" => "هالة القرص",
        "shield" => "الدرع",
        _ => return None,
    })
}

/// The colour as he would read it, for the row caption: #RRGGBB, plus the alpha when
/// the colour is see-through.
pub fn hex_label(colour: [u8; 4]) -> String {
    let [r, g, b, a] = colour;
    if a == 0xff {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X} · {:.0}%", a as f32 / 2.55)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn overrides(pairs: &[(&str, [u8; 4])]) -> BTreeMap<String, [u8; 4]> {
        pairs.iter().map(|(key, colour)| ((*key).to_string(), *colour)).collect()
    }

    #[test]
    fn the_groups_hold_every_key_exactly_once() {
        let mut keys: Vec<&str> = GROUPS.iter().flat_map(|group| group.keys.iter().copied()).collect();
        assert_eq!(keys.len(), 20);
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 20, "a key is listed twice");
        keys.sort_unstable();
        for theme in [false, true] {
            let mut defaults_keys: Vec<&str> = defaults(theme).iter().map(|(key, _)| *key).collect();
            defaults_keys.sort_unstable();
            assert_eq!(keys, defaults_keys, "groups and theme defaults disagree");
        }
    }

    #[test]
    fn the_dark_theme_is_the_palette_he_approved() {
        let dark = defaults(false);
        let get = |key: &str| dark.iter().find(|(name, _)| *name == key).unwrap().1;
        assert_eq!(get("bg"), [0x08, 0x0c, 0x17, 0xff]);
        assert_eq!(get("card"), [0x0a, 0x11, 0x21, 0xff]);
        assert_eq!(get("accent"), [0x4c, 0xd4, 0x92, 0xff]);
        assert_eq!(get("ink"), [0xee, 0xee, 0xee, 0xff]);
        assert_eq!(get("quiet"), [0x9a, 0xa4, 0xb2, 0xff]);
        assert_eq!(get("connected"), get("accent"), "connected is the accent green");
    }

    #[test]
    fn light_keeps_every_role_a_different_colour_from_the_page() {
        let light = defaults(true);
        let get = |key: &str| light.iter().find(|(name, _)| *name == key).unwrap().1;
        assert_ne!(get("ink"), get("bg"));
        assert_ne!(get("card"), get("bg"));
        assert_eq!(get("ink"), [0x0e, 0x15, 0x23, 0xff]);
    }

    #[test]
    fn no_override_gives_the_theme_untouched() {
        let resolved = resolve(false, &BTreeMap::new());
        assert_eq!(resolved.len(), 20);
        for (key, colour) in resolved {
            assert_eq!(colour, default_for(key, false).unwrap(), "{key}");
        }
    }

    #[test]
    fn an_override_wins_and_keeps_its_alpha() {
        let picked = [0x11, 0x22, 0x33, 0x40];
        let map = overrides(&[("accent", picked)]);
        let resolved = resolve(false, &map);
        let accent = resolved.iter().find(|(key, _)| *key == "accent").unwrap().1;
        assert_eq!(accent, picked);
        let bg = resolved.iter().find(|(key, _)| *key == "bg").unwrap().1;
        assert_eq!(bg, default_for("bg", false).unwrap(), "other keys stay put");
    }

    #[test]
    fn a_saved_key_the_theme_lost_is_ignored() {
        let map = overrides(&[("retired_key", [1, 2, 3, 4])]);
        assert_eq!(resolve(false, &map).len(), 20);
        assert!(!is_key("retired_key"));
    }

    #[test]
    fn every_key_has_an_arabic_name_and_a_default() {
        for group in GROUPS.iter() {
            assert!(!group.label.is_empty());
            for key in group.keys.iter() {
                let label = key_label(key).unwrap_or_else(|| panic!("{key} has no name"));
                assert!(label.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)), "{key}: {label}");
                assert!(default_for(key, false).is_some(), "{key} has no default");
                assert!(default_for(key, true).is_some(), "{key} has no light default");
            }
        }
        assert!(key_label("retired_key").is_none());
    }

    #[test]
    fn the_hex_label_shows_the_colour_and_the_alpha_when_it_is_see_through() {
        assert_eq!(hex_label([0x4c, 0xd4, 0x92, 0xff]), "#4CD492");
        assert_eq!(hex_label([0x4c, 0xd4, 0x92, 0x1a]), "#4CD492 · 10%");
    }
}
