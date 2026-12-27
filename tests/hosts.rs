//! No real hostname reaches a public file.
//!
//! This repo is public, and it has already shipped one real server address and
//! one real uuid in a test fixture - twice, in two branches, and in every source
//! zip published after the first of them. A fixture that looks like a real host
//! is a real host: the value works, so copying it from a config "just to have a
//! realistic example" leaks the config.
//!
//! So every hostname-shaped token in a tracked source file has to be on the
//! list below: example hosts, documentation hosts, the public infrastructure
//! this project actually talks about. Anything else fails the test, and the
//! failure names the file and line and the *shape* of the token - never the
//! token, because a failing test's output is a public CI log and the whole point
//! is that this value is not public.
//!
//! What this is, exactly: a guard against the common shape, not a proof. It
//! finds a host by its last label, and the list of last labels is the ones this
//! project has used or could plausibly use - not the public suffix list. A host
//! under a country code or a suffix not on it passes, a host written without a
//! dot at all passes, and an address written as four numbers passes. It also
//! only reads what a person writes: a host split across two string literals, or
//! encoded, is not seen. Its job is to catch the mistake that already happened
//! twice - a working config pasted into a fixture - and it does catch that. It
//! is not a reason to relax about what goes into a file.
//!
//! Where it looks: in a code file, inside quotes and after `//`, because code
//! itself is field accesses. In a prose or data file - README, .md, .txt, .json,
//! .yml, .toml, .csv - every line whole, because the line that leaked in 1.98
//! was a sentence in a README with no quotes and no comment marker near it.

use std::path::{Path, PathBuf};

/// Hosts a file in this repo may name. Suffix match, so `cdn.example.com` is
/// covered by `example.com`, and `docs.rs` covers nothing else.
const ALLOWED: &[&str] = &[
    // the only hosts a fixture may use
    "example.com",
    "example.org",
    "example.net",
    "example.edu",
    "test.invalid",
    "localhost",
    "127.0.0.1",
    // the project, its documentation and the crates it uses
    "github.com",
    "githubusercontent.com",
    "docs.rs",
    "crates.io",
    "rust-lang.org",
    "mozilla.org",
    "w3.org",
    "whatwg.org",
    "unicode.org",
    "ietf.org",
    "rfc-editor.org",
    "iana.org",
    "json.org",
    "openssl.org",
    "golang.org",
    "go.dev",
    "kernel.org",
    "gnu.org",
    "llvm.org",
    "mingw.org",
    "msys2.org",
    "python.org",
    "debian.org",
    "ubuntu.com",
    "archlinux.org",
    "freedesktop.org",
    "sourceforge.net",
    "sqlite.org",
    "zlib.net",
    // sing-box, its rule sets and the projects it documents
    "sing-box.app",
    "sagernet.org",
    "xtls.github.io",
    "v2fly.org",
    "sing-box.sagernet.org",
    // the notice names where the bundled adapter library comes from, and it has
    // to: a notice that does not say where the code came from is not a notice
    "wintun.net",
    // what the app talks to at run time, and the public resolvers it names
    "cloudflare.com",
    "cloudflare-dns.com",
    "quad9.net",
    "cachefly.net",
    "gstatic.com",
    "ytimg.com",
    "google.com",
    "1.1.1.1",
    "8.8.8.8",
    // the bidi-override example in fields.rs: "evil.com" written right to left
    // so it reads as its mirror, which is the whole point of that test
    "evil.com",
    "moc.live",
    // the address-check services the app asks on purpose
    "country.is",
    "ipwho.is",
    "ipinfo.io",
    // the IPv4-only services the public-address read falls back to when IPv6
    // is off: a host with no AAAA record is what makes the answer IPv4
    "icanhazip.com",
    "ipify.org",
    // vendors whose names appear in comments about the platform
    "microsoft.com",
    "windows.com",
    "apache.org",
    "oracle.com",
    "intel.com",
    "nvidia.com",
    "amd.com",
    "adobe.com",
    "jetbrains.com",
    "catppuccin.com",
    "lucide.dev",
    "nerdfonts.com",
    "fontawesome.com",
];

/// File extensions that make a dotted token a file name rather than a host.
const FILE_EXT: &[&str] = &[
    "rs", "toml", "md", "txt", "json", "yml", "yaml", "sh", "bat", "java", "exe", "dll", "zip",
    "png", "ttf", "ico", "svg", "rc", "lock", "in", "pdb", "wav", "mp4", "log", "bak", "tmp",
    "mod", "sys", "inf", "c", "h", "cpp", "hpp", "py", "js", "ts", "html", "css", "xml", "csv",
    "dat", "bin", "o", "lib", "a", "rlib", "rgba", "otf", "woff", "woff2", "pdf", "map", "profraw",
];

/// The source files this rule covers: everything a person reads or builds from.
fn covered(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            // .git and the build output are not the repo a person reads, and
            // .github is: the workflows name hosts too
            if name == ".git" || name == "target" || name == "tmp" || name == "node_modules" {
                continue;
            }
            covered(&p, out);
            continue;
        }
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if FILE_EXT.contains(&ext.as_str()) || matches!(ext.as_str(), "yml" | "yaml" | "toml") {
            out.push(p);
        }
    }
}

/// The parts of a line that can hold a host: the inside of a string literal and
/// the tail of a comment. Code is left out, because `rect.top`, `p.bg` and
/// `ENDED.store(true)` are field accesses and calls and there are thousands of
/// them - and because a leaked host is never in the code, it is in a fixture, a
/// link or a note.
fn regions(line: &str) -> Vec<String> {
    #[derive(PartialEq)]
    enum S {
        Code,
        Double,
        Single,
        Comment,
    }
    let mut state = S::Code;
    let mut cur = String::new();
    let mut out = Vec::new();
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match state {
            S::Code => match c {
                '"' => state = S::Double,
                '\'' => state = S::Single,
                '/' if it.peek() == Some(&'/') => state = S::Comment,
                _ => {}
            },
            S::Double => {
                if c == '\\' {
                    it.next();
                } else if c == '"' {
                    out.push(std::mem::take(&mut cur));
                    state = S::Code;
                } else {
                    cur.push(c);
                }
            }
            S::Single => {
                if c == '\\' {
                    it.next();
                } else if c == '\'' {
                    out.push(std::mem::take(&mut cur));
                    state = S::Code;
                } else {
                    cur.push(c);
                }
            }
            S::Comment => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The hostname-shaped tokens in one piece of text, lowercased.
fn tokens_in(text: &str, out: &mut Vec<String>) {
    let mut tok = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
            tok.push(c);
            continue;
        }
        let t = tok.trim_matches('.').to_lowercase();
        if is_host(&t) {
            out.push(t);
        }
        tok.clear();
    }
}

/// The hostname-shaped tokens in one line of code: inside quotes, and after a
/// `//`. Code itself is left out because `rect.top`, `p.on_accent` and
/// `ENDED.store` are field accesses and calls, and there are thousands of them.
fn hosts_in(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for region in regions(line) {
        tokens_in(&region, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// The hostname-shaped tokens in one line of prose or data: the whole line, no
/// matter how it is written. This is the shape that leaked in 1.98 - a README
/// line naming a server and its address in a sentence, with no quotes and no
/// comment marker anywhere near it, which the quoted-text scan above cannot see.
fn hosts_in_prose(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    tokens_in(line, &mut out);
    out.sort();
    out.dedup();
    out
}

/// Whether this file is prose or data rather than code. A file that is not code
/// has no expressions in it, so every line is scanned whole; a code file is
/// scanned where a value is written, because a field access is not a host.
fn is_prose(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase();
    matches!(ext.as_str(), "md" | "txt" | "json" | "yml" | "yaml" | "toml" | "csv")
}

/// The endings a real host can have. A dotted token that ends in something else
/// is a package path, a method chain or a field name - `self.st.servers`,
/// `com.v2rust.client.Builder` - and those are everywhere in this tree, so the
/// rule starts from the ending rather than from the dots.
const TLD: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "xyz", "top", "site", "online", "shop", "info",
    "biz", "me", "cc", "co", "tv", "ws", "eu", "ru", "ir", "sa", "ae", "eg", "de", "nl", "fr",
    "uk", "us", "ca", "au", "jp", "cn", "hk", "sg", "tr", "in", "bond", "club", "space", "live",
    "link", "icu", "vip", "fun", "store", "tech", "world", "life", "pro", "asia", "mobi", "be",
    "it", "es", "pl", "se", "no", "fi", "dk", "ch", "at", "cz", "gr", "pt", "ro", "il", "my",
    "ph", "vn", "th", "id", "kr", "tw", "mx", "br", "ar", "cl", "za", "ng", "ke", "ma", "dz",
    "tn", "jo", "lb", "iq", "kw", "qa", "bh", "om", "ye", "sd", "ps", "sy", "ly", "pk", "bd",
    "lk", "np", "kz", "uz", "az", "ge", "am", "by", "ua", "md", "bg", "hr", "si", "sk",
    "hu", "lt", "lv", "ee", "is", "ie", "lu", "mc", "mt", "cy", "al", "mk", "ba",
];

fn is_host(t: &str) -> bool {
    if t.len() < 4 || t.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = t.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    if labels.iter().any(|l| l.is_empty() || l.len() > 63) {
        return false;
    }
    // a version or an address, not a host
    if labels.iter().any(|l| l.chars().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let tld = labels[labels.len() - 1];
    if !TLD.contains(&tld) {
        return false;
    }
    // a field access, not a host: no real two-label host starts with one
    // character, and `d.site` is a struct field
    if labels.len() == 2 && labels[0].len() < 2 {
        return false;
    }
    // and every label has to look like a label: letters, digits and dashes
    labels
        .iter()
        .all(|l| l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

/// Whether this token is a file this repo actually has, named at the root:
/// `BUILD.md` in a sentence is a document here, and reading it as a host under
/// Moldova's country code is noise that teaches everyone to ignore the test.
///
/// The test is the file, not a list of extensions. Excluding extensions
/// wholesale would hide `vpn.example.md`, `sub.provider.in` and anything under
/// `.zip`, and `.in` and `.py` are real provider endings, not exotic ones.
fn is_a_file_here(root_names: &std::collections::HashSet<String>, token: &str) -> bool {
    !token.contains('/') && root_names.contains(&token.to_lowercase())
}

/// The names at the root, lowercased: the token a line yields is lowercased
/// before it is compared, so `BUILD.md` and `build.md` have to match the same
/// file on a case-sensitive filesystem.
fn root_file_names(root: &Path) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for e in entries.flatten() {
            if e.path().is_file() {
                out.insert(e.file_name().to_string_lossy().to_lowercase());
            }
        }
    }
    out
}

fn allowed(host: &str) -> bool {
    ALLOWED.iter().any(|a| host == *a || host.ends_with(&format!(".{a}")))
}

/// What a failure says about a token without printing it.
fn shape(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels[labels.len() - 1];
    format!("{} label(s), ending .{tld}, longest label {} characters", labels.len(), labels.iter().map(|l| l.len()).max().unwrap_or(0))
}

/// The one file allowed to name a host that is not on the list: this one, which
/// has to hold the shapes it is testing. The test asserts the list stays this
/// short, so an exemption cannot be added quietly.
const EXEMPT: &[&str] = &["tests/hosts.rs"];

/// Text of a crate we copied as published, whose hosts are not ours to answer
/// for: eframe's own source, its manifest and its README name the egui project,
/// its docs and its site. Listed by exact path, and a path ending in a slash is
/// a prefix, so the files we did write in that folder - the patch and its note -
/// are still scanned. Nothing of ours may be added here: this is the one place
/// where a host is allowed because we did not write the line.
const UPSTREAM_TEXT: &[&str] = &[
    "vendor/eframe/Cargo.toml",
    "vendor/eframe/README.md",
    "vendor/eframe/src/",
    // The licence texts the package carries, copied verbatim from the projects
    // they belong to. A licence that had its URLs edited out would not be the
    // licence, and editing one is not ours to do.
    "dist/licenses/",
];

/// Whether this path is text of a crate we copied as published.
fn upstream_text(rel: &str) -> bool {
    UPSTREAM_TEXT
        .iter()
        .any(|p| rel == *p || (p.ends_with('/') && rel.starts_with(p)))
}

/// A file's path below the root, with forward slashes whatever the platform
/// puts between folders, so a name written in a list here means the same thing
/// everywhere the test runs.
fn rel_slash(root: &Path, f: &Path) -> String {
    f.strip_prefix(root)
        .unwrap_or(f)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Every host in these files that is not on the allowlist, as lines that name
/// the file, the line and the shape - never the token.
fn offenders(root: &Path, files: &[PathBuf], exempt: &[&str]) -> Vec<String> {
    let mut red: Vec<String> = Vec::new();
    let root_names = root_file_names(root);
    for f in files {
        // forward slashes on every platform: display() writes tests\hosts.rs on
        // Windows, which never equals the "tests/hosts.rs" in the list, and the
        // exemption then silently stops applying
        let rel = rel_slash(root, f);
        if exempt.contains(&rel.as_str()) || upstream_text(&rel) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let prose = is_prose(f);
        for (i, line) in text.lines().enumerate() {
            let found = if prose { hosts_in_prose(line) } else { hosts_in(line) };
            for host in found {
                if allowed(&host) || is_a_file_here(&root_names, &host) {
                    continue;
                }
                let rel = f.strip_prefix(root).unwrap_or(f);
                // the token itself is never printed: this output is a public
                // log, and the value that fails is by definition not public
                red.push(format!(
                    "{}:{} a hostname that is not on the list ({})",
                    rel.display(),
                    i + 1,
                    shape(&host)
                ));
            }
        }
    }
    red
}

#[test]
fn no_real_hostname_is_in_a_tracked_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    covered(root, &mut files);
    assert!(files.len() > 30, "the walk found only {} files", files.len());
    assert_eq!(EXEMPT.len(), 1, "the exemption list is meant to hold one file");
    let red = offenders(root, &files, EXEMPT);
    assert!(
        red.is_empty(),
        "{} hostname(s) in tracked files are not on the allowlist in this test. \
         A fixture uses example.com; a real host is a leak, and the whole point \
         of this test is that the value is not printed here:\n{}",
        red.len(),
        red.join("\n")
    );
}

#[cfg(test)]
mod self_tests {
    use super::*;

    /// The rule sees a host in a link, in JSON, in a comment and in a URL, and
    /// does not see a version, a file name, an IP or a Rust path.
    #[test]
    fn it_tells_a_host_from_everything_else() {
        assert_eq!(
            hosts_in("let l = \"vless://x@a.example.com:443\";"),
            vec!["a.example.com"]
        );
        assert_eq!(hosts_in("\"server\": \"203.0.113.9\","), Vec::<String>::new());
        assert_eq!(hosts_in("version 1.2.3 of sing-box"), Vec::<String>::new());
        assert_eq!(hosts_in("open src/design/apps.rs now"), Vec::<String>::new());
        // a field access or a call is code, not a host
        assert_eq!(hosts_in("let r = rect.top;"), Vec::<String>::new());
        assert_eq!(hosts_in("ENDED.store(true, Ordering::SeqCst);"), Vec::<String>::new());
        assert_eq!(
            hosts_in("// see https://crates.io/crates/egui"),
            vec!["crates.io"]
        );
        // .rs is a file extension here, so a documentation host with that ending
        // is not seen as a host at all - the cost of the rule, and it is the
        // ending the allowlist covers anyway
        assert_eq!(hosts_in("// see https://docs.rs/egui"), Vec::<String>::new());
        assert_eq!(hosts_in("// a note about something.bond"), vec!["something.bond"]);
        assert!(allowed("cdn.example.com"));
        assert!(allowed("example.com"));
        assert!(!allowed("something.bond"));
        assert!(!allowed("example.com.evil.net"), "a suffix has to be the end");
    }

    /// The line that leaked in 1.98's README, in its real shape: a sentence
    /// naming the server and its address, with no quotes and no comment marker.
    /// Planted in a prose file, the scan has to see it - and a code file with the
    /// same host inside a comment has to keep being seen too.
    #[test]
    fn the_shape_that_leaked_in_a_readme_is_caught() {
        let dir = std::env::temp_dir().join(format!("v2r-hosts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // the shape: prose, a name, a host, an address, no quoting anywhere
        let planted = dir.join("README.md");
        std::fs::write(
            &planted,
            "server: de2.vpncorp.net is 203.0.113.9 (looked up before connecting\n",
        )
        .unwrap();
        let code = dir.join("note.rs");
        std::fs::write(&code, "// the server de2.vpncorp.net\nlet x = 1;\n").unwrap();
        let files = vec![planted.clone(), code.clone()];
        let red = offenders(&dir, &files, &[]);
        assert_eq!(red.len(), 2, "{red:#?}");
        assert!(red[0].starts_with("README.md:1 "), "{}", red[0]);
        assert!(red[1].starts_with("note.rs:1 "), "{}", red[1]);
        // the value itself never reaches the output
        assert!(!red.join("\n").contains("vpncorp"), "{red:#?}");
        // and the field accesses a whole-line scan would trip over stay quiet
        assert_eq!(hosts_in("let r = rect.top;"), Vec::<String>::new());
        assert_eq!(hosts_in_prose("a value of 0.5 and 1.2.3"), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file name in a sentence is not a host, and a host under the same ending
    /// still is. `BUILD.md` is a document this repo has, so it is silent;
    /// `vpn.example.md` is not a file here, so it is a host under Moldova's
    /// country code and the test has to say so. The old rule excluded the whole
    /// `.md` ending, which also hid every real host written that way.
    #[test]
    fn a_file_name_is_not_a_host_and_a_host_under_the_same_ending_still_is() {
        let dir = std::env::temp_dir().join(format!("v2r-hosts-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // the two files the rule is allowed to recognise, at the root
        std::fs::write(dir.join("BUILD.md"), b"# build").unwrap();
        std::fs::write(dir.join("README.txt"), b"readme").unwrap();
        let planted = dir.join("notes.md");
        std::fs::write(
            &planted,
            "the recipe is in BUILD.md and the readme is README.txt\n\
             server: vpn.example.md is 203.0.113.9 (looked up before connecting\n\
             and sub.provider.in and node.example.py are hosts too\n",
        )
        .unwrap();
        let red = offenders(&dir, &[planted], &[]);
        // vpn.example.md on line 2, sub.provider.in on line 3; node.example.py
        // is not a host because `py` is not an ending this rule knows
        assert_eq!(red.len(), 2, "{red:#?}");
        // the file names stay silent, the hosts do not
        assert!(red.iter().all(|r| !r.contains("BUILD") && !r.contains("README")), "{red:#?}");
        assert_eq!(red.iter().filter(|r| r.starts_with("notes.md:2 ")).count(), 1, "{red:#?}");
        assert_eq!(red.iter().filter(|r| r.starts_with("notes.md:3 ")).count(), 1, "{red:#?}");
        // and the shape is all that is printed, never the value
        assert!(!red.join("\n").contains("provider"), "{red:#?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A failure never carries the value: this is the property that makes the
    /// test safe to read in a public log.
    #[test]
    fn the_shape_of_a_failure_holds_no_value() {
        let s = shape("a.something.bond");
        assert!(!s.contains("something"), "{s}");
        assert!(s.contains(".bond"), "{s}");
    }
}

/// The upstream allowance covers the crate we copied and nothing we wrote
/// beside it: the patch and its note live in the same folder and stay scanned.
#[test]
fn the_upstream_allowance_does_not_cover_our_own_files_beside_it() {
    assert!(upstream_text("vendor/eframe/src/lib.rs"));
    assert!(upstream_text("vendor/eframe/src/native/run.rs"));
    assert!(upstream_text("vendor/eframe/Cargo.toml"));
    assert!(upstream_text("vendor/eframe/README.md"));
    assert!(!upstream_text("vendor/eframe/V2RAYRUST-PATCH.md"));
    assert!(!upstream_text("vendor/eframe/v2rayrust.patch"));
    assert!(!upstream_text("vendor/eframe/src"));
    assert!(!upstream_text("src/ui/mod.rs"));
}
