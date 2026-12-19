//! Arabic shaping for egui.
//!
//! egui draws text strictly left to right and does no joining, so Arabic written
//! straight into a label comes out with disconnected letters in the wrong order.
//! This module turns a logical string into what egui can draw: every Arabic letter
//! is replaced by the presentation form it should have in its context, base letters
//! keep their diacritics attached, lam-alef becomes its ligature, and the clusters
//! of an Arabic run are put in visual order. Latin words and digits stay as they are
//! and keep their own left-to-right order, because his rule is Latin digits only.
//!
//! The bundled font is Noto Sans Arabic, which carries the presentation forms.

use crate::arabic_table::{FORMS, LAM_ALEF};

fn row(c: char) -> Option<(u32, u32, u32, u32, u32)> {
    let cp = c as u32;
    FORMS
        .iter()
        .copied()
        .find(|entry| entry.0 == cp)
}

/// A letter that connects to the following one, so the next letter may take a
/// joined form.
fn dual_joining(c: char) -> bool {
    row(c).is_some_and(|entry| entry.3 != 0)
}

/// Diacritics and other marks that ride along with the letter before them.
fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
        | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED | 0x0610..=0x061A)
}

fn is_arabic(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

/// One drawn unit: a letter with its marks, a lam-alef ligature, or a lone char.
enum Cluster {
    Letter { base: char, marks: String, form: u32 },
    Ligature { marks: String, isolated: u32, fin: u32, form: u32 },
    Plain(char),
}

/// Shapes one Arabic run: merges lam-alef, picks a presentation form per cluster and
/// returns the run in visual order, ready to be drawn left to right.
fn shape_run(run: &[char]) -> String {
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut index = 0;
    while index < run.len() {
        let c = run[index];
        if is_mark(c) {
            match clusters.last_mut() {
                Some(Cluster::Letter { marks, .. }) | Some(Cluster::Ligature { marks, .. }) => marks.push(c),
                _ => clusters.push(Cluster::Plain(c)),
            }
            index += 1;
            continue;
        }
        if c == '\u{0644}' {
            // Lam plus an alef variant is one glyph.
            if let Some(&next) = run.get(index + 1) {
                if let Some((_, isolated, fin)) = LAM_ALEF.iter().find(|entry| entry.0 == next as u32) {
                    let mut marks = String::new();
                    let mut cursor = index + 2;
                    while let Some(&mark) = run.get(cursor) {
                        if !is_mark(mark) {
                            break;
                        }
                        marks.push(mark);
                        cursor += 1;
                    }
                    clusters.push(Cluster::Ligature { marks, isolated: *isolated, fin: *fin, form: *isolated });
                    index = cursor;
                    continue;
                }
            }
        }
        clusters.push(Cluster::Letter { base: c, marks: String::new(), form: c as u32 });
        index += 1;
    }

    // Does this cluster accept a connection from the letter before it, and does it
    // hand one on to the letter after it?
    let accepts_previous = |cluster: &Cluster| match cluster {
        Cluster::Letter { base, .. } => row(*base).is_some_and(|entry| entry.2 != 0 || entry.3 != 0),
        Cluster::Ligature { .. } => true,
        Cluster::Plain(_) => false,
    };
    let hands_on = |cluster: &Cluster| match cluster {
        Cluster::Letter { base, .. } => dual_joining(*base),
        Cluster::Ligature { .. } => false,
        Cluster::Plain(_) => false,
    };

    for position in 0..clusters.len() {
        let before_joins = position
            .checked_sub(1)
            .and_then(|earlier| clusters.get(earlier))
            .is_some_and(|cluster| hands_on(cluster));
        let after_accepts = clusters.get(position + 1).is_some_and(|cluster| accepts_previous(cluster));
        match &mut clusters[position] {
            Cluster::Letter { base, form, .. } => {
                let Some(entry) = row(*base) else { continue };
                let (_, isolated, fin, initial, medial) = entry;
                *form = match (before_joins, after_accepts) {
                    (true, true) if medial != 0 => medial,
                    (true, _) if fin != 0 => fin,
                    (false, true) if initial != 0 => initial,
                    _ => isolated,
                };
            }
            Cluster::Ligature { form, isolated, fin, .. } => {
                *form = if before_joins { *fin } else { *isolated };
            }
            Cluster::Plain(_) => {}
        }
    }

    // Visual order: the first letter of the run is drawn furthest right, so the
    // clusters go out in reverse, each letter with its marks still attached.
    let mut out = String::new();
    for cluster in clusters.iter().rev() {
        match cluster {
            Cluster::Letter { marks, form, .. } | Cluster::Ligature { marks, form, .. } => {
                if let Some(c) = char::from_u32(*form) {
                    out.push(c);
                }
                out.push_str(marks);
            }
            Cluster::Plain(c) => out.push(*c),
        }
    }
    out
}

/// Wraps a paragraph in logical order, then shapes each line on its own.
///
/// Shaping first and letting the layout break the result is what puts a wrapped Arabic
/// paragraph upside down: `shape` reorders the whole string into visual order, so a line
/// break lands inside the reversed text and the line the paragraph starts with is drawn
/// last. `measure` reports the drawn width of a candidate line in the same units as
/// `width`, and is given logical text.
pub fn shape_wrapped(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        // A single word wider than the line is left on its own rather than dropped.
        if !current.is_empty() && measure(&candidate) > width {
            lines.push(shape(&current));
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(shape(&current));
    }
    lines
}

/// Shapes a whole label. A label with no Arabic is returned untouched, because
/// nothing about it needs reordering. Otherwise it is split into Arabic and
/// non-Arabic runs, the Arabic ones are shaped, and the runs come out in the order
/// an RTL line reads: the last logical run is drawn leftmost.
pub fn shape(text: &str) -> String {
    if !text.chars().any(is_arabic) {
        return text.to_string();
    }
    let mut runs: Vec<(bool, String)> = Vec::new();
    let mut space_before: Vec<bool> = Vec::new();
    let mut pending = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            pending.push(c);
            continue;
        }
        let arabic = is_arabic(c);
        match runs.last_mut() {
            Some((kind, run)) if *kind == arabic => {
                // Same direction: the buffered spaces are inside this run, so a Latin
                // phrase such as "368 ms" keeps its own order.
                run.push_str(&pending);
                run.push(c);
            }
            _ => {
                runs.push((arabic, c.to_string()));
                space_before.push(!pending.is_empty());
            }
        }
        pending.clear();
    }
    let mut out = String::new();
    for index in (0..runs.len()).rev() {
        let (arabic, run) = &runs[index];
        if *arabic {
            out.push_str(&shape_run(&run.chars().collect::<Vec<char>>()));
        } else {
            out.push_str(run);
        }
        if space_before[index] {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visual(s: &str) -> Vec<u32> {
        s.chars().map(|c| c as u32).collect()
    }

    #[test]
    fn a_wrapped_paragraph_keeps_its_first_word_on_the_first_line() {
        // Ten units per character, so the width decides where the lines break.
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let text = "الخياران في إعدادات النظام ولا يستطيع التطبيق تغييرهما";
        let lines = shape_wrapped(text, 120.0, &measure);
        assert!(lines.len() > 1, "the paragraph has to wrap for this test");
        // The first drawn line carries the paragraph's first word, shaped: الخياران.
        let first = &lines[0];
        // Shaping is per line and reads right to left, so the first word's letters are the
        // last characters of the first line.
        let shaped_first_word = shape("الخياران");
        assert!(
            first.ends_with(&shaped_first_word),
            "first line {first:?} does not end with the shaped first word {shaped_first_word:?}"
        );
    }

    /// Every long Arabic sentence in the UI, taken from the source rather than copied, so a
    /// sentence added later is covered the day it lands. A wrapped line keeps the paragraph's
    /// first word on its first line and its last word on its last: that is the property the
    /// per-app card lost when it drew a wrapped sentence through `label()`.
    #[test]
    fn every_long_sentence_in_the_app_wraps_in_reading_order() {
        let source = include_str!("mobile.rs");
        let mut sentences: Vec<String> = Vec::new();
        let mut chars = source.chars().peekable();
        let mut current = String::new();
        let mut inside = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' if inside => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                '"' => {
                    if inside {
                        if current.chars().filter(|c| is_arabic(*c)).count() >= 20
                            && current.split_whitespace().count() >= 4
                        {
                            sentences.push(current.clone());
                        }
                        current.clear();
                    }
                    inside = !inside;
                }
                _ if inside => current.push(c),
                _ => {}
            }
        }
        assert!(sentences.len() >= 5, "expected to find the app's sentences, found {}", sentences.len());
        // About the width a card gives at the sizes this app uses: 360 px, with a character
        // costing roughly 7 px.
        let measure = |line: &str| line.chars().count() as f32 * 7.0;
        for sentence in &sentences {
            let lines = shape_wrapped(sentence, 360.0, &measure);
            let words: Vec<&str> = sentence.split_whitespace().collect();
            let first = words.first().copied().unwrap_or("");
            let last = words.last().copied().unwrap_or("");
            assert!(
                lines[0].ends_with(&shape(first)),
                "the first line of {sentence:?} does not carry its first word {first:?}"
            );
            assert!(
                lines[lines.len() - 1].starts_with(&shape(last)),
                "the last line of {sentence:?} does not carry its last word {last:?}"
            );
        }
    }

    #[test]
    fn a_paragraph_that_fits_is_one_shaped_line() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let text = "قفل الشبكة";
        let lines = shape_wrapped(text, 1000.0, &measure);
        assert_eq!(lines, vec![shape(text)]);
    }

    #[test]
    fn isolated_letter_keeps_its_isolated_form() {
        // A single beh on its own.
        assert_eq!(visual(&shape("ب")), vec![0xFE8F]);
    }

    #[test]
    fn joined_word_uses_every_form_and_reads_right_to_left() {
        // متصل: meem initial, teh medial, sad medial, lam final, drawn reversed.
        assert_eq!(visual(&shape("متصل")), vec![0xFEDE, 0xFEBC, 0xFE98, 0xFEE3]);
    }

    #[test]
    fn lam_alef_is_one_ligature() {
        assert_eq!(visual(&shape("لا")), vec![0xFEFB]);
    }

    #[test]
    fn lam_alef_joins_when_a_letter_comes_before_it() {
        // الآن: alef, then the lam+alef-madda ligature, then an isolated noon,
        // because the ligature's left side does not join forward.
        assert_eq!(visual(&shape("الآن")), vec![0xFEE5, 0xFEF5, 0xFE8D]);
    }

    #[test]
    fn latin_and_digits_keep_their_order() {
        assert_eq!(shape("368 ms"), "368 ms");
        assert_eq!(shape("vless · ws"), "vless · ws");
    }

    #[test]
    fn mixed_line_puts_the_arabic_on_the_right() {
        // "368 ms" then an Arabic word: the word is drawn leftmost, the digits rightmost.
        let out = shape("368 ms متصل");
        assert!(out.ends_with("368 ms"), "{out:?}");
        assert!(out.starts_with('\u{FEDE}'), "{out:?}");
    }

    #[test]
    fn every_output_char_is_drawable() {
        for text in ["متصل", "غير متصل", "جارٍ الاتصال", "إجمالي التحميل", "خطأ", "الإعدادات", "الرئيسية"] {
            for c in shape(text).chars() {
                assert!(
                    is_arabic(c) || c.is_ascii() || c == '·' || c == ' ',
                    "{text}: unexpected {c:?} ({:#06x})",
                    c as u32
                );
            }
        }
    }
}
