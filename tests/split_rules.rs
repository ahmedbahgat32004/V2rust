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
        bind_interface: String::new(),
        allow_warp: false,
        stack: v2rayrust::vpn::TunStack::Gvisor,
        split,
        bypass_lan: true,
        ads: None,
        dial_timeout_secs: 0,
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
    let mut counts = Vec::new();
    for f in ui_files(root) {
        let text = std::fs::read_to_string(&f).expect("a ui source file");
        // the path under src, not the bare file name: two modules are called
        // settings.rs now, and a failure has to say which one
        let name = f
            .strip_prefix(root.join("src"))
            .ok()
            .and_then(|x| x.to_str())
            .unwrap_or("?");
        let mut n = 0;
        for d in drawn_strings(&text) {
            if d.wired || !d.lit.contains(' ') {
                continue;
            }
            // a string of nothing but holes and punctuation is not a label
            if !d.lit.chars().any(|c| c.is_alphabetic()) || is_glyph(&d.lit) {
                continue;
            }
            if allow.iter().any(|a| a == &d.lit) {
                continue;
            }
            n += 1;
            offenders.push(format!("{name}:{} [{}] {:?}", d.line, d.site, d.lit));
        }
        counts.push(format!("{name} {n}"));
    }
    println!("unwired drawn strings, per file: {}", counts.join(", "));
    assert!(
        offenders.is_empty(),
        "{} label(s) written in place, so they stay English in an Arabic window. \
         Wire each one through tr/trf, or add it to tests/allowlist/untranslated.txt \
         with a reason: {offenders:#?}",
        offenders.len()
    );
}

/// The scan can see what it is judging.
///
/// This is the guard on the guard. The rule above went green for a release
/// while the window was drawing long English paragraphs, because the scan
/// stopped at the end of the line and because it never looked at
/// `painter().text`. A scan that goes blind again has to fail here first.
#[test]
fn the_scan_sees_a_painter_string_a_format_and_a_wrapped_line() {
    let text = r##"
        ui.painter().text(pos, anchor, "drawn by the painter", font, col);
        let n = 2;
        ui.label(format!("{n} servers", n = n));
        ui.label(
            RichText::new(
                "a literal on its own line",
            ),
        );
        ui.label(tr("already wired"));
        ui.label(format!(tr("{} of {} used"), a, b));
    "##;
    let got = drawn_strings(text);
    for want in [
        "drawn by the painter",
        "{n} servers",
        "a literal on its own line",
        "already wired",
        "{} of {} used",
    ] {
        assert!(
            got.iter().any(|d| d.lit == want),
            "the scan cannot see {want:?}, so a page can be judged by a rule that \
             does not read it: {:?}",
            got.iter().map(|d| &d.lit).collect::<Vec<_>>()
        );
    }
    let wired = |want: &str| got.iter().find(|d| d.lit == want).map(|d| d.wired);
    assert_eq!(wired("already wired"), Some(true), "tr(...) is wired");
    assert_eq!(wired("{} of {} used"), Some(true), "trf(...) is wired");
    assert_eq!(wired("drawn by the painter"), Some(false), "a painter string is not");
    assert_eq!(wired("{n} servers"), Some(false), "a format! template is not");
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
    let allowed = allowlist(&root.join("tests").join("allowlist").join("untranslated.txt"));
    let mut gone: Vec<String> = Vec::new();
    let mut counts: Vec<String> = Vec::new();
    for (page, file) in PAGES {
        let text = std::fs::read_to_string(root.join("src").join("ui").join(file))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let mut n = 0;
        for d in drawn_strings(&text) {
            // an allowlisted label stays English by decision, and the allowlist
            // carries the reason
            if allowed.iter().any(|a| a == &d.lit) {
                continue;
            }
            // a glyph constant is not a word: `"\u{26a0}"` is a warning sign
            if !d.lit.chars().any(|c| c.is_alphabetic()) || is_glyph(&d.lit) {
                continue;
            }
            if !lang::table_has(&d.lit) {
                n += 1;
                gone.push(format!("{page} {file}:{} [{}] {:?}", d.line, d.site, d.lit));
            }
        }
        counts.push(format!("{page} {n}"));
    }
    println!("drawn strings with no table entry, per page: {}", counts.join(", "));
    assert!(
        gone.is_empty(),
        "{} string(s) a page draws have no entry in lang::TABLE: {gone:#?}",
        gone.len()
    );
    lang::set(Lang::English);
}

/// A character a text field can show is in a font the field carries.
///
/// A field draws in the monospace family, and one of them has an Arabic hint
/// ("https://… the address of a rule set (.srs)"). A family without an Arabic
/// font draws that hint as a row of empty boxes, which is exactly what the owner
/// saw on his screen. The font-coverage rule above only asks about the Arabic
/// block in the Arabic font; this asks the question a field asks, of the whole
/// chain the window installs.
#[test]
fn a_character_a_text_field_can_show_is_in_a_font_the_field_carries() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mono = Cmap::parse(&std::fs::read(root.join("assets/mono.ttf")).expect("mono.ttf"));
    let arabic = Cmap::parse(&std::fs::read(root.join("assets/arabic.ttf")).expect("arabic.ttf"));
    // the chain the window actually installs, asked of the library that builds
    // it rather than of a line of source: the fonts moved into `fonts`, and a
    // grep for a line of code proves nothing about what the window draws with
    let defs = v2rayrust::fonts::definitions(v2rayrust::fonts::BUNDLED.id);
    let chain = &defs.families[&egui::FontFamily::Monospace];
    assert!(
        chain.iter().any(|f| f == "arabic"),
        "the monospace family has no Arabic font in it, so an Arabic hint in a field is a row of boxes: {chain:?}"
    );
    assert!(
        chain.last().map(String::as_str) == Some("arabic"),
        "the Arabic font must be the last in the monospace chain: {chain:?}"
    );
    let text = std::fs::read_to_string(root.join("src/lang.rs")).expect("lang.rs");
    let shipped = match text.find("#[cfg(test)]") {
        Some(i) => &text[..i],
        None => &text[..],
    };
    let mut missing: Vec<String> = Vec::new();
    for lit in string_literals(shipped) {
        for c in lit.chars() {
            if c.is_whitespace() {
                continue;
            }
            if mono.covers(c) || arabic.covers(c) {
                continue;
            }
            missing.push(format!("U+{:04X}", c as u32));
        }
    }
    missing.sort_unstable();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} character(s) a text field can show are in no font the window carries: {missing:?}",
        missing.len()
    );
}

/// A save on the drawing thread, inside a drag, is the stall the deferred path
/// exists for: it serialises the state, re-seals every credential and writes
/// the file, once per frame of the drag. `set_colour` runs on every changed()
/// frame of the colour picker, so it must set `save_due` and never call save.
#[test]
fn the_colour_picker_does_not_save_on_every_frame_of_a_drag() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // the checkout on the Windows runner has CRLF line endings, and a body
    // searched for "\n    }\n" would never find its end there
    let text = std::fs::read_to_string(root.join("src").join("ui").join("mod.rs"))
        .expect("the window's own file")
        .replace("\r\n", "\n");
    let start = text
        .find("pub(crate) fn set_colour(")
        .expect("set_colour is in the window");
    let body = &text[start..];
    // the function ends at the first "\n    }\n" after its opening brace
    let end = body.find("\n    }\n").expect("set_colour has an end");
    let body = &body[..end];
    assert!(
        !body.contains("self.save()"),
        "set_colour saves the state file; it runs on every frame of a drag and must set save_due instead"
    );
    assert!(
        body.contains("save_due"),
        "set_colour no longer defers its save, so a drag frame either writes or loses the change"
    );
}

/// Whether a file really calls the window's table.
///
/// The first version of the gate below asked `text.contains("tr(")`, and that
/// substring is inside `as_str(`. It passed on a module with zero translation
/// calls: link.rs measured 43 hits and none of them was a call, 41 of them were
/// `self.protocol.as_str()`. A gate that reads a field access as a translation
/// is worse than no gate, because it says the work is done.
///
/// A call is one of the table's own entry points with no identifier character in
/// front of it, so `as_str(` and `my_tr(` are not calls and `lang::tr(` is.
fn calls_the_table(text: &str) -> bool {
    const CALLS: [&str; 5] = ["tr(", "trf(", "tr_any(", "tr_any_shaped(", "ar("];
    for call in CALLS {
        let mut from = 0;
        while let Some(i) = text[from..].find(call) {
            let at = from + i;
            let wired = !matches!(
                text[..at].chars().next_back(),
                Some(c) if c.is_alphanumeric() || c == '_'
            );
            if wired {
                return true;
            }
            from = at + call.len();
        }
    }
    false
}

/// Every literal in a ui file is a decision.
///
/// Every module that puts a sentence in front of him has to be able to say it in
/// his language.
///
/// The judge's finding, made structural: eleven modules carried every failure
/// sentence this app can produce - the core's, the resolver's, the kill switch's,
/// autostart's - and not one of them called tr(). An Arabic window turned English at
/// exactly the moment something went wrong, which is when a sentence matters most.
/// The scan is on the file rather than on the strings: a module that never calls
/// the table is a module whose sentences are English by construction.
///
/// The list below is what is left, measured rather than remembered: it started at
/// eleven, five are wired, and the six names here are the work still owed. The
/// assertion is on the measured list, so it fails both ways - a module that goes
/// mute again, and a module that gets wired without being taken off the list.
#[test]
fn every_module_that_speaks_to_him_can_speak_arabic() {
    const SENTENCE_MODULES: &[(&str, &str)] = &[
        ("src/diag.rs", "the diagnostics sentences"),
        ("src/link.rs", "what a link says when it cannot be read"),
        ("src/sub.rs", "what a subscription says when it cannot be read"),
        ("src/dns.rs", "the resolver's failures"),
        ("src/vpn.rs", "the tunnel's failures"),
        ("src/coresrc.rs", "the sentences about the core in this folder"),
        ("src/killswitch.rs", "arming and refusing the switch"),
        ("src/autostart.rs", "start with Windows"),
        ("src/locked.rs", "a locked server"),
        ("src/netfix.rs", "the network fix"),
        ("src/editor.rs", "the config editor"),
    ];
    // What is still English, module by module, as measured today. The target is
    // an empty list: every name here is a module that speaks to him and cannot
    // say it in his language.
    const STILL_ENGLISH: &[&str] = &[];
    let mut mute: Vec<String> = Vec::new();
    for (path, why) in SENTENCE_MODULES {
        let full = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let s = std::fs::read_to_string(&full).unwrap_or_default();
        if !calls_the_table(&s) {
            mute.push(format!("{path} ({why})"));
        }
    }
    let measured: Vec<&str> = mute
        .iter()
        .map(|m| m.split(' ').next().unwrap_or(m.as_str()))
        .collect();
    println!(
        "{} of {} sentence modules still speak English: {:?}",
        measured.len(),
        SENTENCE_MODULES.len(),
        measured
    );
    assert_eq!(
        measured, STILL_ENGLISH,
        "every module that puts a sentence in front of him has to call the table. This list is \
         the target - empty - so any name here is a module that speaks to him and cannot say it \
         in his language. Measured now: {mute:#?}"
    );
}

/// The gate above, tested against the defect it shipped with: a file whose only
/// `tr(` is inside `as_str(` has not been wired.
#[test]
fn the_wiring_gate_is_not_fooled_by_as_str() {
    assert!(
        !calls_the_table("let host = self.address.as_str();"),
        "as_str( is a field access, not a translation"
    );
    assert!(
        !calls_the_table("let s = format!(\"{}\", value.as_str());"),
        "a format! over an as_str is still English"
    );
    assert!(!calls_the_table("let x = my_tr(y);"), "a name that ends in tr is not a call");
    assert!(calls_the_table("crate::lang::tr(\"Connected\")"));
    assert!(calls_the_table("crate::lang::trf(\"{} used\", &[&n])"));
    assert!(calls_the_table("crate::lang::tr_any(label)"));
    assert!(calls_the_table("crate::lang::ar(\"Connected\")"));
}

/// The rules above count the strings a call draws, and that was not enough: a
/// page drew a list of English words that reached the screen through a variable
/// and an `if`, and the scan never saw one of them. This turns the rule round.
/// Any string literal in `src/ui/**` with a letter in it is red unless it is a
/// key in `lang::TABLE` or it is in the allowlist with a reason. A new literal
/// is red until somebody deals with it, whatever path it takes to the screen -
/// which is the property the old scan could not have.
#[test]
fn every_literal_in_a_ui_file_is_a_decision() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let allow = allowlist(&root.join("tests").join("allowlist").join("untranslated.txt"));
    let mut red: Vec<String> = Vec::new();
    let mut counts: Vec<String> = Vec::new();
    for f in ui_files(root)
        .into_iter()
        .chain(design_files(root))
        .chain(drawn_text_files(root))
    {
        let raw = std::fs::read_to_string(&f).expect("a ui source file");
        let text = without_tests(&raw);
        let name = f.file_name().and_then(|x| x.to_str()).unwrap_or("?");
        let mut n = 0;
        for lit in string_literals(&text) {
            if !lit.chars().any(|c| c.is_alphabetic()) || is_glyph(&lit) {
                continue;
            }
            if v2rayrust::lang::table_has(&lit) || v2rayrust::lang::table_has(&unescaped(&lit)) {
                continue;
            }
            if allow.iter().any(|a| a == &lit) {
                continue;
            }
            n += 1;
            red.push(format!("{name} {lit:?}"));
        }
        counts.push(format!("{name} {n}"));
    }
    println!(
        "literals with no table entry and no reason, per file: {}",
        counts.join(", ")
    );
    assert!(
        red.is_empty(),
        "{} literal(s) in a ui file are neither a key in lang::TABLE nor in \
         tests/allowlist/untranslated.txt with a reason: {red:#?}",
        red.len()
    );
}

/// The size setting is only as good as its weakest call site: one size that does
/// not go through `px` is one label that stays small when the window is told to
/// grow, and on a page of hand-drawn rows a single unscaled size is the row that
/// no longer fits.
///
/// This scans every place `src/ui` produces a text size - `RichText::size`, and
/// the three `FontId` constructors - and requires the first argument to be
/// `px(...)`. A scan, not a proof: a size computed somewhere else and passed in
/// cannot be seen here, which is why the numbers that matter are the ones the
/// pages write down.
#[test]
fn every_text_size_goes_through_the_scale() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    const SITES: [&str; 4] = [
        ".size(",
        "FontId::new(",
        "FontId::proportional(",
        "FontId::monospace(",
    ];
    let mut red: Vec<String> = Vec::new();
    let mut seen = 0usize;
    for f in ui_files(root) {
        let text = std::fs::read_to_string(&f).expect("a ui source file");
        let name = f.file_name().and_then(|x| x.to_str()).unwrap_or("?");
        for site in SITES {
            let mut from = 0;
            while let Some(i) = text[from..].find(site) {
                let at = from + i;
                from = at + site.len();
                let ls = text[..at].rfind('\n').map(|x| x + 1).unwrap_or(0);
                let le = text[at..].find('\n').map(|x| at + x).unwrap_or(text.len());
                let line = &text[ls..le];
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                if line.matches('"').count() % 2 == 1 {
                    continue;
                }
                let head: String = text[at + site.len()..]
                    .chars()
                    .skip_while(|c| c.is_whitespace())
                    .take(3)
                    .collect();
                if head.starts_with(')') {
                    continue;
                }
                seen += 1;
                if !head.starts_with("px(") {
                    let n = text[..at].matches('\n').count() + 1;
                    red.push(format!("{name}:{n} {site}{head}"));
                }
            }
        }
    }
    assert!(
        seen > 100,
        "only {seen} text sizes found: the scan is not reading the pages"
    );
    assert!(
        red.is_empty(),
        "{} text size(s) do not go through fonts::px, so the size setting will \
         not move them: {red:#?}",
        red.len()
    );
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

/// The files whose literals reach the screen without passing a page: the
/// status sentences live here, one directory over from `src/ui`, and they were
/// the reason the literal scan missed ten English sentences the window draws
/// on its main card.
fn design_files(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("src").join("design")).expect("src/design").flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// A file's text with its test modules cut out, and only those.
///
/// A test asserts the English a sentence is written with, so its literals are
/// not words the window draws; the scan is about what can reach the screen.
/// Cutting at the first `#[cfg(test)]` was wrong: four design files carry a
/// test module in the middle and production code after it, and a scan that
/// stops there is a scan that cannot see the half it skipped. So the module is
/// matched by its braces, counting them outside string literals.
fn without_tests(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let Some(b) = after.find('{') else { return out };
        let bytes = after.as_bytes();
        let mut k = b;
        let mut depth = 0i32;
        let mut end = None;
        while k < bytes.len() {
            match bytes[k] {
                b'"' => {
                    // a plain string: escapes count, the closing quote ends it
                    k += 1;
                    while k < bytes.len() {
                        if bytes[k] == b'\\' {
                            k += 2;
                            continue;
                        }
                        if bytes[k] == b'"' {
                            break;
                        }
                        k += 1;
                    }
                }
                b'r' if k + 1 < bytes.len() && (bytes[k + 1] == b'"' || bytes[k + 1] == b'#') => {
                    // a raw string, r"..." or r#"..."#: a backslash is a backslash
                    let mut j = k + 1;
                    let mut hashes = 0;
                    while j < bytes.len() && bytes[j] == b'#' {
                        hashes += 1;
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'"' {
                        j += 1;
                        let mut closed = false;
                        while j < bytes.len() {
                            if bytes[j] == b'"' {
                                let mut m = j + 1;
                                let mut seen = 0;
                                while m < bytes.len() && bytes[m] == b'#' && seen < hashes {
                                    seen += 1;
                                    m += 1;
                                }
                                if seen == hashes {
                                    k = m;
                                    closed = true;
                                    break;
                                }
                            }
                            j += 1;
                        }
                        if !closed {
                            return out;
                        }
                        continue;
                    }
                }
                b'{' => {
                    depth += 1;
                    k += 1;
                    continue;
                }
                b'}' => {
                    depth -= 1;
                    k += 1;
                    if depth == 0 {
                        end = Some(k);
                        break;
                    }
                    continue;
                }
                _ => {}
            }
            k += 1;
        }
        match end {
            Some(e) => rest = &after[e..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Drawn strings that are data, not words: a fallback notice's key=value dump
/// and the count of lines above it. Both are read as a diagnostic, and neither
/// is a sentence anybody is being asked to read in their own language. Listed
/// here with the reason rather than exempted by a rule, because a rule that
/// exempts them would exempt the next sentence too.
const DATA_NOT_WORDS: &[&str] = &[
    "{at}  server={server}  opened={opened}  asked={asked}  timeouts={timeouts}",
    "{} line(s), newest {}:\\n{}\\n",
    // the letter inside the information dot: a glyph, the same in both languages
    "i",
    // a stored value prefix, not a label: the custom: form of a DNS choice
    "custom:{v}",
    "custom:{a}",
    // a product name and its version, which stay Latin
    "sing-box {v}",
    "V2RayRust {}",
];

/// What is left of a format template once its holes are taken out.
fn strip_holes(lit: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in lit.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Latin words left inside an Arabic sentence.
///
/// The pages are translated sentence by sentence, so a word that stays Latin is
/// a decision somebody made - and most of them are right, because a protocol
/// name or a product is Latin in both languages. The ones that are wrong read as
/// English sticking out of an Arabic line, and there is no way to find them by
/// reading the table one row at a time. So this prints them: every drawn string
/// whose Arabic carries a run of two or more Latin letters, with the English it
/// came from, minus the names that are meant to stay.
///
/// It prints rather than fails. The wording of the Arabic is the owner's call,
/// not this test's, so this is a list to hand over, not a red build.
#[test]
fn latin_words_inside_arabic_sentences_are_printed() {
    const KEPT: &[&str] = &[
        "DNS", "HTTP", "HTTPS", "QUIC", "UDP", "TCP", "TLS", "IPv4", "IPv6", "Go", "IP",
        "Google", "Cloudflare", "WARP", "gvisor", "static-RSA", "example.com", "Resolve",
        "V2RayRust", "sing-box", "MASQUE", "HTTP/3", "SSH", "UWP", "Windows", "Android", "iOS",
        "JSON", "URL", "VMESS", "VLESS", "TROJAN", "WS", "GRPC", "REALITY", "SOCKS", "MTU",
        // the core is named in Latin by his own decision, so it sits beside them
        "Core",
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<std::path::PathBuf> = ui_files(root);
    files.extend(design_files(root));
    files.extend(drawn_text_files(root));
    let mut found: Vec<String> = Vec::new();
    let mut scanned = 0usize;
    let mut arabic = 0usize;
    for f in files {
        let raw = std::fs::read_to_string(&f).expect("a source file");
        let text = without_tests(&raw);
        for d in drawn_strings(&text) {
            if !d.lit.chars().any(|c| c.is_alphabetic()) || is_glyph(&d.lit) {
                continue;
            }
            // only a string that has Arabic: one with no entry is English, and
            // every letter in it is a leak of a different kind
            scanned += 1;
            if !v2rayrust::lang::table_has(&unescaped(&d.lit)) {
                continue;
            }
            arabic += 1;
            let ar = v2rayrust::lang::tr_any(&unescaped(&d.lit)).to_string();
            if !ar.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)) {
                continue;
            }
            for word in latin_runs(&ar) {
                if KEPT.iter().any(|k| k.eq_ignore_ascii_case(&word)) {
                    continue;
                }
                if word.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                found.push(format!("{:?}  <-  {:?}", word, d.lit));
            }
        }
    }
    found.sort();
    found.dedup();
    println!("scanned: {scanned}, with Arabic: {arabic}, Latin run(s) found: {}", found.len());
    for f in &found {
        println!("  {f}");
    }
}

/// The runs of two or more Latin letters in a string.
fn latin_runs(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_alphabetic() || c == '-' || c == '.' || c == '/' {
            cur.push(c);
        } else {
            if cur.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2 {
        out.push(cur);
    }
    out
}

/// A drawn module asks for the translation; it does not rely on the table.
///
/// The literal gate asks whether a string has a table entry, and that is not the
/// same question: nine English words sat on the Colours page while every one of
/// them had a row in `lang::TABLE`, because the drawing never asked for the
/// translation. This gate asks the other question - is the literal inside
/// `tr`/`trf` at the place it is drawn - and it is the one that closes the class
/// rather than the instance.
#[test]
fn a_drawn_module_asks_for_the_translation_and_does_not_rely_on_the_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut red = Vec::new();
    for name in DRAWN_TEXT_MODULES {
        let p = root.join("src").join(name);
        let raw = std::fs::read_to_string(&p).expect("a drawn source file");
        let text = without_tests(&raw);
        for d in drawn_strings(&text) {
            if d.wired {
                continue;
            }
            // a template whose letters all live inside its holes is a layout,
            // and the parts that fill it are translated where they are built
            let outside_holes = strip_holes(&d.lit);
            if !outside_holes.chars().any(|c| c.is_alphabetic()) || is_glyph(&d.lit) {
                continue;
            }
            if DATA_NOT_WORDS.iter().any(|w| *w == d.lit) {
                continue;
            }
            red.push(format!("src/{name}:{} [{}] {:?}", d.line, d.site, d.lit));
        }
    }
    assert!(
        red.is_empty(),
        "{} string(s) drawn without going through tr/trf, so they stay English in an Arabic \
         window whatever the table says: {red:#?}",
        red.len()
    );
}

/// Every group of colours the page lists has words in Arabic.
///
/// The tabs and the group heading are drawn through `tr_any_shaped`, which hands
/// back its input when the table has no entry - so a missing entry is not a
/// crash, it is nine English words on an Arabic page. No literal scan can see
/// them: the string is a `Pal::GROUPS` entry in `theme.rs`, and the drawing site
/// asks for the translation correctly. So the gate is on the data the page
/// draws, and a group with no Arabic fails here by name.
#[test]
fn every_colour_group_the_page_lists_has_arabic() {
    let mut missing = Vec::new();
    for (name, _roles) in v2rayrust::theme::Pal::GROUPS {
        if !v2rayrust::lang::table_has(name) {
            missing.push(name);
        }
    }
    assert!(
        missing.is_empty(),
        "src/theme.rs - these groups have no Arabic in lang::TABLE, so the Colours page draws them \
         in English in an Arabic window: {missing:?}"
    );
}

/// A module listed as drawn text has to exist, or the scan silently covers
/// nothing: a rename would otherwise turn the entry into a no-op.
#[test]
fn every_listed_drawn_text_module_is_there_and_is_scanned() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(!DRAWN_TEXT_MODULES.is_empty(), "the list cannot be empty");
    for name in DRAWN_TEXT_MODULES {
        let p = root.join("src").join(name);
        assert!(p.exists(), "src/{name} is listed as drawn text but is not there");
        let text = without_tests(&std::fs::read_to_string(&p).expect("a source file"));
        assert!(
            text.chars().any(|c| c.is_alphabetic()),
            "src/{name} has nothing to scan"
        );
    }
}

/// The stripping above must actually strip, or the scan silently reads the
/// tests as if they were the window.
#[test]
fn the_test_modules_are_cut_out_and_the_code_after_them_is_not() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cut = 0;
    for f in design_files(root) {
        let raw = std::fs::read_to_string(&f).expect("a design source file");
        let kept = without_tests(&raw);
        assert!(kept.len() <= raw.len(), "stripping grew {}", f.display());
        if kept.len() < raw.len() {
            cut += 1;
            // the last production item is still there: the marker is `pub`
            assert!(
                kept.contains("pub "),
                "{} lost its production code to the strip",
                f.display()
            );
        }
    }
    assert!(cut >= 8, "only {cut} design files had a test module to cut");
}

/// Modules outside `src/ui` and `src/design` that produce text the window draws.
///
/// `muxfb` builds the notice the Home page keeps after a mux fallback, so it is
/// drawn text in a file the scan would otherwise not open. Listing it here is
/// the same move as adding `src/design` was: the scan protects the string the
/// next person adds, and a per-string test protects only the one that was
/// remembered.
const DRAWN_TEXT_MODULES: &[&str] = &["muxfb.rs", "page.rs", "page/settings.rs", "page/preview.rs", "page/colours.rs"];

fn drawn_text_files(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    DRAWN_TEXT_MODULES
        .iter()
        .map(|name| root.join("src").join(name))
        .filter(|p| p.exists())
        .collect()
}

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
        .filter_map(|l| l.split("  |  ").next().map(|s| s.trim_start().to_string()))
        .collect()
}

/// A string the window can draw, where the scan found it, and whether it is
/// already wired through `tr`/`trf`.
struct Drawn {
    line: usize,
    lit: String,
    wired: bool,
    site: &'static str,
}

/// Every string a ui file draws.
///
/// The first version of this scan read `label(` / `Button::new(` / `RichText::new(`
/// / `hint_text(` / `on_hover_text(` and stopped at the end of the line, so a
/// literal written on the line below the call was invisible - which is the
/// style this tree is written in. It could not see `painter().text(...)`, whose
/// text is the third argument, and it counted nothing a `format!` produced. A
/// rule that cannot see the page it is judging is the failure this gate exists
/// to prevent, so the scan now:
///
///   * walks whitespace including newlines, so the shape of the call does not
///     decide whether a string is checked;
///   * reads the third argument of `painter().text(pos, anchor, text, ..)`;
///   * treats every `format!` template in a ui file as drawn, because the log
///     lines those build are drawn in the Log page like every other line.
///
/// It is still a scan and not a proof: a string assembled at run time out of
/// pieces the scan cannot follow is not seen, and a page whose text comes from
/// another module is checked in that module. The report says so.
fn drawn_strings(text: &str) -> Vec<Drawn> {
    const CALLS: &[&str] = &[
        "label(",
        "Button::new(",
        "RichText::new(",
        "hint_text(",
        "on_hover_text(",
        // a paragraph is drawn text too, and a sentence passed straight to it
        // is a sentence that stays English
        "paragraph(",
    ];
    let b: Vec<char> = text.chars().collect();
    let mut out: Vec<Drawn> = Vec::new();

    for call in CALLS {
        let cc: Vec<char> = call.chars().collect();
        let mut i = 0;
        while i + cc.len() <= b.len() {
            if b[i..i + cc.len()] == cc[..] {
                let mut j = i + cc.len();
                skip_ws(&b, &mut j);
                if j < b.len() && b[j] == '"' {
                    if let Some(d) = drawn_at(&b, j, "call") {
                        out.push(d);
                    }
                }
                i += cc.len();
            } else {
                i += 1;
            }
        }
    }

    // `painter().text(pos, anchor, text, font, colour)`: the drawn string is the
    // third argument, and it is the one that used to be invisible.
    let pfx: Vec<char> = "painter()".chars().collect();
    let mut i = 0;
    while i + pfx.len() <= b.len() {
        if b[i..i + pfx.len()] != pfx[..] {
            i += 1;
            continue;
        }
        let mut j = i + pfx.len();
        skip_ws(&b, &mut j);
        if j >= b.len() || b[j] != '.' {
            i += pfx.len();
            continue;
        }
        j += 1;
        skip_ws(&b, &mut j);
        if !starts(&b, j, "text(") {
            i += pfx.len();
            continue;
        }
        let open = j + 4;
        let args = split_args(&b, open);
        if args.len() >= 3 {
            let (a, e) = args[2];
            let mut k = a;
            skip_ws(&b, &mut k);
            if k < e && b[k] == '"' {
                if let Some(d) = drawn_at(&b, k, "painter") {
                    out.push(d);
                }
            } else if starts(&b, k, "format!") {
                let mut m = k + 7;
                skip_ws(&b, &mut m);
                if m < b.len() && b[m] == '(' {
                    m += 1;
                    skip_ws(&b, &mut m);
                    if m < b.len() && b[m] == '"' {
                        if let Some(d) = drawn_at(&b, m, "painter") {
                            out.push(d);
                        }
                    }
                }
            }
        }
        i += pfx.len();
    }

    // Every `format!` template in a ui file: the sentence it builds is drawn,
    // in a card, in the notice bar or in the log page.
    let f: Vec<char> = "format!".chars().collect();
    let mut i = 0;
    while i + f.len() <= b.len() {
        if b[i..i + f.len()] != f[..] {
            i += 1;
            continue;
        }
        let mut j = i + f.len();
        skip_ws(&b, &mut j);
        if j < b.len() && b[j] == '(' {
            j += 1;
            skip_ws(&b, &mut j);
            if j < b.len() && b[j] == '"' {
                if let Some(d) = drawn_at(&b, j, "format") {
                    out.push(d);
                }
            }
        }
        i += f.len();
    }

    // The strings already wired through tr/t/trf: they are drawn, so they still
    // need a table entry, and the rule that counts missing translations has to
    // see them.
    for call in ["tr(", "trf(", "t("] {
        let cc: Vec<char> = call.chars().collect();
        let mut i = 0;
        while i + cc.len() <= b.len() {
            if b[i..i + cc.len()] == cc[..] {
                let before_ok = i == 0
                    || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_' || b[i - 1] == '!');
                let mut j = i + cc.len();
                skip_ws(&b, &mut j);
                if before_ok && j < b.len() && b[j] == '"' {
                    if let Some(d) = drawn_at(&b, j, "tr") {
                        out.push(Drawn { wired: true, ..d });
                    }
                }
                i += cc.len();
            } else {
                i += 1;
            }
        }
    }

    out.sort_by_key(|d| (d.line, d.lit.clone()));
    out.dedup_by(|a, b| a.line == b.line && a.lit == b.lit);
    out
}

fn drawn_at(b: &[char], i: usize, site: &'static str) -> Option<Drawn> {
    let (lit, _) = literal_at(b, i)?;
    Some(Drawn {
        line: b[..i].iter().filter(|c| **c == '\n').count() + 1,
        wired: is_wired(b, i),
        lit,
        site,
    })
}

fn starts(b: &[char], i: usize, what: &str) -> bool {
    let w: Vec<char> = what.chars().collect();
    i + w.len() <= b.len() && b[i..i + w.len()] == w[..]
}

fn skip_ws(b: &[char], i: &mut usize) {
    while *i < b.len() && (b[*i] == ' ' || b[*i] == '\t' || b[*i] == '\n' || b[*i] == '\r') {
        *i += 1;
    }
}

/// The literal starting at `b[i] == '"'`, escapes kept exactly as written, and
/// the index just past the closing quote.
fn literal_at(b: &[char], i: usize) -> Option<(String, usize)> {
    if i >= b.len() || b[i] != '"' {
        return None;
    }
    let mut s = String::new();
    let mut j = i + 1;
    while j < b.len() && b[j] != '"' {
        if b[j] == '\\' && j + 1 < b.len() {
            s.push(b[j]);
            j += 1;
        }
        s.push(b[j]);
        j += 1;
    }
    Some((s, j + 1))
}

/// The spans of the top-level arguments of the call whose `(` is at `open`.
fn split_args(b: &[char], open: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut depth = 0usize;
    let mut start = open + 1;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            '"' => {
                if let Some((_, j)) = literal_at(b, i) {
                    i = j;
                    continue;
                }
            }
            '(' => {
                depth += 1;
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    spans.push((start, i));
                    return spans;
                }
            }
            ',' if depth == 1 => {
                spans.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    spans
}

/// Is this literal the direct argument of `tr(...)`/`t(...)`/`trf(...)`?
fn is_wired(b: &[char], i: usize) -> bool {
    let mut j = i;
    let mut back = 0;
    while j > 0 {
        j -= 1;
        if b[j] == ' ' || b[j] == '\t' || b[j] == '\n' || b[j] == '\r' {
            continue;
        }
        back = j;
        break;
    }
    let tail: String = b[back.saturating_sub(3)..=back].iter().collect();
    tail.ends_with("tr(") || tail.ends_with("t(") || tail.ends_with("trf(")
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
        if b[i] == '/' && i + 1 < b.len() && b[i + 1] == '*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        // a character literal is one character, and that character can be a
        // quote: without this the scan read `'"'` as the start of a string and
        // ran on to the next quote in the file, inventing a literal that is not
        // there and hiding the ones between
        if b[i] == '\'' {
            let mut j = i + 1;
            if j < b.len() && b[j] == '\\' {
                j += 2;
            } else {
                j += 1;
            }
            if j < b.len() && b[j] == '\'' {
                i = j + 1;
                continue;
            }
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

/// The literal as the window holds it: by the time a string is drawn, the
/// escapes the source file needed for a character are the character itself, so
/// the table is asked for the character and not for the escape.
fn unescaped(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' && i + 1 < b.len() {
            match b[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                    continue;
                }
                '\\' => {
                    out.push('\\');
                    i += 2;
                    continue;
                }
                '"' => {
                    out.push('"');
                    i += 2;
                    continue;
                }
                'u' if i + 2 < b.len() && b[i + 2] == '{' => {
                    if let Some(j) = b[i + 3..].iter().position(|c| *c == '}') {
                        let hex: String = b[i + 3..i + 3 + j].iter().collect();
                        if let Some(c) = u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            out.push(c);
                            i += j + 4;
                            continue;
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(b[i]);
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

/// The page can name the rules the config drops, not only count them.
///
/// The header says "N stored, M ignored"; a number tells the user something is
/// wrong and nothing about what. `ignored_rules` is the same filter the config
/// builder applies, so the name the page shows and the rule the core refuses are
/// the same rule by construction.
#[test]
fn the_rules_the_config_drops_are_named() {
    let rules = vec![
        SplitRule { exe: "chrome.exe".to_string(), mode: SplitMode::Direct },
        SplitRule { exe: "chrome".to_string(), mode: SplitMode::Block },
        SplitRule { exe: r"C:\x\y.exe".to_string(), mode: SplitMode::Direct },
        SplitRule { exe: "vlc.exe".to_string(), mode: SplitMode::Block },
    ];
    assert_eq!(
        v2rayrust::vpn::ignored_rules(&rules),
        vec!["chrome".to_string(), r"C:\x\y.exe".to_string()],
        "a label and a path are the two shapes the core refuses"
    );
    assert!(v2rayrust::vpn::ignored_rules(&[]).is_empty());
    // every name the page lists is a rule that really is missing from the config
    for exe in v2rayrust::vpn::ignored_rules(&rules) {
        let one = vec![SplitRule { exe: exe.clone(), mode: SplitMode::Direct }];
        assert_eq!(process_rules(&config_with(one)).len(), 0, "{exe} reached the config");
    }
}

/// A press on one row's Direct writes that row's rule and nothing else.
///
/// This is the test for the defect he found: the Proxy/Direct/Block column on
/// the Apps page was dead for every program. The press is two facts - the
/// program and the segment - and the page keeps them together, so the rule that
/// is written is the rule for the row the finger was on. Read back through
/// `split_row_state`, which is what the row shows: the level the page reads, not
/// a copy of the drawing.
#[test]
fn a_press_on_one_rows_direct_writes_that_row_and_no_other() {
    let direct = SplitRule {
        exe: "alpha.exe".to_string(),
        mode: SplitMode::Direct,
    };
    let block = SplitRule {
        exe: "beta.exe".to_string(),
        mode: SplitMode::Block,
    };
    let mut rules = vec![direct, block];

    // segment 1 is Direct, and the row it was pressed on is gamma.exe
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, "gamma.exe", 1);
    assert_eq!(mode, SplitMode::Direct, "segment 1 is Direct");
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("gamma.exe")),
        Some(SplitMode::Direct),
        "the pressed row holds the rule"
    );
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("alpha.exe")),
        Some(SplitMode::Direct),
        "the row above is untouched"
    );
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("beta.exe")),
        Some(SplitMode::Block),
        "the row below is untouched"
    );

    // and Block on the same row moves it, rather than adding a second record
    v2rayrust::vpn::apply_rule_segment(&mut rules, "gamma.exe", 2);
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("gamma.exe")),
        Some(SplitMode::Block)
    );
    assert_eq!(rules.len(), 3, "one record per program: {rules:?}");

    // Proxy is what an absent rule means, so pressing it drops the record
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, "gamma.exe", 0);
    assert_eq!(mode, SplitMode::Proxy);
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some("gamma.exe")),
        Some(SplitMode::Proxy)
    );
    assert_eq!(rules.len(), 2, "nothing left behind: {rules:?}");

    // the rule that was written is the rule the config carries
    v2rayrust::vpn::apply_rule_segment(&mut rules, "gamma.exe", 2);
    let routes = process_rules(&config_with(rules));
    assert!(
        routes.iter().any(|r| r.to_string().contains("gamma.exe")),
        "a rule pressed into the page reaches the config: {routes:?}"
    );
}

/// Pressing Proxy on a row that has a rule removes it, and the page must say it
/// took - not that it "was not written as a rule" and "nothing changed".
///
/// This is the owner's 1.108 log: `warning: zapfast.exe: Proxy was not written
/// as a rule, because this app cannot read it as a program file. Nothing
/// changed.` Nothing was wrong with the program file. Proxy removes the record
/// because Proxy is what an absent rule means, and the page then asked whether a
/// Proxy rule was in the list - which it never is - so a press that worked
/// perfectly reported itself as a failure.
#[test]
fn a_press_on_proxy_took_effect_and_the_page_says_so() {
    let exe = v2rayrust::vpn::split_exe_for("zapfast", Some(r"C:\x\zapfast.exe")).expect("offerable");
    let mut rules = vec![SplitRule {
        exe: exe.clone(),
        mode: SplitMode::Block,
    }];
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some(&exe)),
        Some(SplitMode::Block)
    );

    // the press: segment 0 is Proxy
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, &exe, 0);
    assert_eq!(mode, SplitMode::Proxy);
    assert!(
        v2rayrust::vpn::press_took(&rules, &exe, mode),
        "the record was removed, so the press took effect"
    );
    assert!(rules.is_empty(), "no record is left behind: {rules:?}");
    assert_eq!(
        v2rayrust::vpn::split_row_state(&rules, Some(&exe)),
        Some(SplitMode::Proxy),
        "and the row reads back as Proxy, which is what the page shows"
    );
    assert_eq!(
        process_rules(&config_with(rules)).len(),
        0,
        "nothing of it reaches the config"
    );

    // the other two still answer the old question, and a name the core cannot
    // build is still refused
    let mut rules = Vec::new();
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, &exe, 1);
    assert!(v2rayrust::vpn::press_took(&rules, &exe, mode), "Direct took");
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, &exe, 2);
    assert!(v2rayrust::vpn::press_took(&rules, &exe, mode), "Block took");
    assert!(
        !v2rayrust::vpn::press_took(&rules, "not a program file", SplitMode::Direct),
        "a name the core cannot build is still refused"
    );
}

/// Removing a rule removes it from the config the next connection is built
/// from, and that config is the only place a block exists.
///
/// He removed a block, reconnected, and the program still had no internet. The
/// app writes no per-program firewall entry and no route for a blocked program:
/// the block is a `reject` rule inside the core's config, so a reconnect with
/// the rule gone cannot still be blocking it. This test holds the half of that
/// claim the code can prove - the config really is clean afterwards.
#[test]
fn a_rule_that_is_removed_is_gone_from_the_next_config() {
    let exe = v2rayrust::vpn::split_exe_for("zapfast", Some(r"C:\x\zapfast.exe")).expect("offerable");
    let mut rules = vec![SplitRule {
        exe: exe.clone(),
        mode: SplitMode::Block,
    }];
    let blocked = process_rules(&config_with(rules.clone()));
    assert_eq!(blocked.len(), 1, "the block is one route rule: {blocked:?}");
    assert!(
        blocked[0].to_string().contains("zapfast.exe"),
        "and it names the program: {blocked:?}"
    );

    // the press: segment 0 is Proxy
    let mode = v2rayrust::vpn::apply_rule_segment(&mut rules, &exe, 0);
    assert_eq!(mode, SplitMode::Proxy);
    assert!(rules.is_empty(), "the record is gone: {rules:?}");

    let after = process_rules(&config_with(rules));
    assert!(
        after.is_empty(),
        "the next connection is built without it, so nothing is left to block the program: {after:?}"
    );
}

/// A locked server was shared with its address hidden, so no screen may read
/// the address directly: every one of them goes through `shown_address`. The
/// rule is a test rather than a habit because a screen added in six months will
/// not remember it, and the whole promise of a locked entry is that the address
/// never appears anywhere in the program.
#[test]
fn no_screen_reads_an_address_that_a_locked_server_hides() {
    let allow = std::fs::read_to_string("tests/allowlist/address-reads.txt").unwrap_or_default();
    let allowed: Vec<&str> = allow
        .lines()
        .map(|l| l.split("  |  ").next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .collect();
    let mut bad: Vec<String> = Vec::new();
    for entry in std::fs::read_dir("src/ui").expect("the ui folder") {
        let path = entry.expect("an entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let text = std::fs::read_to_string(&path).expect("a ui file");
        for line in text.lines() {
            let t = line.trim();
            if !t.contains(".address") || t.contains("shown_") || t.starts_with("//") {
                continue;
            }
            if allowed.iter().any(|a| t.starts_with(a)) {
                continue;
            }
            bad.push(format!("{name}: {t}"));
        }
    }
    assert!(
        bad.is_empty(),
        "these lines read an address a locked server must not show; go through shown_address, or add a line to tests/allowlist/address-reads.txt with the reason:\n{}",
        bad.join("\n")
    );
}

/// No poll loop: no repaint site may sit on the draw path unguarded.
///
/// The count is pinned so a seventeenth site fails the build. The count alone
/// does not answer what the brief was asking: a frame that asks for itself is a
/// spin whatever the total is, and sixteen event-driven sites would pass a count
/// check while one of them redrew the window at the refresh rate. So each site
/// is read as well: the block it sits in has to be a condition - an `if`, an
/// `else`, a `match` arm, a loop, or a callback that only runs when something
/// happened - and never a bare statement in a function that draws.
///
/// Two of the sixteen are inside drawing code on purpose: a drag and a click own
/// the frames until they finish, and a drag that waited for the next idle tick
/// would stutter. Both sit inside the branch that is only true while the
/// pointer is down or the click is being handled.
#[test]
fn the_sites_that_ask_for_a_repaint_are_the_listed_ones() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).expect("a source folder").flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut found: Vec<String> = Vec::new();
    let mut unguarded: Vec<String> = Vec::new();
    for f in &files {
        let name = f.strip_prefix(root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        if name == "src/wakes.rs" {
            continue;
        }
        let text = std::fs::read_to_string(f).expect("a source file");
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with("///") {
                continue;
            }
            if !line.contains("request_repaint") {
                continue;
            }
            let at = format!("{name}:{}", i + 1);
            found.push(at.clone());
            // the nearest condition above it: an `if`, an `else`, a match arm, a
            // loop, or a callback that only runs when something happened
            let from = i.saturating_sub(8);
            let window = &lines[from..i];
            let guarded = window.iter().any(|w| {
                let w = w.trim_start();
                w.starts_with("if ")
                    || w.starts_with("if let")
                    || w.starts_with("} else")
                    || w.starts_with("else")
                    || w.starts_with("match ")
                    || w.starts_with("while ")
                    || w.starts_with("for ")
                    || w.contains("=> {")
                    || w.contains("=>{")
                    || w.contains(".on_event(")
                    || w.contains("if ")
            });
            if !guarded {
                unguarded.push(format!("{at}: {}", line.trim()));
            }
        }
    }
    assert_eq!(
        found.len(),
        17,
        "the number of places that ask for a repaint changed. Adding one is how a window starts \
         polling; if a site is genuinely gone, lower the number here and say which: {found:#?}"
    );
    // 17 since 1.253: `session::tick_reasons` asks for one while a failed row's
    // layered walk is running, so the row's sentence lands without a poll - it
    // is inside `if let Some(c) = &self.ctx`, and the walk ends on its own.
    // The one site that is not inside a condition, and why. It runs once, on the
    // way out: a hidden window can sit in an idle event loop, so the close
    // command is poked awake. If this line moves, the entry moves with it, and a
    // stale entry fails below.
    // Keyed by a line of its own comment, not by a line number: a number moves
    // whenever anything above it changes, and a guard that has to be renumbered
    // is a guard somebody eventually deletes.
    const ONCE_ON_THE_WAY_OUT: &[(&str, &str, &str)] = &[(
        "src/session.rs",
        "a hidden window can sit in an idle event loop, so poke it",
        "the close command after a teardown: one poke so a hidden window acts on it now",
    )];
    let unexpected: Vec<&String> = unguarded
        .iter()
        .filter(|u| {
            let file = u.split(':').next().unwrap_or("");
            let line: usize = u.split(':').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            !ONCE_ON_THE_WAY_OUT.iter().any(|(f, marker, _)| {
                if *f != file || line == 0 {
                    return false;
                }
                let text = std::fs::read_to_string(root.join(file)).unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                let from = line.saturating_sub(8);
                let to = line.min(lines.len());
                lines[from..to].iter().any(|l| l.contains(marker))
            })
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "these repaint sites are not inside a condition, so the frame they ask for can ask for \
         itself: {unexpected:#?}"
    );
    for (f, marker, why) in ONCE_ON_THE_WAY_OUT {
        let text = std::fs::read_to_string(root.join(f)).unwrap_or_default();
        assert!(
            text.contains(marker),
            "the allowlisted site in {f} ({why}) is gone: its marker {marker:?} is not in the file"
        );
    }
}

/// Two causes, two sentences: the server's name, and the DNS server's name.
///
/// They fail for different reasons and the reader has to be told which one he is
/// looking at. The server's name failing means his server address or his network.
/// The DNS server failing no longer refuses anything - it falls back to this
/// machine's resolver for the attempt, and `a_doh_failure_never_refuses_the_connect`
/// holds that - but the fallback still has to say which server it was, so this
/// keeps the two subjects apart.
#[test]
fn a_name_that_cannot_be_resolved_is_refused_with_the_sentence_about_it() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    let server = "Some(vpn::Why::NoSuchHost(reason))";
    let dns = "the DNS server {host} could not be looked up before connecting";
    assert!(
        text.contains(server),
        "the arm for a name the resolver says does not exist is gone from bring_up"
    );
    assert!(
        text.contains(dns),
        "the line for the DNS server is gone: it is what names the subject of the fallback"
    );
    // the name-dead sentence says the name is dead, and does not send him to a
    // setting that cannot make a name exist
    assert!(
        text.contains("will not make it exist"),
        "the sentence for a name that does not exist stopped saying so"
    );
    // and a lookup that merely timed out is not refused at all: the core gets the
    // name, with the resolver from the settings
    assert!(
        text.contains("so the name goes to the core"),
        "a timed-out lookup is refused again instead of being handed to the core"
    );
    assert!(
        !text.contains("if let Some(reason) = lookup_failed"),
        "the old single-refusal path is back: a timeout and a dead name are one behaviour again"
    );
    // and each is reached from its own failure, not from a shared flag. The DNS
    // server's failure is a fallback now, not a refusal, and it still has its own
    // arm: the two causes stay apart.
    assert!(
        text.contains("if let Some(reason) = &doh_failed"),
        "the DNS server's own failure is no longer handled where it happens"
    );
}

/// The 1.5 s lookup is not the last word, because an address is what keeps the
/// server out of the tunnel it opens.
///
/// When the config keeps a name, `server_cidr` is None, no
/// `route_exclude_address` is written and the tunnel's routes cover the server
/// the core has to dial: that is his 18 December failure, and the retry is the
/// fix, so its absence has to fail here rather than be noticed by him.
#[test]
fn a_slow_lookup_gets_a_second_try_before_the_refusal() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    // the retry is the same ask with the longer cap, and after it the machine's
    // own resolver gets the question: both have to be here
    let retry = "let mut retry = ask(&lookups[0], cap_second);";
    let retry_at = text.find(retry).expect("the second, longer lookup is gone from bring_up");
    let fallback_at = text
        .find("for fallback in lookups.iter().skip(1)")
        .expect("the fallback to this machine's resolver is gone from bring_up");
    assert!(
        fallback_at > retry_at,
        "the fallback has to come after the chosen resolver's second try"
    );
    let decision_at = text
        .find("match lookup_why {")
        .expect("the decision on the lookup is gone from bring_up");
    assert!(
        retry_at < decision_at,
        "the second lookup has to happen before the decision, or a slow resolver is decided on one attempt"
    );
    assert!(
        retry_at < text.find("phases.push((\"lookup\"")
            .expect("the lookup phase marker is gone"),
        "the retry has to finish before the connect moves on to the config"
    );
}

/// A certificate the server's name does not match is explained with both names.
///
/// The core's own line (`x509: certificate is valid for X, not Y`) reached the
/// window unchanged, which tells him nothing about the field to fix.
#[test]
fn a_certificate_mismatch_is_explained_with_both_names() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let diag = std::fs::read_to_string(root.join("src").join("diag.rs")).expect("diag.rs");
    assert!(
        diag.contains("pub fn certificate_mismatch("),
        "the certificate sentence is gone"
    );
    let session = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    let body_start = session
        .find("pub(crate) fn fail_core")
        .expect("fail_core is gone");
    let body = &session[body_start..];
    assert!(
        body.contains("certificate_sentence(&raw)"),
        "fail_core no longer asks for the certificate sentence"
    );
    // and the sentence is built from the name the connection asked for
    let helper = session
        .find("fn certificate_sentence")
        .expect("certificate_sentence is gone");
    let helper_body = &session[helper..helper + 600];
    assert!(
        helper_body.contains("srv.sni") && helper_body.contains("srv.address"),
        "the sentence has to name both the SNI and the address: {helper_body}"
    );
}

/// The core is started from the file that was checked, not from the path again.
///
/// Measuring and then spawning by path is two opens, and the reviewer reported
/// the gap twice: whatever sits at that path when the spawn happens is what runs,
/// as Administrator, past the filters. The handle is taken before the check and
/// held past the spawn - now for the life of the process, so the digest can be
/// reused without weakening what it means.
#[test]
fn the_core_is_started_from_the_file_that_was_checked() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // one shape of line ending: the Windows runner checks out with CRLF, and a
    // search for "\n}\n" that misses quietly falls back to the whole file -
    // a gate that is weaker on one runner than the other
    let text = std::fs::read_to_string(root.join("src").join("core_proc.rs"))
        .expect("core_proc.rs")
        .replace("\r\n", "\n");
    let check = text
        .find("let (size, digest) = verified_core(core)?;")
        .expect("start no longer takes its digest from the pinned check");
    let spawn = text.find(".spawn()").expect("the spawn is gone");
    assert!(check < spawn, "the check has to come before the spawn");
    // and the plain measure, which opens a second time, is not used to check the
    // file this function then starts
    let start_body = &text[text.find("pub fn start(").expect("start is gone")..];
    let body_end = start_body.find("\n}\n").unwrap_or(start_body.len());
    assert!(
        !start_body[..body_end].contains("hashfile::measure("),
        "start measures the file through a second open again, which is the gap"
    );
}

/// A DoH server that cannot be reached falls back; it never refuses the connect.
///
/// The refusal sentence lived in the connect path and sent him to Settings, which
/// is a sentence that cannot fix a network that blocks the endpoint. §2.2 asks for
/// one log line and a fallback, so the sentence is gone and a guard keeps it gone.
#[test]
fn a_doh_failure_never_refuses_the_connect() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    assert!(
        !text.contains("Change the resolver in Settings to one this machine can reach"),
        "the connect path refuses on a DoH failure again: that sentence is the refusal §2.2 removes"
    );
    assert!(
        text.contains("so this attempt resolves names with this machine's own resolver"),
        "the fallback has no line saying it happened, which makes it a silent dead end"
    );
    assert!(
        text.contains("doh_failed: doh_fell_back"),
        "the config is no longer told the DoH endpoint failed, so it would write the dead entry"
    );
}

/// The two lookups a connect needs run at once, not one after the other.
///
/// A connect used to pay up to 1.5 s for the server's name and then up to 1.5 s
/// for the DoH host before anything was dialled. The reviewer called it out as
/// three seconds of a connect that used to be instant, and his bundles show the
/// same shape: "lookup 1512 ms" in every connect line.
#[test]
fn the_server_and_the_resolver_are_looked_up_at_once() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    let dns_start = text
        .find("let dns_thread = std::thread::spawn(")
        .expect("the DNS host lookup is not started before the server's");
    let server = text
        .find("let mut pinned = ask(&lookups[0], cap_first);")
        .expect("the server's lookup is gone");
    // and the same lookup, through the list the DNS choice builds: one call
    // site for both shapes, chosen once, before anything is dialled
    assert!(
        text.contains("vpn::pin_dial_via(&w.srv, d, cap)"),
        "the server's lookup no longer goes through the DNS the choice names"
    );
    assert!(
        text.contains("let lookups = v2rayrust::dns::name_lookups("),
        "the list the lookup walks is not built from the one DNS choice"
    );
    assert!(
        dns_start < server,
        "the DNS lookup has to start before the server's lookup blocks the thread"
    );
    // and the answer is handed to the config rather than looked up again there
    assert!(
        text.contains("match doh_pin {"),
        "prepare_config no longer takes the answer that was already found"
    );
    assert!(
        !text.contains("let (doh_ip, doh_note, doh_failed) =\n            v2rayrust::dns::pin_doh_host(&resolver, Duration::from_millis(1500));"),
        "the config still runs its own lookup after the connect already did"
    );
    // each lookup keeps its own cap, so neither can wait out the other
    assert!(
        text.matches("Duration::from_millis(1500)").count() >= 2,
        "both lookups need their own cap"
    );
}

/// A second core is not run to check the config a connect is about to run.
///
/// It cost 799 ms of a 2587 ms connect in his 1.202 bundle, to learn that JSON
/// the app had just written parses, and the same matrix is checked against the
/// shipped core on every push. The two fallbacks that a refused config used to
/// trigger are kept; they are simply never reached for a core we ship.
#[test]
fn a_second_core_is_not_run_to_check_the_config() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    assert!(
        text.contains("} else if let Err(e) = check_in_connect(core, &path) {"),
        "the connect path decides on something other than the no-op again"
    );
    assert!(
        !text.contains("} else if let Err(e) = core_proc::check_singbox(core, &path) {"),
        "the connect path runs a second core to check the config again"
    );
    // the check still exists for the places that need it: the self-test tool and
    // the config matrix the CI job runs through the shipped core
    let selftest = std::fs::read_to_string(root.join("src").join("selftest.rs")).expect("selftest");
    assert!(
        selftest.contains("check_singbox") || selftest.contains("check_output"),
        "the diagnostic path lost its config check as well"
    );
    let ci = std::fs::read_to_string(root.join(".github").join("workflows").join("ci.yml"))
        .expect("ci.yml");
    assert!(
        ci.contains("through the core's own check"),
        "the CI step that checks every config the app can write is gone"
    );
}

/// The connect line's parts do not overlap.
///
/// The clock the laps read was last set before the config was built, and
/// prepare_config's own laps are appended to the same list, so a lap taken after
/// it carried the whole config step again: his 1.202 bundle read "check 799 ms,
/// arm 807 ms" for a session whose kill switch was off, which is one 799 ms
/// counted twice and a total too big by the same amount.
#[test]
fn the_connect_line_does_not_count_the_config_step_twice() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    let body = &text[text.find("pub(crate) fn bring_up").expect("bring_up is gone")..];
    assert!(
        body.contains("let arm_t0 = std::time::Instant::now();"),
        "the arm is timed from its own clock again, so it carries the config step"
    );
    assert!(
        body.contains("let start_t0 = std::time::Instant::now();"),
        "the start is timed from its own clock"
    );
    assert!(
        !body.contains("lap(\"arm\""),
        "a lap taken from the shared clock is back in the connect path"
    );
}

/// The core's digest is taken once per core file, and an update lets go of the
/// handle before it replaces the file.
///
/// Hashing 58 MB cost 285 ms on a CI runner and the spawn after it cost 2 ms, so
/// the hash is the part of a connect that can be felt. The reuse is safe only
/// because the handle stays open with sharing that stops the file being swapped;
/// the update path therefore has to release it first, and this pins that order.
#[test]
fn the_core_digest_is_hashed_once_and_released_before_an_update() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let core = std::fs::read_to_string(root.join("src").join("core_proc.rs")).expect("core_proc.rs");
    assert!(
        core.contains("fn verified_core("),
        "the once-per-file check is gone"
    );
    assert!(
        core.contains("_file: pinned.into_file()"),
        "the handle is not held, so the digest cannot be reused safely"
    );
    assert!(
        !core.contains("drop(pinned);"),
        "the handle is dropped after the spawn again, which makes the reuse unsound"
    );
    let session = std::fs::read_to_string(root.join("src").join("session.rs")).expect("session.rs");
    let release = session
        .find("core_proc::release_core_pin();")
        .expect("the update path does not release the core's handle");
    let swap = session
        .find("coreinstall::swap(&current, &new)")
        .expect("the update path no longer swaps the core");
    assert!(
        release < swap,
        "the handle has to be released before the file is replaced"
    );
}

/// The kill switch says, on the page itself, that a crash leaves the machine
/// unprotected - and nothing failed if that sentence went missing.
///
/// The filters live in a session Windows tears down with the process, so a crash
/// is fail-open. That one line under the Kill switch row is the only thing on the
/// machine that tells someone so, and it was added because a review asked for it
/// in 1.177. A page that quietly stops saying it lets someone believe they are
/// protected when they are not, so it is pinned here: the sentence in the window,
/// and its Arabic in the table the window reads.
#[test]
fn the_kill_switch_still_says_a_crash_leaves_the_machine_unprotected() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let sentence = "A crash of this app drops the block with it, so a crash leaves the machine unprotected.";
    let settings = std::fs::read_to_string(root.join("src").join("ui").join("settings.rs"))
        .expect("settings.rs");
    assert!(
        settings.contains(sentence),
        "the Kill switch row no longer says what a crash does"
    );
    let lang = std::fs::read_to_string(root.join("src").join("lang.rs")).expect("lang.rs");
    assert!(
        lang.contains(sentence),
        "the sentence is on the page but not in the table the Arabic comes from"
    );
    assert!(
        lang.contains("يعني الوقعة دي بتسيب الجهاز مكشوف"),
        "the Arabic for the crash sentence is gone from the table"
    );
}

/// The Colours window's page keeps its scroll offset.
///
/// He scrolled the page and it jumped back to the top. The area had no name of
/// its own, so its offset was keyed to egui's default salt on the parent's id -
/// one name shared by anything unnamed in that window - and a page that cannot
/// hold its offset is a page he cannot read below the fold.
#[test]
fn the_colours_window_keeps_its_scroll_offset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("src").join("ui").join("mod.rs")).expect("mod.rs");
    // the page draws from the library now, so the window calls it by path
    let at = text
        .find("v2rayrust::page::colours::colour_editor(self, ui, &p);")
        .expect("the Colours page is gone");
    let area = text[..at]
        .rfind("egui::ScrollArea::vertical()")
        .expect("the Colours page no longer scrolls");
    let block = &text[area..at];
    assert!(
        block.contains(".id_salt(\"colours-page\")"),
        "the Colours page's scroll area has no name of its own: {block}"
    );
}

/// One owner for which colour row is being edited.
///
/// He changed a colour, picked another, changed that one - and the change landed
/// on the first. The panel kept its own remembered role and preferred it to the
/// row he had just pressed. The row is the target now, and there is no second
/// field left to disagree with it.
#[test]
fn the_colour_editor_has_one_owner_for_the_row_it_edits() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let settings = std::fs::read_to_string(root.join("src").join("ui").join("settings.rs"))
        .expect("settings.rs");
    assert!(
        !settings.contains("colour_picker"),
        "a second remembered role is back in the Colours page"
    );
    let main = std::fs::read_to_string(root.join("src").join("main.rs")).expect("main.rs");
    assert!(
        !main.contains("colour_picker:"),
        "the second owner is back on the window's state"
    );
    let editor = std::fs::read_to_string(root.join("src").join("editor.rs")).expect("editor.rs");
    assert!(
        editor.contains("pub fn panel_role(pick: Option<&str>, group_first: &str) -> String"),
        "the target is no longer decided by the selected row alone"
    );
}


/// A dialog's title is drawn by egui from the string it is given, so
/// `Window::new("Delete server")` puts an English title on an Arabic window -
/// five of the seven dialogs did exactly that, while the table already held the
/// Arabic for every one of them. The title has to be asked for in his language.
#[test]
fn every_dialog_title_is_asked_for_in_his_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut titles = 0;
    let mut raw: Vec<String> = Vec::new();
    for f in ui_files(root) {
        let text = std::fs::read_to_string(&f).expect("a ui source file").replace("\r\n", "\n");
        let name = f.file_name().and_then(|x| x.to_str()).unwrap_or("?").to_string();
        for (i, _) in text.match_indices("Window::new(") {
            let after = &text[i + "Window::new(".len()..];
            titles += 1;
            // tr(...), tr_any(...) or tr_any_shaped(...): a title that starts
            // with a quote is a title nobody translated
            if !(after.starts_with("tr(")
                || after.starts_with("tr_any(")
                || after.starts_with("tr_any_shaped("))
            {
                let end = after.find(')').map(|e| e + 1).unwrap_or(after.len().min(60));
                raw.push(format!("{name}: Window::new({}", &after[..end.min(after.len())]));
            }
        }
    }
    assert!(titles >= 7, "the scan found {titles} dialog titles, which is too few to be a gate");
    assert!(
        raw.is_empty(),
        "{} dialog title(s) are drawn in the English they were written with: {raw:#?}",
        raw.len()
    );
}

/// A row that has a trailing group has to put it at the trailing edge.
///
/// `ui.horizontal` always starts at the left, so a trailing group inside one
/// packs straight after the label: in Arabic that puts the title and the
/// controls against the same edge and leaves the other end of the row empty.
/// The row has to start from `lead_row`, which reads from this language's edge.
#[test]
fn a_trailing_group_is_not_inside_a_horizontal_row() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = [
        "src/page.rs",
        "src/ui/apps.rs",
        "src/ui/home.rs",
        "src/ui/card.rs",
        "src/ui/dialogs.rs",
        "src/ui/settings.rs",
        "src/ui/mod.rs",
        "src/ui/resolver.rs",
    ];
    let mut bad = Vec::new();
    for f in files {
        let src = std::fs::read_to_string(root.join(f)).expect(f);
        let lines: Vec<&str> = src.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if !l.contains("ui.horizontal(") {
                continue;
            }
            let indent = l.len() - l.trim_start().len();
            for (j, m) in lines.iter().enumerate().skip(i + 1) {
                let here = m.len() - m.trim_start().len();
                if !m.trim().is_empty() && here <= indent {
                    break;
                }
                if m.contains("trailing_layout()") {
                    bad.push(format!(
                        "{}:{} - the trailing group is inside the row that starts at line {}",
                        f,
                        j + 1,
                        i + 1
                    ));
                    break;
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "these rows pack the trailing group after the label instead of at the trailing edge:\n{}",
        bad.join("\n")
    );
}

/// The toggle pill's word is a word on the page, so it goes through the table.
///
/// It was painted as the raw literal, and the table has had the Arabic for both
/// "on" and "off" for months: every toggle in the Arabic window said the English
/// word inside an otherwise Arabic row. The render is what found it, so the
/// check is here rather than in a picture nobody takes twice.
#[test]
fn the_toggle_pill_speaks_the_page_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let s = std::fs::read_to_string(root.join("src").join("page").join("settings.rs"))
        .expect("src/page/settings.rs");
    let at = s.find("pub fn pill(").expect("pill() is gone");
    let end = s[at..].find("pub fn segmented(").expect("pill() has no end");
    let body = &s[at..at + end];
    assert!(
        body.contains("tr_any_shaped("),
        "src/page/settings.rs - the pill paints its word without the table, so a toggle in the \
         Arabic window says \"on\" and \"off\" in English"
    );
}

/// Every dialog is bounded by the window it is drawn in.
///
/// He pasted twenty links, the add dialog's field grew, the window grew with it
/// and the Add button went off the bottom of the screen - a dialog whose primary
/// action cannot be reached. Any dialog can be given long content, so every one
/// of them carries a bound, and the one whose content a person controls also
/// scrolls inside it.
#[test]
fn every_dialog_is_bounded_by_the_window() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let s = std::fs::read_to_string(root.join("src").join("ui").join("dialogs.rs"))
        .expect("src/ui/dialogs.rs");
    let mut missing = Vec::new();
    let mut count = 0;
    for (i, line) in s.lines().enumerate() {
        if !line.contains("egui::Window::new(") {
            continue;
        }
        count += 1;
        let rest: String = s.lines().skip(i).take(12).collect::<Vec<_>>().join("\n");
        if !rest.contains(".max_height(") {
            missing.push(format!("src/ui/dialogs.rs:{}", i + 1));
        }
    }
    assert!(count >= 5, "the dialogs are not in this file any more");
    assert!(
        missing.is_empty(),
        "these dialogs are as tall as their content, so a long one puts its buttons off the \
         screen:\n{}",
        missing.join("\n")
    );
    // and the add dialog, the one a person can make arbitrarily long, scrolls
    let at = s.find("egui::Window::new(tr(\"Add server\"))").expect("the add dialog is gone");
    let body: String = s[at..].lines().take(40).collect::<Vec<_>>().join("\n");
    assert!(
        body.contains("ScrollArea::vertical()"),
        "src/ui/dialogs.rs - the add dialog's content does not scroll inside its bound"
    );
}

/// The window starts in the language the file says.
///
/// The process starts in English - the flag behind `lang::get` is false until
/// something sets it - and for weeks nothing set it from the saved state. A file
/// that said Arabic drew an English window, and the Settings row could not fix
/// it either, because the state already said Arabic and the setter returned
/// early. Every Arabic word in the build was invisible on his machine.
#[test]
fn the_window_starts_in_the_saved_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let main = std::fs::read_to_string(root.join("src").join("main.rs")).expect("src/main.rs");
    assert!(
        main.contains("v2rayrust::lang::set(saved.lang)"),
        "src/main.rs - the saved language is never applied, so the window draws the process \
         default whatever the file says"
    );
    let at = main.find("let saved = store::AppState::load").expect("the state is not loaded");
    let set = main.find("v2rayrust::lang::set(saved.lang)").expect("the language is not applied");
    let window = main.find("eframe::run_native").expect("the window is not started");
    assert!(
        at < set && set < window,
        "src/main.rs - the language has to be applied after the file is read and before the \
         first frame"
    );
    // and the default the state itself carries is the same one
    assert_eq!(
        v2rayrust::store::AppState::default().lang,
        v2rayrust::lang::Lang::Arabic,
        "a file with no language in it must load as Arabic, which is what he is supposed to see"
    );
}

/// A language choice always reaches the drawing, even when the state already
/// says the same thing.
#[test]
fn choosing_the_language_that_is_already_saved_still_applies_it() {
    // the shape the fix has: the setter compares the state *and* the process
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let s = std::fs::read_to_string(root.join("src").join("ui").join("mod.rs"))
        .expect("src/ui/mod.rs");
    let at = s.find("pub(crate) fn set_lang(").expect("set_lang is gone");
    let body: String = s[at..].lines().take(14).collect::<Vec<_>>().join("\n");
    assert!(
        body.contains("lang::get() == l"),
        "src/ui/mod.rs - set_lang returns early on the saved value alone, so a window drawing \
         the wrong language cannot be corrected from the row"
    );
}

/// A startup switch that fails says why, under the row.
///
/// The registration failed, the switch flipped back to off, and the row said
/// "Off. Nothing is added to Windows" - which is what it says when nothing went
/// wrong. A toggle that reverses itself in silence is the worst shape of
/// failure: he cannot tell a broken app from his own mistake.
#[test]
fn a_startup_switch_that_fails_says_why() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let s = std::fs::read_to_string(root.join("src").join("ui").join("settings.rs"))
        .expect("src/ui/settings.rs");
    let at = s.find("fn apply_autostart(").expect("apply_autostart is gone");
    let body: String = s[at..].lines().take(30).collect::<Vec<_>>().join("\n");
    assert!(
        body.contains("self.autostart_error = Some(e)"),
        "src/ui/settings.rs - a failed startup registration keeps the tool's words nowhere but \
         the log, so the row cannot say what happened"
    );
    assert!(
        s.contains("if let Some(e) = self.autostart_error.clone()"),
        "src/ui/settings.rs - the failure is never drawn under the switch"
    );
}

/// What is connected is the server the tunnel was started with, not the
/// selection.
///
/// The selection moves when servers are imported or a subscription refreshes,
/// so a window that reads it to answer "what is connected" names the wrong
/// server, marks the wrong row, and arms the kill switch for an address the live
/// tunnel is not using - which stops it carrying.
#[test]
fn the_connected_server_is_read_from_the_session_not_the_selection() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect(p);
    let card = read("src/ui/card.rs");
    assert!(
        card.contains(".identity(self.st.current())"),
        "src/ui/card.rs - the card names the selected server, not the connected one"
    );
    let list = read("src/ui/list.rs");
    assert!(
        list.contains("connected_index("),
        "src/ui/list.rs - the connected row is marked by the selection"
    );
    let settings = read("src/ui/settings.rs");
    assert!(
        settings.contains(".identity(self.st.current())"),
        "src/ui/settings.rs - the kill switch arms for the selected server, not the connected one"
    );
    let session = read("src/session.rs");
    assert!(
        session.contains("let arm_for = self.state.identity(self.st.current()).cloned();"),
        "src/session.rs - the network-move re-arm reads the selection, so after an import it \
         rebuilds the plan for a server the tunnel is not on"
    );
    assert!(
        session.contains("live = Some(srv.clone())"),
        "src/session.rs - the server the dial started with is not recorded, so nothing can tell \
         what is connected once the selection moves"
    );
}
