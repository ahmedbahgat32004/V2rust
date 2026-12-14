//! The window's typefaces, and the one scale that sizes them.
//!
//! egui 0.29 shapes nothing (see `arabic`), so by the time a font sees an
//! Arabic string it has already been turned into Unicode's Arabic Presentation
//! Forms-B: joined forms at U+FE80..U+FEF4 and the four lam-alef ligatures at
//! U+FEF5..U+FEFC. That is the gate a typeface has to pass to be offered in
//! Settings. A face that shapes Arabic through OpenType instead - which is most
//! of them, including every modern Noto and most of what ships with Windows -
//! carries the base letters and none of the forms, and drawn here it produces a
//! row of empty boxes for every Arabic word in the window. So the list is short
//! on purpose, and `usable` is what decides it, on the machine it runs on,
//! rather than a claim in a comment.
//!
//! The bundled Noto Sans Arabic is subset to exactly that range plus the base
//! letters and the harakat, so it always passes and it is always the fallback:
//! whichever family is chosen, the Arabic face stays at the end of the chain, so
//! a code point the chosen face lacks still lands on something that can draw it.
//!
//! The scale is applied where a text size is produced: every `FontId` and every
//! `RichText` size in the window goes through `px`, which multiplies it by the
//! step the setting is on. That is the only place it can go. epaint works a
//! font's ascent, descent and row height out from the size it is asked for, so a
//! scale applied any lower - to the glyphs only - would draw bigger letters in
//! rows that stayed the same height, and the lines of the log would run into
//! each other. Scaling the request scales the measurement with it.

use egui::{FontData, FontDefinitions, FontFamily};
use std::path::PathBuf;

/// The bundled Arabic face, and the name it is registered under.
pub const ARABIC: &str = "arabic";

/// The sizes Settings offers, as a multiplier on every text size in the window.
/// The top step is deliberately below the smallest fixed row pitch the hand-drawn
/// pages use (22 px of row for 13.5 px of text), so no page can overlap itself.
pub const SCALES: [f32; 4] = [0.90, 1.00, 1.15, 1.30];

/// The step the window is drawing at, in thousandths, so a change is one atomic
/// store and every call site reads it on the frame it draws. `px` is the only
/// reader: a size that does not go through it does not move with the setting,
/// and `every_text_size_goes_through_the_scale` is the gate that says so.
static SCALE_MILLI: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);

/// Set the step the window draws at. Called once when the state loads and again
/// when the setting changes; nothing is rebuilt, because the size is part of the
/// font id a galley is laid out with, and egui keeps a face per size it is asked
/// for.
pub fn set_scale(s: f32) {
    let s = clamp_scale(s);
    SCALE_MILLI.store((s * 1000.0).round() as u32, std::sync::atomic::Ordering::Relaxed);
}

/// The step the window draws at right now.
pub fn scale() -> f32 {
    SCALE_MILLI.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// One text size, in the step the window is drawing at. Every `FontId` and every
/// `RichText` size in the window goes through here.
pub fn px(size: f32) -> f32 {
    size * scale()
}

/// One face Settings can offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    /// what the state file stores
    pub id: &'static str,
    /// what the row says: the face's own name, which is the same in both
    /// languages and so is not a translation-table entry
    pub label: &'static str,
    /// the file under the Windows font folder, or None for the bundled face
    pub file: Option<&'static str>,
}

/// The face every install has, because it is in the binary.
pub const BUNDLED: Family = Family {
    id: "noto",
    label: "Noto Sans Arabic",
    file: None,
};

/// The Windows faces that are on a stock install and documented to cover the
/// Arabic Presentation Forms-B block. Each one is still checked against its own
/// cmap before it is offered: a face that a given Windows build ships without
/// the forms is not offered there.
pub const WINDOWS: [Family; 3] = [
    Family {
        id: "segoe",
        label: "Segoe UI",
        file: Some("segoeui.ttf"),
    },
    Family {
        id: "tahoma",
        label: "Tahoma",
        file: Some("tahoma.ttf"),
    },
    Family {
        id: "arial",
        label: "Arial",
        file: Some("arial.ttf"),
    },
];

fn bundled_bytes() -> &'static [u8] {
    include_bytes!("../assets/arabic.ttf")
}

/// Where Windows keeps its fonts. Off Windows there is no such folder, and the
/// bundled face is the whole list.
fn font_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("Fonts"))
    } else {
        None
    }
}

/// The bytes of one face, if it is there to read.
pub fn read(f: &Family) -> Option<Vec<u8>> {
    match f.file {
        None => Some(bundled_bytes().to_vec()),
        Some(name) => {
            let dir = font_dir()?;
            std::fs::read(dir.join(name)).ok()
        }
    }
}

/// The families this machine can actually draw the window in: the bundled face
/// first, then every Windows face whose file is present and passes the gate.
pub fn offered() -> Vec<Family> {
    let mut out = vec![BUNDLED];
    for f in WINDOWS {
        if let Some(b) = read(&f) {
            if usable(&b, true) {
                out.push(f);
            }
        }
    }
    out
}

/// Is this face able to draw what the window draws: every presentation form the
/// shaper emits, and - for a face that is going to carry Latin too - the ASCII
/// letters and digits. The bundled face is not asked for ASCII: it is subset to
/// Arabic on purpose and Latin comes from the fonts ahead of it.
pub fn usable(bytes: &[u8], need_latin: bool) -> bool {
    let Some(cmap) = Cmap::parse(bytes) else {
        return false;
    };
    // the forms `arabic::shape` emits, both blocks
    for c in 0xFE80..=0xFEFC {
        let Some(ch) = char::from_u32(c) else {
            return false;
        };
        if !cmap.covers(ch) {
            return false;
        }
    }
    if need_latin {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            if !cmap.covers(c) {
                return false;
            }
        }
    }
    true
}

/// A scale clamped to the steps the window offers: a state file that carries
/// something else (hand-edited, or written by a version with other steps) draws
/// at the nearest one instead of at a size nothing was laid out for.
pub fn clamp_scale(s: f32) -> f32 {
    if !s.is_finite() {
        return 1.0;
    }
    SCALES
        .iter()
        .copied()
        .min_by(|a, b| (a - s).abs().partial_cmp(&(b - s).abs()).unwrap())
        .unwrap_or(1.0)
}

/// Which step a scale is, for the segmented control.
pub fn scale_index(s: f32) -> usize {
    let s = clamp_scale(s);
    SCALES.iter().position(|v| (*v - s).abs() < 0.001).unwrap_or(1)
}

/// The font set the window draws with: the bundled faces, the chosen UI family
/// at the front of the proportional chain when it is not the bundled one, and
/// the Arabic face last in both chains so nothing can fall through to a box.
pub fn definitions(family: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "icons".to_owned(),
        FontData::from_static(include_bytes!("../assets/icons.ttf")),
    );
    fonts.font_data.insert(
        "nf".to_owned(),
        FontData::from_static(include_bytes!("../assets/nf.ttf")),
    );
    fonts.font_data.insert(
        "mono".to_owned(),
        FontData::from_static(include_bytes!("../assets/mono.ttf")),
    );
    fonts.font_data.insert(
        ARABIC.to_owned(),
        FontData::from_static(bundled_bytes()),
    );
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(fam)
            .or_default()
            .push(ARABIC.to_owned());
    }
    fonts.families.insert(
        FontFamily::Name("icons".into()),
        vec!["icons".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name("nf".into()),
        vec!["nf".to_owned(), "icons".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["mono".to_owned(), "Hack".to_owned(), ARABIC.to_owned()],
    );
    // The chosen family goes in front of the proportional chain rather than
    // replacing it: Latin comes from it, and anything it does not carry - an
    // emoji in a log line, a script none of these has - still falls through to
    // the fonts egui brought, and then to the Arabic face.
    if let Some(f) = family_by_id(family) {
        if let Some(bytes) = f.file.and_then(|_| read(&f)) {
            fonts
                .font_data
                .insert("ui".to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "ui".to_owned());
        }
    }
    fonts
}

/// The family a state file names, if it is one of the ones this build knows.
pub fn family_by_id(id: &str) -> Option<Family> {
    if id == BUNDLED.id {
        return Some(BUNDLED);
    }
    WINDOWS.iter().copied().find(|f| f.id == id)
}

/// Just enough of a TrueType `cmap` to ask "does this font have this code
/// point". Format 4 and format 12, which is what the faces in question carry.
/// Every read is bounds-checked: a font file on someone's disk is input, and a
/// truncated one must answer "no" rather than take the window down at startup.
pub struct Cmap {
    ranges: Vec<(u32, u32)>,
}

impl Cmap {
    pub fn parse(b: &[u8]) -> Option<Cmap> {
        let u16at = |o: usize| -> Option<u16> {
            Some(u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]))
        };
        let u32at = |o: usize| -> Option<u32> {
            Some(u32::from_be_bytes([
                *b.get(o)?,
                *b.get(o + 1)?,
                *b.get(o + 2)?,
                *b.get(o + 3)?,
            ]))
        };
        let tables = u16at(4)? as usize;
        let mut cmap_off = 0usize;
        for i in 0..tables {
            let rec = 12 + i * 16;
            if b.get(rec..rec + 4)? == b"cmap" {
                cmap_off = u32at(rec + 8)? as usize;
            }
        }
        if cmap_off == 0 {
            return None;
        }
        let subs = u16at(cmap_off + 2)? as usize;
        let mut best: Option<(usize, usize)> = None;
        for i in 0..subs {
            let rec = cmap_off + 4 + i * 8;
            let plat = u16at(rec)?;
            let enc = u16at(rec + 2)?;
            let off = cmap_off + u32at(rec + 4)? as usize;
            let fmt = u16at(off)?;
            // the same ranking the release gate uses: a full-repertoire
            // Windows table first, then the BMP one, then Unicode-platform
            let score = match (plat, enc, fmt) {
                (3, 10, _) => 4,
                (3, 1, 4) => 3,
                (0, _, 12) => 2,
                (0, _, 4) => 1,
                _ => 0,
            };
            if score > 0 && best.map(|(s, _)| score > s).unwrap_or(true) {
                best = Some((score, off));
            }
        }
        let (_, off) = best?;
        let mut ranges = Vec::new();
        match u16at(off)? {
            4 => {
                let segs = u16at(off + 6)? as usize / 2;
                let ends = off + 14;
                let starts = ends + segs * 2 + 2;
                for s in 0..segs {
                    let e = u16at(ends + s * 2)? as u32;
                    let st = u16at(starts + s * 2)? as u32;
                    if st <= e && st != 0xFFFF {
                        ranges.push((st, e));
                    }
                }
            }
            12 => {
                let groups = u32at(off + 12)? as usize;
                for g in 0..groups {
                    let o = off + 16 + g * 12;
                    let a = u32at(o)?;
                    let z = u32at(o + 4)?;
                    if a <= z {
                        ranges.push((a, z));
                    }
                }
            }
            _ => return None,
        }
        Some(Cmap { ranges })
    }

    pub fn covers(&self, c: char) -> bool {
        let c = c as u32;
        self.ranges.iter().any(|(a, b)| *a <= c && c <= *b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    fn bundled() -> Vec<u8> {
        bundled_bytes().to_vec()
    }

    /// The gate itself, on the face that has to pass it on every machine.
    #[test]
    fn the_bundled_face_carries_every_form_the_shaper_emits() {
        let b = bundled();
        assert!(
            usable(&b, false),
            "the bundled Arabic face cannot draw the forms arabic::shape emits"
        );
    }

    /// And the gate bites: a face with the base letters and no forms - which is
    /// what a modern OpenType-shaped font looks like to this window - is refused.
    #[test]
    fn a_face_without_the_forms_is_not_offered() {
        let mono = include_bytes!("../assets/mono.ttf");
        assert!(
            !usable(mono, false),
            "JetBrains Mono has no presentation forms, so it must not pass the gate"
        );
    }

    /// A file that is not a font, or is a font cut short, answers no instead of
    /// taking the window down at startup.
    #[test]
    fn a_broken_file_is_refused_rather_than_fatal() {
        assert!(!usable(b"", false));
        assert!(!usable(b"not a font at all", false));
        let b = bundled();
        assert!(!usable(&b[..b.len() / 3], false));
    }

    /// The scale is a multiplier on a size, and a size is what epaint measures
    /// the row from: 13.5 at 1.30 must measure as 17.55 would, in both
    /// directions, or the lines of a multi-line block would collide.
    #[test]
    fn the_scale_is_a_multiplier_on_the_size() {
        let _serial = crate::lang::test_lock();
        set_scale(1.0);
        let at = |size: f32| -> egui::Vec2 {
            let ctx = egui::Context::default();
            ctx.set_fonts(definitions(BUNDLED.id));
            let mut size_out = egui::Vec2::ZERO;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                size_out = ctx.fonts(|f| {
                    f.layout_no_wrap(
                        v2rayrust_shaped("V2RayRust 1.156 — سرعة النفق"),
                        egui::FontId::proportional(size),
                        Color32::WHITE,
                    )
                    .size()
                });
            });
            size_out
        };
        let one = at(px(13.5));
        let big = at(px(13.5) * 1.30);
        let rx = big.x / one.x;
        let ry = big.y / one.y;
        assert!((rx - 1.30).abs() < 0.05, "width grew by {rx:.3}, not 1.30");
        assert!((ry - 1.30).abs() < 0.10, "height grew by {ry:.3}, not 1.30");
    }

    /// The global the call sites read: what is set is what `px` multiplies by,
    /// and a step that is not one of the four is clamped rather than trusted.
    #[test]
    fn the_set_scale_is_what_px_multiplies_by() {
        let _serial = crate::lang::test_lock();
        let was = scale();
        set_scale(1.15);
        assert_eq!(px(10.0), 11.5);
        set_scale(7.0);
        assert_eq!(scale(), 1.30);
        set_scale(was);
    }

    /// The Arabic face is last in both chains whatever family is chosen, so a
    /// glyph the chosen face lacks cannot come out as a box.
    #[test]
    fn every_chain_ends_in_the_arabic_face() {
        for fam in [BUNDLED.id, "segoe", "tahoma", "arial", "not-a-family"] {
            let f = definitions(fam);
            let prop = &f.families[&FontFamily::Proportional];
            let mono = &f.families[&FontFamily::Monospace];
            assert_eq!(prop.last().map(String::as_str), Some(ARABIC), "{fam}");
            assert_eq!(mono.last().map(String::as_str), Some(ARABIC), "{fam}");
        }
    }

    /// A family that is not on this machine changes nothing: the window draws in
    /// the bundled chain rather than in a chain with a missing first font.
    #[test]
    fn an_absent_family_leaves_the_chain_as_it_was() {
        let base = definitions(BUNDLED.id);
        let absent = definitions("segoe");
        let b = base.families[&FontFamily::Proportional].clone();
        let a = absent.families[&FontFamily::Proportional].clone();
        if font_dir().is_none() {
            assert_eq!(a, b, "no Windows fonts here, so the chain must not change");
        }
    }

    /// A hand-edited or older state file draws at a size the window was laid out
    /// for, not at whatever number it carries.
    #[test]
    fn a_scale_that_is_not_a_step_is_clamped_to_one() {
        assert_eq!(clamp_scale(1.0), 1.0);
        assert_eq!(clamp_scale(0.0), 0.90);
        assert_eq!(clamp_scale(9.0), 1.30);
        assert_eq!(clamp_scale(f32::NAN), 1.00);
        assert_eq!(scale_index(1.15), 2);
        assert_eq!(scale_index(1.0), 1);
    }

    /// The offer is what the machine can draw: the bundled face always, and
    /// nothing that failed the gate.
    #[test]
    fn the_offer_always_holds_the_bundled_face_and_only_passing_faces() {
        let off = offered();
        assert_eq!(off[0].id, BUNDLED.id);
        for f in &off[1..] {
            let b = read(f).expect("an offered face is readable");
            assert!(usable(&b, true), "{} was offered and cannot draw Arabic", f.id);
        }
    }

    /// The numbers the release note quotes, printed by a test so they cannot be
    /// remembered into being. Two things have to hold at the top step: a label
    /// drawn at 13.5 still fits the 46 px Settings row it sits in, and a row of
    /// the per-app table still fits the 27 px pitch it is drawn on.
    #[test]
    fn the_fit_numbers_the_report_quotes_are_printed_by_a_test() {
        let _serial = crate::lang::test_lock();
        let sample = v2rayrust_shaped("سرعة النفق دلوقتي مع السيرفر ده");
        println!("FIT settings row 46 px, per-app pitch 27 px");
        for s in SCALES {
            set_scale(s);
            let ctx = egui::Context::default();
            ctx.set_fonts(definitions(BUNDLED.id));
            let mut out = (egui::Vec2::ZERO, egui::Vec2::ZERO, egui::Vec2::ZERO);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                out = ctx.fonts(|f| {
                    let label = f
                        .layout_no_wrap(
                            sample.clone(),
                            egui::FontId::proportional(px(13.5)),
                            Color32::WHITE,
                        )
                        .size();
                    let hint = f
                        .layout_no_wrap(
                            sample.clone(),
                            egui::FontId::proportional(px(10.5)),
                            Color32::WHITE,
                        )
                        .size();
                    let row = f
                        .layout_no_wrap(
                            sample.clone(),
                            egui::FontId::proportional(px(12.0)),
                            Color32::WHITE,
                        )
                        .size();
                    (label, hint, row)
                });
            });
            println!(
                "FIT scale {s:.2}: label 13.5 -> {:.1} px tall ({:.0} px wide), hint 10.5 -> {:.1}, per-app row 12.0 -> {:.1}",
                out.0.y, out.0.x, out.1.y, out.2.y
            );
            assert!(
                out.0.y < 46.0,
                "at {s:.2} a 13.5 px label is {:.1} px tall and no longer fits the 46 px Settings row",
                out.0.y
            );
            assert!(
                out.2.y < 27.0,
                "at {s:.2} a 12 px row is {:.1} px tall and no longer fits the 27 px per-app pitch",
                out.2.y
            );
        }
        set_scale(1.0);
    }

    fn v2rayrust_shaped(s: &str) -> String {
        crate::arabic::shape(s).into_owned()
    }
}
