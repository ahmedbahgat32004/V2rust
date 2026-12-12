//! The split-tunnel rule, end to end: from the string the Apps page writes to
//! the rule the core receives.
//!
//! This is the test the 1.66 brief asks for, and it exists because nine
//! releases shipped a feature that never wrote a rule: the Apps page stored the
//! display name (`.exe` stripped by `apps::name_of_pid`), and
//! `vpn::clean_process_name` drops anything that does not end in `.exe`. Every
//! rule a user made was silently discarded while the log said it took effect.
//!
//! So these tests start where the user's action starts, at a row of the Apps
//! page, and end at the JSON the core is given.

use v2rayrust::dns::Resolver;
use v2rayrust::link::Server;
use v2rayrust::store::{SplitMode, SplitRule};
use v2rayrust::vpn::{self, RouteOpts};

fn server() -> Server {
    Server {
        name: "s".to_string(),
        protocol: "vless".to_string(),
        address: "1.2.3.4".to_string(),
        port: 443,
        uuid: "11111111-2222-3333-4444-555555555555".to_string(),
        security: "tls".to_string(),
        ..Default::default()
    }
}

fn config_with(split: Vec<SplitRule>) -> serde_json::Value {
    let opts = RouteOpts {
        split,
        bypass_lan: true,
        ads: None,
    };
    vpn::build_config_opts(
        &server(),
        &Resolver::Automatic,
        false,
        false,
        &opts,
        &v2rayrust::dns::DnsOpts::default(),
    )
    .expect("the config builds")
}

/// Every rule in the config that names a program, in order.
fn process_rules(cfg: &serde_json::Value) -> Vec<serde_json::Value> {
    cfg["route"]["rules"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|r| r.get("process_name").is_some())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The defect itself, kept as a regression marker: the label the Apps page
/// used to store has no `.exe`, so the config gets nothing. The write site no
/// longer stores a label (see below), and the load-time upgrade in `store`
/// turns an old one into a file name, so this shape must never reach the
/// config again.
#[test]
fn a_bare_label_is_not_a_rule() {
    let cfg = config_with(vec![SplitRule {
        exe: "chrome".to_string(),
        mode: SplitMode::Direct,
    }]);
    assert_eq!(
        process_rules(&cfg).len(),
        0,
        "a label without .exe must not be written as a rule: it would silently never match"
    );
}

/// (a) A row of the Apps page, exactly as it is seen there: the display name
/// and the image path the page already holds for the icon. The rule has to
/// reach the config.
#[test]
fn split_rule_from_the_apps_page_reaches_the_config() {
    let path = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let exe = v2rayrust::vpn::split_exe_for("chrome", Some(path)).expect("a row with a path is offerable");
    assert_eq!(exe, "chrome.exe", "the rule carries the file name, not the label");

    let cfg = config_with(vec![SplitRule {
        exe: exe.clone(),
        mode: SplitMode::Direct,
    }]);
    let rules = process_rules(&cfg);
    assert_eq!(rules.len(), 1, "the rule the user made is not in the config: {cfg:#}");
    assert_eq!(rules[0]["process_name"][0], "chrome.exe");
    assert_eq!(rules[0]["outbound"], "direct");
}

/// A block rule, the one that has to be able to reject rather than drop.
#[test]
fn a_block_rule_from_the_apps_page_reaches_the_config_as_a_reject() {
    let exe = v2rayrust::vpn::split_exe_for("vlc", Some(r"D:\apps\vlc.exe")).expect("offerable");
    let cfg = config_with(vec![SplitRule {
        exe,
        mode: SplitMode::Block,
    }]);
    let rules = process_rules(&cfg);
    assert_eq!(rules.len(), 1, "{cfg:#}");
    assert_eq!(rules[0]["action"], "reject");
    assert_eq!(rules[0]["method"], "default");
    assert_eq!(rules[0]["no_drop"], true);
}

/// (b) A row with no executable behind it is never a rule. `Other` and the
/// residual pid row are labels, not programs, and offering them would write a
/// rule the core cannot match.
#[test]
fn a_row_with_no_executable_is_never_offerable() {
    for (name, path) in [
        ("Other", None),
        ("Unknown program (pid 1)", None),
        ("Other", Some("")),
    ] {
        assert_eq!(
            v2rayrust::vpn::split_exe_for(name, path),
            None,
            "{name} must not become a rule"
        );
    }
}

/// The file name is taken from the path, and a path that is not an executable
/// is not a program either.
#[test]
fn the_file_name_comes_from_the_path_and_must_look_like_a_program() {
    assert_eq!(
        v2rayrust::vpn::split_exe_for("anything", Some(r"C:\Windows\System32\svchost.exe")),
        Some("svchost.exe".to_string())
    );
    // a display name with .exe already on it stays one
    assert_eq!(
        v2rayrust::vpn::split_exe_for("chrome.exe", Some(r"C:\x\chrome.exe")),
        Some("chrome.exe".to_string())
    );
    // not a program file
    assert_eq!(v2rayrust::vpn::split_exe_for("notes", Some(r"C:\x\notes.txt")), None);
    assert_eq!(v2rayrust::vpn::split_exe_for("odd", Some(r"C:\x\")), None);
}

/// Nothing a rule can hold may be a path: the core matches a file name, and a
/// path in `process_name` is a rule that silently never matches.
#[test]
fn no_rule_ever_carries_a_path() {
    let exe = v2rayrust::vpn::split_exe_for("chrome", Some(r"C:\a\b\chrome.exe")).unwrap();
    assert!(!exe.contains('\\') && !exe.contains('/'), "{exe}");
}

// ---------------------------------------------------------------------------
// The Arabic guard, as three rules that can fail for a reason.
//
// It replaces `no_source_file_contains_arabic_codepoints`, which was written
// when the bundled fonts carried no Arabic glyph and the label was "no Arabic
// anywhere". Both halves of that premise are false now: the font carries the
// block and the window is Arabic. A guard that is red gets read as noise within
// a week, and then every guard after it is read the same way.
//
// All three run off Windows, on the sources, because the window cannot be drawn
// here.
// ---------------------------------------------------------------------------

/// Every Arabic string the window can draw is drawable by the bundled font.
///
/// This is the rule that actually matters: a string the font cannot draw is
/// boxes on his screen. The shaper turns base letters into presentation forms,
/// so both the code points in the source and the code points the shaper emits
/// are checked, not just the former.
#[test]
fn every_arabic_string_in_the_window_is_drawable() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut wanted: Vec<char> = Vec::new();
    for f in ["src/lang.rs", "src/arabic.rs"] {
        let text = std::fs::read_to_string(root.join(f)).expect("a source file");
        let shipped = match text.find("#[cfg(test)]") {
            Some(i) => &text[..i],
            None => &text[..],
        };
        for lit in string_literals(shipped) {
            if !lit.chars().any(is_arabic) {
                continue;
            }
            for c in v2rayrust::arabic::shape(&lit).chars() {
                // Latin inside an Arabic sentence is drawn by the Latin font;
                // this font is only asked for the Arabic block
                if is_arabic(c) {
                    wanted.push(c);
                }
            }
            for c in lit.chars() {
                if is_arabic(c) {
                    wanted.push(c);
                }
            }
        }
    }
    wanted.sort_unstable();
    wanted.dedup();
    assert!(
        wanted.len() > 100,
        "only {} Arabic code points found: the scan is not reading the table",
        wanted.len()
    );

    let font = std::fs::read(root.join("assets/arabic.ttf")).expect("the bundled font");
    let cmap = Cmap::parse(&font);
    let missing: Vec<String> = wanted
        .iter()
        .filter(|c| !cmap.covers(**c))
        .map(|c| format!("U+{:04X}", *c as u32))
        .collect();
    assert!(
        missing.is_empty(),
        "the font cannot draw {} of the {} code points the window uses: {missing:?}",
        missing.len(),
        wanted.len()
    );
}

/// No label is written in place.
///
/// A scan, not a proof: it looks for the string literal that is the direct
/// argument of the calls that draw words, and it cannot see a string built at
/// run time. A hit is either wired through `tr`/`t` or added to the checked-in
/// allowlist with a one-line reason.
#[test]
fn no_label_is_written_in_place() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let allow = allowlist(&root.join("tests").join("allowlist").join("untranslated.txt"));
    let mut offenders = Vec::new();
    for f in ui_files(root) {
        let text = std::fs::read_to_string(&f).expect("a ui source file");
        for (line, lit) in label_literals(&text) {
            if !lit.contains(' ') {
                continue;
            }
            if allow.iter().any(|a| a == &lit) {
                continue;
            }
            let name = f.file_name().and_then(|x| x.to_str()).unwrap_or("?");
            offenders.push(format!("{name}:{line} {lit:?}"));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} label(s) written in place, so they stay English in an Arabic window. \
         Wire each one through tr, or add it to tests/allowlist/untranslated.txt \
         with a reason: {offenders:#?}",
        offenders.len()
    );
}

/// A missing translation is a number, not a silence.
///
/// `tr` falls back to the English it was asked for and counts the miss. Every
/// page's own strings are checked against the table, so a page cannot ship with
/// a row nobody translated. This is the page's string list and not a real draw:
/// the window cannot be drawn off Windows, and the report says which pages are
/// covered by a list.
#[test]
fn a_missing_translation_is_a_number_not_a_silence() {
    use v2rayrust::lang::{self, Lang};

    lang::set(Lang::Arabic);
    lang::reset_missing();
    assert_eq!(lang::missing(), 0, "the counter does not start at zero");
    assert_eq!(
        lang::tr("a sentence nobody translated"),
        "a sentence nobody translated",
        "a missing translation must fall back to the English, not to a blank"
    );
    assert_eq!(lang::missing(), 1, "the fallback was not counted");
    assert!(lang::table_has("New look"));
    assert!(!lang::table_has("a sentence nobody translated"));
    lang::reset_missing();
    assert_eq!(lang::missing(), 0, "the reset does not reset");

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let ALLOWED = allowlist(&root.join("tests").join("allowlist").join("untranslated.txt"));
    let mut gone: Vec<String> = Vec::new();
    for (page, file) in PAGES {
        let text = std::fs::read_to_string(root.join("src").join("ui").join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let mut all = label_literals(&text);
        all.extend(wired_literals(&text));
        all.sort();
        for (line, lit) in all {
            // an allowlisted label stays English by decision, and the allowlist
            // carries the reason
            if ALLOWED.iter().any(|a| a == &lit) {
                continue;
            }
            // a glyph constant is not a word: `"\u{26a0}"` is a warning sign
            if !lit.chars().any(|c| c.is_alphabetic()) || is_glyph(&lit) {
                continue;
            }
            if !lang::table_has(&lit) {
                gone.push(format!("{page} {file}:{line} {lit:?}"));
            }
        }
    }
    assert!(
        gone.is_empty(),
        "{} string(s) a page draws have no entry in lang::TABLE: {gone:#?}",
        gone.len()
    );
    lang::set(Lang::English);
}

/// The six pages this release ships, and the file each one draws in. The
/// release gate is `wired_pages().len() == 6`, not "mostly done".
pub const PAGES: &[(&str, &str)] = &[
    ("settings", "settings.rs"),
    ("home", "home.rs"),
    ("apps", "apps.rs"),
    ("traffic", "traffic.rs"),
    ("log", "log.rs"),
    ("dialogs", "dialogs.rs"),
];

fn ui_files(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("src").join("ui")).expect("src/ui").flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn allowlist(p: &std::path::Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(p) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split("  |  ").next().map(|s| s.trim().to_string()))
        .collect()
}

/// The string literals that are the direct argument of a call that draws words.
/// A literal wrapped in `tr(...)`/`t(...)` is not one of these: the character
/// after the `(` is not a quote.
fn label_literals(text: &str) -> Vec<(usize, String)> {
    const CALLS: &[&str] = &[
        "label(",
        "Button::new(",
        "RichText::new(",
        "hint_text(",
        "on_hover_text(",
    ];
    let b: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    while i < b.len() {
        if b[i] == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        let mut hit = None;
        for c in CALLS {
            let cc: Vec<char> = c.chars().collect();
            if i + cc.len() <= b.len() && b[i..i + cc.len()] == cc[..] {
                hit = Some(cc.len());
                break;
            }
        }
        if let Some(n) = hit {
            // the literal must be the first thing after the paren
            let mut j = i + n;
            while j < b.len() && (b[j] == ' ' || b[j] == '\t') {
                j += 1;
            }
            if j < b.len() && b[j] == '"' {
                let start_line = line;
                let mut s = String::new();
                j += 1;
                while j < b.len() && b[j] != '"' {
                    if b[j] == '\\' && j + 1 < b.len() {
                        s.push(b[j]);
                        j += 1;
                    }
                    s.push(b[j]);
                    j += 1;
                }
                out.push((start_line, s));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The literals that are already inside a `t(...)`/`tr(...)` call. They are
/// wired, and rule 2 is happy with them, but they still have to be translated:
/// a wired string with no entry draws in English and counts a miss.
fn wired_literals(text: &str) -> Vec<(usize, String)> {
    let b: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    while i < b.len() {
        if b[i] == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        let opens = b[i] == 't' && i + 1 < b.len() && b[i + 1] == '(';
        let opens_tr = b[i] == 't' && text[i..].starts_with("tr(");
        if opens || opens_tr {
            let mut j = i + if opens_tr { 3 } else { 2 };
            while j < b.len() && (b[j] == ' ' || b[j] == '\t') {
                j += 1;
            }
            if j < b.len() && b[j] == '"' {
                let start = line;
                let mut s = String::new();
                j += 1;
                while j < b.len() && b[j] != '"' {
                    if b[j] == '\\' && j + 1 < b.len() {
                        s.push(b[j]);
                        j += 1;
                    }
                    s.push(b[j]);
                    j += 1;
                }
                out.push((start, s));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Every string literal in a source text, escapes kept as written.
fn string_literals(text: &str) -> Vec<String> {
    let b: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '/' && i + 1 < b.len() && b[i + 1] == '/' {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == '"' {
            let mut s = String::new();
            i += 1;
            while i < b.len() && b[i] != '"' {
                if b[i] == '\\' && i + 1 < b.len() {
                    s.push(b[i]);
                    i += 1;
                }
                s.push(b[i]);
                i += 1;
            }
            out.push(s);
        }
        i += 1;
    }
    out
}

/// A literal that is nothing but one escaped code point, which is a glyph and
/// not a word the table could translate.
fn is_glyph(s: &str) -> bool {
    let r = s.strip_prefix("\\u{").and_then(|x| x.strip_suffix('}'));
    match r {
        Some(hex) => !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()),
        None => false,
    }
}

fn is_arabic(c: char) -> bool {
    let c = c as u32;
    (0x0600..=0x06FF).contains(&c)
        || (0x0750..=0x077F).contains(&c)
        || (0xFE70..=0xFEFF).contains(&c)
}

/// Just enough of a TrueType `cmap` to ask "does the font have this code point".
/// Format 4 and format 12, which is what a font with an Arabic block carries.
struct Cmap {
    ranges: Vec<(u32, u32)>,
}

impl Cmap {
    fn parse(b: &[u8]) -> Cmap {
        let u16at = |o: usize| u16::from_be_bytes([b[o], b[o + 1]]) as usize;
        let u32at = |o: usize| {
            u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize
        };
        let tables = u16at(4);
        let mut cmap_off = 0;
        for i in 0..tables {
            let rec = 12 + i * 16;
            if &b[rec..rec + 4] == b"cmap" {
                cmap_off = u32at(rec + 8);
            }
        }
        assert!(cmap_off > 0, "the font has no cmap");
        let subs = u16at(cmap_off + 2);
        let mut best: Option<(usize, usize)> = None;
        for i in 0..subs {
            let rec = cmap_off + 4 + i * 8;
            let (plat, enc) = (u16at(rec), u16at(rec + 2));
            let off = cmap_off + u32at(rec + 4);
            let fmt = u16at(off);
            let score = match (plat, enc, fmt) {
                (3, 10, _) => 4,
                (3, 1, 4) => 3,
                (0, _, 12) => 2,
                (0, _, 4) => 1,
                _ => 0,
            };
            if score > 0 && best.map(|(s, _)| score > s).unwrap_or(true) {
                best = Some((score, off));
            }
        }
        let (_, off) = best.expect("no unicode cmap subtable");
        let mut ranges = Vec::new();
        match u16at(off) {
            4 => {
                let segs = u16at(off + 6) / 2;
                let ends = off + 14;
                let starts = ends + segs * 2 + 2;
                for s in 0..segs {
                    let e = u16at(ends + s * 2) as u32;
                    let st = u16at(starts + s * 2) as u32;
                    if st <= e {
                        ranges.push((st, e));
                    }
                }
            }
            12 => {
                let groups = u32at(off + 12);
                for g in 0..groups {
                    let o = off + 16 + g * 12;
                    ranges.push((u32at(o) as u32, u32at(o + 4) as u32));
                }
            }
            f => panic!("cmap format {f} is not read here"),
        }
        Cmap { ranges }
    }

    fn covers(&self, c: char) -> bool {
        let c = c as u32;
        self.ranges.iter().any(|(a, b)| *a <= c && c <= *b)
    }
}

/// And the strings the subscription panel produces are ASCII, which is what the
/// window actually draws.
#[test]
fn the_subscription_lines_are_ascii() {
    let p = v2rayrust::subprofile::Profile {
        userinfo: true,
        total: 100 * 1024 * 1024 * 1024,
        upload: 10 * 1024 * 1024 * 1024,
        download: 20 * 1024 * 1024 * 1024,
        expire: 1_767_225_600,
        ..Default::default()
    };
    let s = v2rayrust::subprofile::quota_summary(&p);
    assert!(s.is_ascii(), "not ASCII: {s}");
    assert!(s.contains("left"), "{s}");
    let d = v2rayrust::subprofile::day_month(p.expire).expect("a date");
    assert!(d.is_ascii(), "not ASCII: {d}");
}

/// The other half of the same defect, from the row's side. 1.66 made the page
/// write `chrome.exe`, but the row still compared the stored rule with the
/// display name (`chrome`), so a rule that really was in the config showed as
/// "no rule" and could not be undone. The row now reads the rule by the value
/// the rule holds.
#[test]
fn the_row_reads_the_rule_the_page_wrote() {
    let path = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let exe = v2rayrust::vpn::split_exe_for("chrome", Some(path)).expect("a row with a path is offerable");
    let rules = vec![SplitRule {
        exe: exe.clone(),
        mode: SplitMode::Direct,
    }];
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some(&exe)),
        Some(SplitMode::Direct),
        "the row must show the rule that is on disk, or it can never be undone"
    );
    // the old comparison, kept as the regression marker: the display name is
    // not the key, and asking with it finds nothing
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("chrome")),
        Some(SplitMode::Proxy),
        "a display name is not the value the rule holds"
    );
}

/// And the way back: pressing "Proxy" on a row that has a rule removes the
/// record, so the config carries nothing and the row agrees with it.
#[test]
fn setting_a_row_back_to_proxy_removes_the_record() {
    let exe = v2rayrust::vpn::split_exe_for("chrome", Some(r"C:\x\chrome.exe")).expect("offerable");
    let mut rules = vec![SplitRule {
        exe: exe.clone(),
        mode: SplitMode::Block,
    }];
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some(&exe)),
        Some(SplitMode::Block)
    );
    v2rayrust::vpn::set_split_rule(&mut rules, &exe, SplitMode::Proxy);
    assert!(
        rules.is_empty(),
        "a row set back to Proxy must not leave a record behind: {rules:?}"
    );
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some(&exe)),
        Some(SplitMode::Proxy)
    );
    assert_eq!(
        process_rules(&config_with(rules)).len(),
        0,
        "and nothing of it reaches the config"
    );
    // a second choice updates the record instead of adding a duplicate
    let mut rules = Vec::new();
    v2rayrust::vpn::set_split_rule(&mut rules, &exe, SplitMode::Direct);
    v2rayrust::vpn::set_split_rule(&mut rules, &exe, SplitMode::Block);
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_eq!(rules[0].mode, SplitMode::Block);
}

/// A row with no executable behind it has no state to show and no rule to
/// write: `None`, and the page says so on the row.
#[test]
fn a_row_with_no_executable_reports_no_state() {
    let rules = vec![SplitRule {
        exe: "chrome.exe".to_string(),
        mode: SplitMode::Direct,
    }];
    for (name, path) in [
        ("Other", None),
        ("Unknown program (pid 1)", None),
        ("Other", Some("")),
    ] {
        let offerable = v2rayrust::vpn::split_exe_for(name, path);
        assert_eq!(offerable, None, "{name} is a label, not a program");
        assert_eq!(
            v2rayrust::vpn::split_row_state(&rules, offerable.as_deref()),
            None,
            "{name} has no row state"
        );
    }
}
