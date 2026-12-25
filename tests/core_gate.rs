//! The three guards from the security review, checked where they can be checked
//! from a Linux runner.
//!
//! Each of these protects Windows-only code, so a behavioural test cannot reach it
//! here. What can be checked is the shape: that every path that runs the core goes
//! through the digest gate first, that no helper is started by a bare name, and
//! that the chip's decision is the honest one. A text guard fails loudly the day
//! someone adds a fourth way to run the core.

use std::fs;
use std::path::Path;

fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// Every function in core_proc that starts the core has to pass the gate first.
#[test]
fn every_run_of_the_core_goes_through_the_digest_gate() {
    let src = read("src/core_proc.rs");
    let mut checked = 0;
    for (name, body) in fns(&src) {
        if !body.contains("Command::new(core)") {
            continue;
        }
        let gated = body.contains("with_verified_core") || body.contains("verified_core(core)?");
        assert!(
            gated,
            "{name} runs the core without checking its digest first: a dropped sing-box.exe \
             would run as Administrator"
        );
        checked += 1;
    }
    assert!(checked >= 4, "expected the core to be run from at least four places, saw {checked}");
}

/// No helper is started by a name Windows would search for.
#[test]
fn no_helper_is_started_by_a_bare_name() {
    const HELPERS: [&str; 4] = ["powershell", "schtasks", "reg", "explorer"];
    let mut offenders: Vec<String> = Vec::new();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    collect(Path::new("src"), &mut files);
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_default();
        for line in text.lines() {
            let t = line.trim();
            if !t.contains("Command::new(") || t.starts_with("//") {
                continue;
            }
            for h in HELPERS {
                let bare = format!("Command::new(\"{h}\")");
                if t.contains(&bare) {
                    offenders.push(format!("{}: {t}", f.display()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "these start a helper by a name Windows resolves through the app's own directory, \
         which is user-writable: {offenders:#?}"
    );
}

/// The adapter library is checked before the core that loads it.
#[test]
fn the_adapter_library_is_checked_before_the_core_starts() {
    let src = read("src/core_proc.rs");
    let start = fns(&src)
        .into_iter()
        .find(|(n, _)| n == "start")
        .map(|(_, b)| b)
        .expect("start");
    let dll = start.find("verified_wintun").expect("start does not check wintun.dll");
    let run = start.find("Command::new(core)").expect("start does not run the core");
    assert!(dll < run, "wintun.dll is checked after the core has already been started");
}

/// Every `fn` in a source file, with its body: a simple brace count from the
/// signature to its closing brace. Enough for a text guard.
fn fns(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let at_fn = src[i..].starts_with("fn ") || src[i..].starts_with("pub fn ");
        if at_fn {
            let start = i;
            let mut name_end = i;
            while name_end < bytes.len() && bytes[name_end] != '(' {
                name_end += 1;
            }
            let name: String = bytes[start..name_end]
                .iter()
                .collect::<String>()
                .rsplit(' ')
                .next()
                .unwrap_or("")
                .to_string();
            let mut depth = 0i32;
            let mut j = name_end;
            let mut seen = false;
            while j < bytes.len() {
                match bytes[j] {
                    '{' => {
                        depth += 1;
                        seen = true;
                    }
                    '}' => {
                        depth -= 1;
                        if seen && depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            let body: String = bytes[start..j.min(bytes.len())].iter().collect();
            out.push((name, body));
            i = j;
        }
        i += 1;
    }
    out
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Green means the route table hands the tunnel the traffic, and nothing else.
///
/// The branch this guards reported the connection as up after eight seconds
/// because the adapter existed - true before any route is installed, and true for a
/// leftover adapter from an earlier run - so the window said Connected over a tunnel
/// that carried nothing. It is gone, and this fails the day it comes back in any
/// wording: no fallback that turns "the adapter is there" into "connected".
#[test]
fn nothing_reports_the_tunnel_up_on_the_adapter_alone() {
    let src = read("src/session.rs");
    for phrase in [
        "Reporting the connection as up",
        "read_tunnel(v2rayrust::vpn::TUN_NAME)\n                                .is_some()\n                                && self",
    ] {
        assert!(
            !src.contains(phrase),
            "the eight-second fallback that called a bare adapter Connected is back: {phrase}"
        );
    }
    // The decision itself is `flow::ready`, and the proof that a bare adapter
    // cannot turn it green is behavioural now: `flow::tests::the_eight_second_lie`
    // drives it, and the signature has no adapter and no elapsed time in it, so
    // the lie cannot come back without changing that signature. This gate only
    // holds the frame to asking that function and to handing it the route check.
    let at = src
        .find("v2rayrust::flow::ready(")
        .expect("the frame no longer asks flow::ready before it draws Connected");
    let body = &src[at.saturating_sub(900)..at];
    assert!(body.contains("tunnel_owns_default_route"), "the route check is gone from readiness");
    assert!(body.contains("socks_port"), "proxy mode's own port is gone from readiness");
}

/// A failed upgrade against the connected server is the amber state, not green.
#[test]
fn a_probe_that_fails_reaches_the_card() {
    let src = read("src/session.rs");
    let at = src.find("let found = self.hs_result").expect("the probe's answer is never read");
    let body = &src[at..(at + 1_600).min(src.len())];
    // The state the card draws comes from the verdict now, not from the shape of
    // the answer: "nothing to check" is its own case and must not mark the
    // tunnel. What the verdict means is proved in `probe::verdict_tests`; this
    // holds the wiring.
    assert!(body.contains("res.verdict()"), "the frame no longer asks the probe's verdict");
    assert!(
        body.contains("mark_after("),
        "the card's state is decided in the frame again instead of by probe::mark_after, where the case for nothing-to-check lives"
    );
    assert!(
        body.contains("self.tunnel_bad = after;"),
        "the frame no longer applies the mark the probe's verdict decided"
    );
    assert!(
        body.contains("nothing may be getting through it"),
        "a failed probe says nothing on screen"
    );
    assert!(
        body.contains("carrying traffic again"),
        "a good probe never clears the mark"
    );
}
