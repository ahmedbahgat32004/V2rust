//! What the package carries, and the digest each of those files must have.
//!
//! The package used to be assembled by hand from whatever was in the previous
//! one, which is how a notice describing v1.14.8 ended up inside a build pinning
//! v1.14.9 and a core that was neither. The files live in the repo now, the
//! manifest in `dist/PACKAGE-FILES.txt` records each one's size and sha256, and
//! this test is the door: a file that changes without the manifest changing with
//! it fails here, in the same commit, where a person can see why.

use std::fs;
use std::path::Path;

fn manifest() -> Vec<(String, u64, String)> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/PACKAGE-FILES.txt");
    let text = fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(path), Some(size), Some(digest)) = (parts.next(), parts.next(), parts.next()) else {
            panic!("a manifest line is not `path size sha256`: {line:?}");
        };
        out.push((
            path.to_string(),
            size.parse().unwrap_or_else(|_| panic!("not a size: {size:?}")),
            digest.to_string(),
        ));
    }
    out
}

fn digest(path: &Path) -> (u64, String) {
    v2rayrust::hashfile::measure(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_file_the_package_carries_matches_its_recorded_digest() {
    let rows = manifest();
    assert!(rows.len() >= 10, "the manifest holds only {} files", rows.len());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (rel, size, want) in rows {
        let p = root.join(&rel);
        assert!(p.is_file(), "{rel} is in the manifest and not in the tree");
        let (got_size, got) = digest(&p);
        assert_eq!(got_size, size, "{rel} changed size");
        assert_eq!(got, want, "{rel} changed digest: update dist/PACKAGE-FILES.txt in the same commit");
    }
}

#[test]
fn nothing_in_the_package_folder_is_missing_from_the_manifest() {
    let rows = manifest();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist");
    let mut found = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<String>, root: &Path) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out, root);
            } else {
                let rel = p.strip_prefix(root.parent().unwrap()).unwrap();
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    walk(&root, &mut found, &root);
    found.retain(|f| !f.ends_with("PACKAGE-FILES.txt"));
    for f in &found {
        assert!(
            rows.iter().any(|(rel, _, _)| rel == f),
            "{f} is in dist/ and not in the manifest, so nothing checks it"
        );
    }
}
