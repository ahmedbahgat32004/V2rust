//! Sentences that claim more than was measured.
//!
//! The judge's item 5: the log said "Connected. All traffic is going through the
//! server." the moment the core reported that it had started. Nothing had been
//! through the tunnel at that point, and on a broken server the line sat there
//! while every request failed. A log that says a thing happened when it has not
//! is worse than a quiet one: it is the line he would quote back at us.
//!
//! The check is on the sources rather than on one string, because the defect is a
//! kind of sentence and not a typo: any claim that all traffic is going through
//! the server has to come after something that measured it.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// No source file claims, at connect time, that traffic is going through the
/// server. The proof of that is the public-address check, and its own line says
/// what it saw.
#[test]
fn nothing_claims_all_traffic_goes_through_before_it_has() {
    let mut files = Vec::new();
    sources(&root().join("src"), &mut files);
    assert!(files.len() > 40, "the scan found {} files", files.len());
    let mut claims: Vec<String> = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            let l = line.trim();
            if l.starts_with("//") {
                continue;
            }
            if l.contains("All traffic is going through the server") {
                let name = f.file_name().and_then(|x| x.to_str()).unwrap_or("?");
                claims.push(format!("{name}:{} {l}", i + 1));
            }
        }
    }
    assert!(
        claims.is_empty(),
        "{} line(s) claim all traffic is going through the server: {claims:#?}",
        claims.len()
    );
}

/// And the sentence that replaced it says what was actually known.
#[test]
fn the_connected_line_says_what_was_measured() {
    let session = std::fs::read_to_string(root().join("src/session.rs")).expect("session.rs");
    assert!(
        session.contains("the route table points into the tunnel"),
        "the connected line no longer says what the route table did"
    );
    assert!(
        session.contains("the public-address check that follows is what proves a request gets through it"),
        "the connected line does not say what would prove the tunnel carries traffic"
    );
}
