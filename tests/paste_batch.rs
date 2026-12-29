//! Pasting a batch of links, the way he pastes one.
//!
//! He pasted about twenty `vless://` links into the add dialog and nothing was
//! added. The dialog split the text on lines and parsed each line: one link
//! wrapped across two lines by the client it was copied from became two
//! fragments that both failed, and a block in which that happened to every link
//! came back empty - so the dialog fell through to "this is not a subscription"
//! and he lost the lot.
//!
//! What these tests hold: every link is parsed on its own, a wrapped link is
//! put back together, and a link that cannot be read costs only itself.

use v2rayrust::sub::{batch_summary, candidates, parse_candidates};
use v2rayrust::vpn::Mode;

fn link(i: usize) -> String {
    format!(
        "vless://11111111-2222-3333-4444-5555555555{i:02}@ams{i}.example.net:443?encryption=none&security=tls&sni=ams{i}.example.net&type=ws&host=ams{i}.example.net&path=%2Fws&fp=chrome#Amsterdam-{i}"
    )
}

/// Twenty-one links with two broken in the middle: the nineteen good ones come
/// in, and the two bad ones are named with the line they were on.
#[test]
fn two_bad_links_cost_two_links_not_the_batch() {
    let mut block = Vec::new();
    for i in 0..21 {
        if i == 6 {
            block.push("vless://broken".to_string());
        } else if i == 14 {
            block.push("vless://also broken".to_string());
        } else {
            block.push(link(i));
        }
    }
    let text = block.join("\n");
    let (kept, skipped) = parse_candidates(&text);
    assert_eq!(kept.len(), 19, "nineteen of the twenty-one should be servers");
    assert_eq!(skipped.len(), 2, "both bad lines should be reported: {skipped:?}");
    assert_eq!(skipped[0].0, 7, "the first bad line is line 7 of the paste");
    assert_eq!(skipped[1].0, 15, "the second is line 15");
    for (_, why) in &skipped {
        assert!(!why.trim().is_empty(), "a skipped line has to say why");
    }
    let (kept, refused) = v2rayrust::vpn::usable(kept, Mode::Vpn);
    assert_eq!(kept.len(), 19);
    assert!(refused.is_empty());
    let said = batch_summary(kept.len(), &skipped);
    assert!(said.contains("19"), "the line says how many came in: {said}");
    assert!(said.contains("2"), "and how many did not: {said}");
    assert!(said.contains('7') && said.contains("15"), "and which lines: {said}");
}

/// The same block from a Windows clipboard.
#[test]
fn crlf_is_the_same_block() {
    let text: Vec<String> = (0..20).map(link).collect();
    let (kept, skipped) = parse_candidates(&text.join("\r\n"));
    assert_eq!(kept.len(), 20, "CRLF is still one link per line");
    assert!(skipped.is_empty());
}

/// And with the blank lines a chat leaves between links.
#[test]
fn blank_lines_between_links_are_ignored() {
    let text: Vec<String> = (0..20).map(link).collect();
    let (kept, skipped) = parse_candidates(&text.join("\n\n"));
    assert_eq!(kept.len(), 20);
    assert!(skipped.is_empty());
}

/// The case that cost him the batch: a client wrapped every link at the window
/// width, so every URI arrives in two pieces.
#[test]
fn a_link_wrapped_across_two_lines_is_one_link() {
    let text: Vec<String> = (0..20)
        .map(|i| {
            let l = link(i);
            let (a, b) = l.split_at(60);
            format!("{a}\n{b}")
        })
        .collect();
    let joined = text.join("\n");
    let (kept, skipped) = parse_candidates(&joined);
    assert!(
        skipped.is_empty(),
        "a wrapped link is not a bad link: {skipped:?}"
    );
    assert_eq!(kept.len(), 20, "all twenty are servers, not forty fragments");
    assert!(kept.iter().all(|s| s.name.contains("Amsterdam")), "the names survive the wrap");
}

/// A whole block on one line, separated by spaces, is still twenty links.
#[test]
fn a_block_on_one_line_is_still_a_block() {
    let text: Vec<String> = (0..20).map(link).collect();
    let joined = text.join(" ");
    assert_eq!(candidates(&joined).len(), 20);
    let (kept, skipped) = parse_candidates(&joined);
    assert_eq!(kept.len(), 20);
    assert!(skipped.is_empty());
}

/// A block with nothing readable in it says so, and says why for each line,
/// rather than "nothing usable was found".
#[test]
fn a_block_with_nothing_readable_names_every_line() {
    let text = "hello\nvless://broken\nworld";
    let (kept, skipped) = parse_candidates(text);
    assert!(kept.is_empty());
    assert_eq!(skipped.len(), 1, "only the line that looked like a link is named");
    let said = batch_summary(0, &skipped);
    assert!(said.contains('2'), "the line number is in the sentence: {said}");
}
