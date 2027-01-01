//! The card's sentence, in the window's language, wrapped the way the card
//! draws it.
//!
//! Two defects this pins. The sentence was built in `src/design/state.rs` with
//! no call to `lang`, so the Arabic window's main card read English - the one
//! line a person looks at every time they connect. And the card drew it through
//! `arabic::shape` and a plain label, which shapes the whole sentence and then
//! lets the layout wrap it from the left: the defect 1.187 fixed for paragraphs,
//! still live on the card. Both are measured here rather than assumed.

#![cfg(not(windows))]

use v2rayrust::design::state::{self, Flags, Phase};
use v2rayrust::fonts;
use v2rayrust::lang::{self, Lang};

fn states() -> Vec<(&'static str, Flags)> {
    vec![
        ("idle", Flags::default()),
        (
            "connecting",
            Flags {
                phase: Some(Phase::Connecting),
                server_name: "Berlin-02".into(),
                connecting_secs: 4,
                ..Default::default()
            },
        ),
        (
            "connected",
            Flags {
                phase: Some(Phase::Connected),
                server_name: "Berlin-02".into(),
                latency_ms: Some(42),
                exit_ip: Some("185.244.10.7".into()),
                exit_cc: Some("DE".into()),
                ..Default::default()
            },
        ),
        (
            "dropped",
            Flags {
                phase: Some(Phase::Connected),
                dropped: Some((5, 2, 10)),
                ..Default::default()
            },
        ),
        ("protected", Flags { protected_servers: 2, ..Default::default() }),
        ("protected one", Flags { protected_servers: 1, ..Default::default() }),
        ("proxy only", Flags { proxy_mode: true, vpn_only_settings: true, ..Default::default() }),
        ("core missing", Flags { core_missing: true, ..Default::default() }),
        ("refused", Flags { config_refused: true, ..Default::default() }),
        (
            "kill switch not blocking",
            Flags {
                phase: Some(Phase::Connected),
                kill_switch_on: true,
                ..Default::default()
            },
        ),
        (
            "holding",
            Flags {
                phase: Some(Phase::Connected),
                kill_switch_on: true,
                kill_switch_in_force: true,
                holding: true,
                ..Default::default()
            },
        ),
    ]
}

/// The window's language is one process-wide flag, and the two tests here both
/// set it: run in parallel, one reads English because the other just put it
/// back. This is the lock they both take.
static LANG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{FE70}'..='\u{FEFF}').contains(&c))
}

/// The window's language, both ways round: Arabic in Arabic, and the same
/// English it said before, so translating it did not quietly change the words.
#[test]
fn the_card_speaks_the_windows_language() {
    let _lock = lang_lock();
    lang::set(Lang::Arabic);
    let arabic: Vec<(&str, String)> = states()
        .into_iter()
        .map(|(n, f)| (n, state::status(&f).text))
        .collect();
    lang::set(Lang::English);
    let english: Vec<(&str, String)> = states()
        .into_iter()
        .map(|(n, f)| (n, state::status(&f).text))
        .collect();
    lang::set(Lang::Arabic);

    for ((name, a), (_, e)) in arabic.iter().zip(english.iter()) {
        assert!(has_arabic(a), "{name}: the Arabic window says {a:?}");
        assert!(!has_arabic(e), "{name}: the English window says {e:?}");
        assert_ne!(a, e, "{name}: the two languages say the same thing");
    }
    // the sentence the card shows when nothing is wrong, spelled out
    let idle = arabic.iter().find(|(n, _)| *n == "idle").map(|(_, t)| t.clone()).unwrap();
    assert_eq!(idle, lang::ar("Not connected"), "the idle card is the table's own sentence");

    // and the buttons beside it
    for a in [
        state::Action::Connect,
        state::Action::Disconnect,
        state::Action::Test,
        state::Action::Why,
        state::Action::Retry,
        state::Action::TurnOff,
        state::Action::ShowThem,
        state::Action::Remove,
        state::Action::CopyDetails,
        state::Action::LocateCore,
    ] {
        let label = lang::tr_any(a.label());
        assert!(
            has_arabic(label),
            "the button {:?} says {label:?} in the Arabic window",
            a.label()
        );
    }
    lang::set(Lang::English);
}

/// The same sweep the Android app got: every long sentence the card can draw,
/// wrapped at the narrowest width a card gets, asked where its first and last
/// words landed.
#[test]
fn every_card_sentence_reads_top_to_bottom_at_a_cards_width() {
    let _lock = lang_lock();
    lang::set(Lang::Arabic);
    let ctx = egui::Context::default();
    ctx.set_fonts(fonts::definitions(fonts::BUNDLED.id));
    let _ = ctx.run(Default::default(), |_| {});
    let font = egui::FontId::proportional(12.0);
    let mut wrapped = 0;
    let mut worst: Vec<String> = Vec::new();
    for (name, f) in states() {
        let text = state::status(&f).text;
        for width in [388.0f32, 340.0, 300.0] {
            let mut measure = |s: &str| {
                ctx.fonts(|m| {
                    m.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                })
            };
            let out = v2rayrust::arabic::shape_wrapped(&text, width, &mut measure);
            let lines: Vec<&str> = out.split('\n').collect();
            if lines.len() < 2 {
                continue;
            }
            wrapped += 1;
            let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
            let first = v2rayrust::arabic::shape(words[0]).to_string();
            let last = v2rayrust::arabic::shape(words[words.len() - 1]).to_string();
            let ok = lines[0].contains(&first) && lines[lines.len() - 1].contains(&last);
            if !ok {
                worst.push(format!(
                    "{name} at {width:.0} px: first word on the first line: {}, last word on the last line: {}",
                    lines[0].contains(&first),
                    lines[lines.len() - 1].contains(&last)
                ));
            }
        }
    }
    // The premise, measured the same way: the path the card used before this
    // change - shape the whole sentence, then let the layout wrap it - puts the
    // first word off the first line. If this reads zero the check above proves
    // nothing, because it would pass on the broken code too.
    let mut broken = 0;
    for (name, f) in states() {
        let text = state::status(&f).text;
        let shaped = v2rayrust::arabic::shape(&text).to_string();
        let mut line = String::new();
        let mut lines: Vec<String> = Vec::new();
        for word in shaped.split(' ') {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            let w = ctx.fonts(|m| {
                m.layout_no_wrap(cand.clone(), font.clone(), egui::Color32::WHITE).size().x
            });
            if !line.is_empty() && w > 300.0 {
                lines.push(line);
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        lines.push(line);
        if lines.len() < 2 {
            continue;
        }
        let words: Vec<&str> = text.split(' ').filter(|x| !x.is_empty()).collect();
        let first = v2rayrust::arabic::shape(words[0]).to_string();
        if !lines[0].contains(&first) {
            broken += 1;
        }
        let _ = name;
    }
    assert!(wrapped > 6, "only {wrapped} sentences wrapped, so this proves little");
    assert!(
        broken > 0,
        "the broken path passes this check too, so the check proves nothing"
    );
    assert!(worst.is_empty(), "{worst:#?}");
    lang::set(Lang::English);
}

/// The card's sentence is shaped when it is drawn, and nothing in it is left as
/// isolated letters.
///
/// The status sentence is built with `trf_plain`, and the card draws it through
/// the shaper. A shaped argument inside a plain template makes the finished
/// sentence look already-shaped to the shaper, which then skips it and leaves
/// the rest of the words unjoined - the defect that turned the DNS line on the
/// Settings page into a smear. The card is the one line a person reads every
/// time they connect, so it gets the same check.
#[test]
fn no_card_sentence_reaches_the_painter_unjoined() {
    let _lock = lang_lock();
    lang::set(Lang::Arabic);
    let mut bad: Vec<String> = Vec::new();
    for (name, f) in states() {
        let text = state::status(&f).text;
        let drawn = v2rayrust::arabic::shape(&text).to_string();
        let base: String = drawn
            .chars()
            .filter(|c| matches!(*c as u32, 0x0621..=0x063F | 0x0641..=0x064A))
            .collect();
        if !base.is_empty() {
            bad.push(format!("{name}: {}", drawn.chars().take(50).collect::<String>()));
        }
    }
    assert!(
        bad.is_empty(),
        "{} card sentence(s) would be drawn unjoined: {bad:?}",
        bad.len()
    );
    lang::set(Lang::Arabic);
}
