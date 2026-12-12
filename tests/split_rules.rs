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

/// Rule 2.6 of the 1.66 brief, as a test rather than a habit: no source file
/// may hold an Arabic codepoint until the Arabic sprint ships a font and
/// shaping. The bundled fonts carry none, so such a string draws as boxes.
#[test]
fn no_source_file_contains_arabic_codepoints() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut offenders = Vec::new();
    let mut walk = vec![root];
    while let Some(dir) = walk.pop() {
        for e in std::fs::read_dir(&dir).expect("readable directory").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk.push(p);
                continue;
            }
            if p.extension().and_then(|x| x.to_str()) != Some("rs") {
                continue;
            }
            // test code may hold a fixture with Arabic in it, because a
            // subscription's own title can be Arabic; what the window draws is
            // the code above `#[cfg(test)]`
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let shipped = match text.find("#[cfg(test)]") {
                Some(i) => text[..i].to_string(),
                None => text.clone(),
            };
            if shipped.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)) {
                offenders.push(p.display().to_string());
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "these files hold Arabic codepoints the bundled fonts cannot draw: {offenders:?}"
    );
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
