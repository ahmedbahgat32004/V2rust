//! What a share puts on the clipboard.
//!
//! A share is a set of servers handed to somebody else as text, so the text is
//! only the links: one per line, in the order the user sees them, nothing added
//! and nothing wrapped. The recipient pastes it into whatever they use, and a
//! line that is not a link would be a line they have to clean up.
//!
//! A server that cannot be written as a link is left out and counted, because a
//! share that silently drops one of five servers is worse than one that says it
//! dropped one.

use crate::link::{to_link, Server};

/// The links for these servers, one per line, and how many could not be written.
pub fn links(servers: &[Server]) -> (String, usize) {
    let mut lines: Vec<String> = Vec::with_capacity(servers.len());
    let mut skipped = 0usize;
    for s in servers {
        match to_link(s) {
            Ok(l) if !l.trim().is_empty() => lines.push(l),
            _ => skipped += 1,
        }
    }
    (lines.join("\n"), skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::parse_link;

    fn server(link: &str) -> Server {
        parse_link(link).expect("a link the app can read")
    }

    const A: &str = "vless://11111111-2222-3333-4444-555555555555@a.example.com:443?encryption=none&security=tls&type=tcp#Berlin-01";
    const B: &str = "vless://66666666-7777-8888-9999-000000000000@b.example.com:8443?encryption=none&security=tls&type=ws#Amsterdam-02";

    /// One link per line, in the order given, and nothing else: the recipient
    /// pastes this into an importer, so a stray blank line is a row they have to
    /// delete.
    #[test]
    fn a_share_is_the_links_one_per_line() {
        let (text, skipped) = links(&[server(A), server(B)]);
        assert_eq!(skipped, 0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].starts_with("vless://"), "{text}");
        assert!(lines[0].contains("a.example.com"), "the first stays first");
        assert!(lines[1].contains("b.example.com"));
        assert!(!text.ends_with('\n'), "no trailing blank line: {text:?}");
        assert!(!text.contains("\n\n"), "no blank line between them: {text:?}");
    }

    /// A server that cannot be written is left out and counted, never silently
    /// dropped. The case is a record whose protocol has no link form: the store
    /// is a plain file the user can edit, and a server saved from an older
    /// build keeps whatever protocol it was given. Every protocol this build
    /// can read is also one it can write, so the ordinary share skips nothing.
    #[test]
    fn a_server_that_cannot_be_written_is_counted() {
        let mut broken = server(A);
        broken.protocol = "hysteria2".to_string();
        broken.raw.clear();
        let (text, skipped) = links(&[broken, server(B)]);
        assert_eq!(skipped, 1, "one could not be written");
        assert_eq!(text.lines().count(), 1, "and one line is left: {text}");
        assert!(text.contains("b.example.com"));
    }

    /// The four protocols this build reads all come back as a link, so the skip
    /// count stays at zero for anything the user can actually add.
    #[test]
    fn every_protocol_the_app_can_read_can_be_shared() {
        for l in [
            A,
            B,
            "trojan://secret@c.example.com:443?security=tls&type=tcp#Cairo-03",
            "ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388#Suez-04",
        ] {
            let (text, skipped) = links(&[server(l)]);
            assert_eq!(skipped, 0, "{l} was skipped");
            assert!(text.starts_with("vless://") || text.starts_with("trojan://") || text.starts_with("ss://"), "{text}");
        }
    }

    #[test]
    fn nothing_selected_is_nothing_copied() {
        let (text, skipped) = links(&[]);
        assert_eq!(text, "");
        assert_eq!(skipped, 0);
    }
}
