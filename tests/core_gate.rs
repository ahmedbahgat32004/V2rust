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
