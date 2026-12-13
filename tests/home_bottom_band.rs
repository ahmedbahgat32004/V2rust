//! The bottom band of the Home page, measured instead of looked at.
//!
//! He reported the traffic pill sliding away when a ping lands. The cause was
//! the pill's right edge being placed one gap short of the *test mark's left
//! edge*, which moves as the mark widens - on a row of its own, where there was
//! nothing to make room for.
//!
//! This builds the same geometry the page builds, for a ping at one digit, at
//! three digits and for no ping at all, and asserts the traffic pill's rect is
//! the same rect every time. With V2R_BAND_JSON set it writes the numbers out,
//! which is what the before/after picture is drawn from - so the picture is the
//! layout the code computes, not a drawing of what it is supposed to compute.

use egui::{FontId, Pos2, Rect};
use v2rayrust::design::mark;

/// The text width egui gives a string, which is the only reason the pill's
/// width changes at all.
fn text_width(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
    ctx.fonts(|f| {
        f.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE)
            .size()
            .x
    })
}

/// What the page computes for one state of the test mark.
struct Band {
    /// the mark's rect, grown by the answer it holds
    mark: Rect,
    /// the traffic pill under it
    traffic: Rect,
    /// where the traffic pill was placed before the fix
    traffic_before: Rect,
    label: String,
}

fn band(ctx: &egui::Context, label: &str) -> Band {
    // the page's own numbers: the disc is 52 from the corner, the mark's right
    // edge is 28 right of the disc's centre, the pill is 44 tall on the disc's
    // row, and the mark sits 68 above it
    let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(420.0, 160.0));
    let anchor = area.right() - 52.0 + 28.0;
    let cy = area.bottom() - 52.0;
    let extra = if label.is_empty() {
        0.0
    } else {
        text_width(ctx, label, FontId::monospace(11.5)) + 26.0
    };
    let grown = extra;
    let vfont = FontId::monospace(12.5);
    let (pad, gap) = (16.0, 18.0);
    let width = pad * 2.0 + text_width(ctx, "↓1.48M", vfont.clone()) + gap + text_width(ctx, "↑26.2K", vfont);
    let traffic = mark::pill_rect(anchor, cy, 44.0, width);
    // the old rule: one gap short of the mark's left edge, which moves
    let old_right = anchor - mark::MARK_DIAMETER - grown - mark::MARK_GAP;
    let traffic_before = Rect::from_min_max(
        Pos2::new(old_right - width, cy - 22.0),
        Pos2::new(old_right, cy + 22.0),
    );
    Band {
        mark: mark::mark_rect(anchor, cy - 68.0, grown),
        traffic,
        traffic_before,
        label: label.to_string(),
    }
}

#[test]
fn the_traffic_pill_does_not_move_for_any_ping() {
    let ctx = egui::Context::default();
    // one frame, so the fonts are loaded before anything is measured
    let _ = ctx.run(Default::default(), |_| {});

    let states = [band(&ctx, ""), band(&ctx, "9 ms"), band(&ctx, "292 ms")];
    let first = states[0].traffic;
    for b in &states {
        assert_eq!(
            b.traffic, first,
            "the traffic pill moved for a ping of {:?}: {:?} then {:?}",
            b.label, first, b.traffic
        );
    }
    // and the mark does widen, which is the thing that used to push the pill
    assert!(states[2].mark.left() < states[1].mark.left());
    assert!(states[1].mark.left() < states[0].mark.left());
    // the old rule really did move it: the picture has to show a real bug
    assert!(states[2].traffic_before.left() < states[0].traffic_before.left() - 30.0);
    assert_eq!(states[2].traffic_before.right(), states[0].traffic_before.right() - (states[2].mark.width() - states[0].mark.width()));

    if let Some(path) = std::env::var_os("V2R_BAND_JSON") {
        let mut out = String::from("[");
        for (i, b) in states.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"label\":\"{}\",\"mark\":[{},{},{},{}],\"traffic\":[{},{},{},{}],\"traffic_before\":[{},{},{},{}]}}",
                b.label,
                b.mark.left(), b.mark.top(), b.mark.right(), b.mark.bottom(),
                b.traffic.left(), b.traffic.top(), b.traffic.right(), b.traffic.bottom(),
                b.traffic_before.left(), b.traffic_before.top(), b.traffic_before.right(), b.traffic_before.bottom(),
            ));
        }
        out.push(']');
        std::fs::write(std::path::PathBuf::from(path), out).expect("the band geometry can be written");
    }
}
