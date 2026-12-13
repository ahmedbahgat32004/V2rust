//! The document the user reads, checked against the tree it ships with.
//!
//! `README.txt` is in the package: it is the manual, and every release prepends
//! its own section to it. For twenty-five releases the file in the repo said
//! 1.112 while the package carried something else, and the packaged one is the
//! only file a person actually reads - and the file where a real host leaked
//! once. It lives here now, so the hostname gate covers it and a reviewer can
//! diff the artifact against the tag.

use std::path::Path;

fn readme() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.txt"))
        .expect("README.txt is part of the tree")
}

/// The first line names the version in `Cargo.toml`. That is the whole point:
/// a README that has drifted is a document that describes another program.
#[test]
fn the_readme_names_the_version_in_cargo_toml() {
    let text = readme();
    let first = text.lines().next().unwrap_or("");
    // 1.138.0 in Cargo.toml is "1.138" on the line: the patch zero is noise a
    // reader does not need, and the comparison trims it rather than the file
    let v = env!("CARGO_PKG_VERSION")
        .strip_suffix(".0")
        .unwrap_or(env!("CARGO_PKG_VERSION"));
    let want = format!("V2RayRust {v}");
    assert_eq!(first.trim(), want.trim(), "the README's first line is the version");
    // and the heading is underlined the way every section in it is
    let second = text.lines().nth(1).unwrap_or("");
    assert!(
        second.starts_with("====="),
        "the version line is underlined: {second:?}"
    );
}

/// No version line appears twice. The other two tests here pass on a document
/// that carries the same release twice - the first section still opens with the
/// version line, and there are still at least five sections - which is how a
/// package went out with one release written in it twice, an earlier draft under
/// the finished one. A reader who sees that has no reason to trust the rest.
#[test]
fn the_release_document_names_each_version_once() {
    let text = readme();
    let mut seen: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("V2RayRust ") {
            continue;
        }
        let version = line.trim_start_matches("V2RayRust ").trim().to_string();
        assert!(
            !seen.contains(&version),
            "version {version} is named twice in the release document"
        );
        seen.push(version);
    }
    assert!(seen.len() >= 5, "the document still holds the releases before it: {}", seen.len());
}

/// The newest section is not empty, and the file keeps the sections of the
/// releases before it: a release that prepends nothing is a release with no
/// note, and a release that replaces the file loses the history a person reads
/// when they wonder why something changed.
#[test]
fn the_readme_has_a_note_for_this_release_and_the_ones_before_it() {
    let text = readme();
    let sections: Vec<&str> = text.split("===============").collect();
    assert!(sections.len() >= 5, "the older sections are still there: {}", sections.len());
    // sections[0] is the title block, and its first line has to be the version
    // line: prepending last release's note under this release's version would
    // otherwise pass, because the version line would still be at the top
    let v = env!("CARGO_PKG_VERSION")
        .strip_suffix(".0")
        .unwrap_or(env!("CARGO_PKG_VERSION"));
    assert_eq!(
        sections[0].lines().next().unwrap_or("").trim(),
        format!("V2RayRust {v}"),
        "the first section opens with the version line"
    );
    // the newest note is the one after it
    let newest = sections[1];
    assert!(
        newest.lines().count() > 6,
        "the newest section says something: {newest:?}"
    );
    // the manual itself is at the end and is long
    let last = sections.last().unwrap_or(&"");
    assert!(last.lines().count() > 200, "the manual is still in the file: {}", last.lines().count());
}
