//! Arabic: the language of the window, shaping and layout in one place.
//!
//! This module is the half that draws; `lang` is the half that has the words.
//! The window is Arabic unless the setting says English, and Arabic means the
//! layout as well as the labels: the rail is on the right edge, a row reads
//! right to left, and every edge that used to mean "right" now asks for the
//! trailing edge.
//!
//! egui 0.29 shapes nothing: it draws every character in the order it is
//! stored, with no joining forms, so Arabic would come out as isolated letters
//! running the wrong way. That is what this module fixes, for every string the
//! window shows and for what arrives from outside - a server name out of a
//! subscription, a line of the core's log.
//!
//! This does the two things such a string needs and nothing else:
//!   1. each letter is replaced by the joined form the letters around it ask
//!      for (Unicode's Arabic Presentation Forms-B), with the four lam-alef
//!      ligatures, and the harakat dropped, because a mark drawn after its
//!      letter in a left-to-right run lands on the wrong side of it;
//!   2. the runs of the string are put in the order a reader expects: an
//!      Arabic run is written right to left, a run of Latin or digits keeps its
//!      own order, and which of the two goes first follows the first strong
//!      character of the string.
//!
//! It is not a full bidi implementation: there is no bracket mirroring, no
//! embedding or override controls, and no shaping of anything but Arabic. It is
//! meant for names, hosts, titles and log lines, which is what the app shows.

use std::borrow::Cow;

/// (base, isolated, final, initial, medial); a zero is a form the letter does
/// not have. Standard Unicode presentation forms, U+FE80 to U+FEFC.
const TABLE: &[(u32, u32, u32, u32, u32)] = &[
    (0x0621, 0xFE80, 0, 0, 0),          // hamza
    (0x0622, 0xFE81, 0xFE82, 0, 0),     // alef with madda
    (0x0623, 0xFE83, 0xFE84, 0, 0),     // alef with hamza above
    (0x0624, 0xFE85, 0xFE86, 0, 0),     // waw with hamza
    (0x0625, 0xFE87, 0xFE88, 0, 0),     // alef with hamza below
    (0x0626, 0xFE89, 0xFE8A, 0xFE8B, 0xFE8C), // yeh with hamza
    (0x0627, 0xFE8D, 0xFE8E, 0, 0),     // alef
    (0x0628, 0xFE8F, 0xFE90, 0xFE91, 0xFE92), // beh
    (0x0629, 0xFE93, 0xFE94, 0, 0),     // teh marbuta
    (0x062A, 0xFE95, 0xFE96, 0xFE97, 0xFE98), // teh
    (0x062B, 0xFE99, 0xFE9A, 0xFE9B, 0xFE9C), // theh
    (0x062C, 0xFE9D, 0xFE9E, 0xFE9F, 0xFEA0), // jeem
    (0x062D, 0xFEA1, 0xFEA2, 0xFEA3, 0xFEA4), // hah
    (0x062E, 0xFEA5, 0xFEA6, 0xFEA7, 0xFEA8), // khah
    (0x062F, 0xFEA9, 0xFEAA, 0, 0),     // dal
    (0x0630, 0xFEAB, 0xFEAC, 0, 0),     // thal
    (0x0631, 0xFEAD, 0xFEAE, 0, 0),     // reh
    (0x0632, 0xFEAF, 0xFEB0, 0, 0),     // zain
    (0x0633, 0xFEB1, 0xFEB2, 0xFEB3, 0xFEB4), // seen
    (0x0634, 0xFEB5, 0xFEB6, 0xFEB7, 0xFEB8), // sheen
    (0x0635, 0xFEB9, 0xFEBA, 0xFEBB, 0xFEBC), // sad
    (0x0636, 0xFEBD, 0xFEBE, 0xFEBF, 0xFEC0), // dad
    (0x0637, 0xFEC1, 0xFEC2, 0xFEC3, 0xFEC4), // tah
    (0x0638, 0xFEC5, 0xFEC6, 0xFEC7, 0xFEC8), // zah
    (0x0639, 0xFEC9, 0xFECA, 0xFECB, 0xFECC), // ain
    (0x063A, 0xFECD, 0xFECE, 0xFECF, 0xFED0), // ghain
    (0x0640, 0x0640, 0x0640, 0x0640, 0x0640), // tatweel
    (0x0641, 0xFED1, 0xFED2, 0xFED3, 0xFED4), // feh
    (0x0642, 0xFED5, 0xFED6, 0xFED7, 0xFED8), // qaf
    (0x0643, 0xFED9, 0xFEDA, 0xFEDB, 0xFEDC), // kaf
    (0x0644, 0xFEDD, 0xFEDE, 0xFEDF, 0xFEE0), // lam
    (0x0645, 0xFEE1, 0xFEE2, 0xFEE3, 0xFEE4), // meem
    (0x0646, 0xFEE5, 0xFEE6, 0xFEE7, 0xFEE8), // noon
    (0x0647, 0xFEE9, 0xFEEA, 0xFEEB, 0xFEEC), // heh
    (0x0648, 0xFEED, 0xFEEE, 0, 0),     // waw
    (0x0649, 0xFEEF, 0xFEF0, 0, 0),     // alef maksura
    (0x064A, 0xFEF1, 0xFEF2, 0xFEF3, 0xFEF4), // yeh
];

#[derive(PartialEq, Clone, Copy)]
enum Join {
    None,
    Right,
    Dual,
}

fn entry(c: char) -> Option<&'static (u32, u32, u32, u32, u32)> {
    TABLE.iter().find(|e| e.0 == c as u32)
}

/// How a letter takes a join: from the right only, both sides, or neither.
fn join_of(c: char) -> Join {
    match entry(c) {
        Some(e) if e.3 != 0 => Join::Dual,
        Some(e) if e.0 == 0x0621 => Join::None,
        Some(_) => Join::Right,
        None => Join::None,
    }
}

/// The Latin digit for an Arabic-Indic or Persian one, and the character itself
/// for everything else.
fn latin_digit(c: char) -> char {
    let n = c as u32;
    if (0x0660..=0x0669).contains(&n) {
        return char::from_u32(0x0030 + (n - 0x0660)).unwrap();
    }
    if (0x06F0..=0x06F9).contains(&n) {
        return char::from_u32(0x0030 + (n - 0x06F0)).unwrap();
    }
    c
}

fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4
        | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED)
}

/// The two lam-alef ligatures lam takes with this alef, if it is one of the four.
fn lam_alef(alef: char) -> Option<(u32, u32)> {
    match alef as u32 {
        0x0622 => Some((0xFEF5, 0xFEF6)),
        0x0623 => Some((0xFEF7, 0xFEF8)),
        0x0625 => Some((0xFEF9, 0xFEFA)),
        0x0627 => Some((0xFEFB, 0xFEFC)),
        _ => None,
    }
}

/// True for the code points this module works on: the Arabic blocks and the
/// presentation forms it produces.
pub fn is_arabic(c: char) -> bool {
    matches!(c as u32,
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF
        | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

/// True when the string holds something this module would change.
pub fn needs_shaping(s: &str) -> bool {
    s.chars().any(is_arabic)
}

/// True when the first strong character is Arabic, which is when the runs of
/// the string read right to left.
pub fn is_rtl_base(s: &str) -> bool {
    for c in s.chars() {
        // a digit is not a direction: "38.0 GB من 100 GB" is an Arabic
        // sentence that happens to start with a number, and reading it the
        // other way round puts the number at the end of the line
        if c.is_ascii_digit() || matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9) {
            continue;
        }
        if is_arabic(c) {
            return true;
        }
        if c.is_alphabetic() {
            return false;
        }
    }
    false
}

/// True when the string already carries joined forms, which means it has been
/// through this module once. Shaping it again would turn it round a second time
/// and hand the window the logical order back, so an already-shaped string is
/// returned exactly as it is: the same string can be shaped at the table and
/// again where it is measured without the second pass undoing the first.
pub fn is_shaped(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0xFE70..=0xFEFF))
}

/// The string as a left-to-right renderer has to receive it. Anything without
/// Arabic is returned untouched, borrowed, so the common path costs a scan.
pub fn shape(s: &str) -> Cow<'_, str> {
    shape_in(s, is_rtl_base(s))
}

/// A paragraph, wrapped in reading order and then shaped line by line.
///
/// `shape` puts the runs of a whole string in reading order, which is right for
/// a label and wrong for a paragraph: egui wraps the string it is given from
/// the left, and the string it is given has already been reversed, so the line
/// breaks land at the wrong end and the wrapped lines come out bottom first -
/// the sentence's first words sit alone on the last line and the paragraph
/// reads backwards. Short labels never wrap, which is why this only showed on
/// a paragraph.
///
/// This wraps the logical text first, at the width it will be drawn at, and
/// shapes each line on its own. `measure` is the width of a string in the font
/// it will be drawn in, which the caller has and this module does not.
pub fn shape_wrapped(s: &str, max_w: f32, measure: &mut dyn FnMut(&str) -> f32) -> String {
    if !needs_shaping(s) {
        return s.to_string();
    }
    // Already shaped: its lines are in display order, and cutting them again at
    // a width puts the second half of the sentence on the line above its first.
    // The caller has to hand over the logical text - `tr_plain`, not `tr` - and
    // a caller that does not gets the string back whole, which shows as one
    // long line rather than as a scrambled one.
    if is_shaped(s) {
        return s.to_string();
    }
    let rtl = is_rtl_base(s);
    wrap_lines(s, max_w, measure)
        .iter()
        .map(|l| shape_in(l, rtl).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A tooltip: wrapped at the width it is drawn at, in either language.
///
/// `shape_wrapped` returns an English string untouched, which is right for a
/// paragraph egui will wrap itself and wrong for a tooltip that is drawn where
/// it was measured: the English sentence ran past the edge of a 520 window
/// while the Arabic one wrapped, because only the Arabic one was wrapped here
/// at all. So this wraps first, in both languages, and shapes the lines that
/// need it.
pub fn tip_text(s: &str, max_w: f32, measure: &mut dyn FnMut(&str) -> f32) -> String {
    let rtl = is_rtl_base(s);
    wrap_lines(s, max_w, measure)
        .iter()
        .map(|l| shape_in(l, rtl).to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A bracketed group is one word.
///
/// "Connection refused (os error 111)." broke between "error" and "111)", which
/// leaves a fragment starting with a closing bracket at the right edge of an
/// Arabic line - the first thing the eye meets. A group that opens and closes
/// inside the string stays whole, so the break lands before it instead.
fn words_of(logical: &str) -> Vec<String> {
    fn depth(w: &str) -> i32 {
        w.chars()
            .map(|c| match c {
                '(' | '[' | '\u{00ab}' => 1,
                ')' | ']' | '\u{00bb}' => -1,
                _ => 0,
            })
            .sum()
    }
    let mut out: Vec<String> = Vec::new();
    let mut open = 0i32;
    for w in logical.split(' ') {
        if open > 0 {
            if let Some(last) = out.last_mut() {
                last.push(' ');
                last.push_str(w);
            }
            open += depth(w);
        } else {
            open = depth(w);
            out.push(w.to_string());
        }
    }
    out
}

/// The text cut into lines no wider than `max_w`, in reading order and before
/// any shaping: what a left-to-right renderer wraps is the logical text.
pub fn wrap_lines(s: &str, max_w: f32, measure: &mut dyn FnMut(&str) -> f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for logical in s.split('\n') {
        let mut line = String::new();
        for word in words_of(logical) {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            // a word longer than the whole line goes on its own and overflows,
            // the way every text field does it
            if !line.is_empty() && measure(&candidate) > max_w {
                out.push(line);
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        out.push(line);
    }
    out
}

/// The same, with the direction of the line decided by the caller.
///
/// A sentence out of the table is an Arabic sentence, and that is a fact about
/// it rather than something to guess from its first letter: "38.0 GB من 100 GB
/// مستخدم" starts with a number and a unit, and a rule that read the first
/// strong character would lay the whole line out left to right and put the
/// numbers in the order the reader does not say them.
pub fn shape_in(s: &str, rtl: bool) -> Cow<'_, str> {
    if !needs_shaping(s) || is_shaped(s) {
        return Cow::Borrowed(s);
    }
    // Numbers stay Latin 0-9 everywhere in this app, including inside an Arabic
    // sentence: a latency, a port, a count, a date. A translator's Arabic-Indic
    // digits would be correct Arabic and wrong here, so they are turned into the
    // digits the rest of the window uses rather than passed through.
    let src: Vec<char> = s.chars().filter(|c| !is_mark(*c)).map(latin_digit).collect();
    // 1. the joined forms
    let mut joined: Vec<char> = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        let prev = i > 0 && join_of(src[i - 1]) == Join::Dual;
        if c == '\u{0644}' && i + 1 < src.len() {
            if let Some((iso, fin)) = lam_alef(src[i + 1]) {
                let pick = if prev { fin } else { iso };
                joined.push(char::from_u32(pick).unwrap());
                i += 2;
                continue;
            }
        }
        let next = i + 1 < src.len() && join_of(src[i + 1]) != Join::None;
        match entry(c) {
            Some(e) => {
                let pick = match (prev, next) {
                    (false, false) => e.1,
                    (true, false) => e.2,
                    (false, true) => e.3,
                    (true, true) => e.4,
                };
                // a letter with no such form falls back to the nearest one it has
                let pick = if pick != 0 {
                    pick
                } else if prev {
                    e.2
                } else {
                    e.1
                };
                joined.push(char::from_u32(pick).unwrap());
            }
            None => joined.push(c),
        }
        i += 1;
    }
    // 2. the order of the runs
    let rtl_base = rtl;
    let mut runs: Vec<(Cls, Vec<char>)> = Vec::new();
    let toks = tokens(&joined);
    for (i, (cl, token)) in toks.iter().enumerate() {
        let (mut cl, token) = (*cl, token.clone());
        // An opening bracket before a Latin phrase belongs to that phrase, not
        // to the Arabic word before it. Left on the Arabic side it was carried
        // to the far end of the run and the pair closed nowhere near what it was
        // written around: "(chrome.exe)" came out as ") chrome.exe (".
        if cl == Cls::Neutral && token.len() == 1 && is_opener(token[0]) {
            if let Some((next, _)) = toks[i + 1..].iter().find(|(c, _)| *c != Cls::Neutral) {
                if *next == Cls::Ltr {
                    cl = Cls::Ltr;
                }
            }
        }
        // A space between two words of the same direction is part of that
        // phrase and stays inside it: "38.0 GB" is one run, not two. A space
        // between two directions is a place between them, so it is a run of its
        // own and stays there when the words change places. Every other neutral
        // belongs to the run it follows, so a colon or a comma never separates a
        // word from itself.
        if cl == Cls::Neutral && token.iter().all(|c| c.is_whitespace()) {
            let prev = runs.last().map(|(c, _)| *c);
            let next = toks[i + 1..]
                .iter()
                .find(|(c, _)| *c != Cls::Neutral)
                .map(|(c, _)| *c);
            if prev.is_some() && prev == next && prev != Some(Cls::Neutral) {
                if let Some((_, chars)) = runs.last_mut() {
                    chars.extend(token);
                }
            } else if !matches!(runs.last(), Some((Cls::Neutral, _))) {
                runs.push((Cls::Neutral, vec![' ']));
            }
            continue;
        }
        match runs.last_mut() {
            Some((last, chars)) if *last == cl || cl == Cls::Neutral => chars.extend(token),
            _ => runs.push((cl, token)),
        }
    }
    if rtl_base {
        // The words change places and the spaces between them do not: a space
        // that travelled with a word ended up at the far end of the line, and
        // "من 100 GB" came out with no space in it at all.
        let words: Vec<usize> = (0..runs.len()).filter(|i| runs[*i].0 != Cls::Neutral).collect();
        let turned: Vec<(Cls, Vec<char>)> =
            words.iter().rev().map(|i| runs[*i].clone()).collect();
        let mut turned = turned.into_iter();
        let mut ordered: Vec<(Cls, Vec<char>)> = Vec::with_capacity(runs.len());
        for (cl, chars) in runs {
            if cl == Cls::Neutral {
                ordered.push((cl, chars));
            } else if let Some(next) = turned.next() {
                ordered.push(next);
            }
        }
        runs = ordered;
    }
    let mut out = String::with_capacity(s.len());
    for (cl, mut chars) in runs {
        if cl == Cls::Rtl {
            chars.reverse();
        }
        out.extend(chars);
    }
    Cow::Owned(out)
}

/// The brackets that open a phrase: a neutral that starts one, when a Latin run
/// follows it, is drawn on the Latin side.
fn is_opener(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '\u{00ab}' | '\u{201c}')
}

/// The string cut into the pieces the run order works on: one character each,
/// except a hole, which is one piece.
///
/// A hole is the `{}` of `trf` or the `{name}` of a `format!` template. It has
/// to survive the reversal as it was written, or the sentence it belongs to
/// cannot be filled: `{}` turned round is `}{`, which nothing looks for.
fn tokens(chars: &[char]) -> Vec<(Cls, Vec<char>)> {
    let mut out: Vec<(Cls, Vec<char>)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            if let Some(end) = chars[i..].iter().position(|c| *c == '}') {
                out.push((Cls::Ltr, chars[i..=i + end].to_vec()));
                i += end + 1;
                continue;
            }
        }
        out.push((cls(chars[i]), vec![chars[i]]));
        i += 1;
    }
    out
}

#[derive(PartialEq, Clone, Copy)]
enum Cls {
    Rtl,
    Ltr,
    Neutral,
}

fn cls(c: char) -> Cls {
    if matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9) {
        return Cls::Ltr; // digits read left to right even inside Arabic
    }
    if is_arabic(c) {
        return Cls::Rtl;
    }
    if c.is_alphanumeric() {
        return Cls::Ltr;
    }
    Cls::Neutral
}


#[cfg(test)]
mod tests {
    /// A wrapped paragraph reads top to bottom, in the order it was written.
    ///
    /// The bug this is about: `shape` reverses the runs of the whole string, so
    /// the first words of a sentence end up at the end of the string, and a
    /// wrapping layout puts them on the last line. The test measures each
    /// character at 10 px so the wrap points are fixed, and asks which line the
    /// first word landed on.
    #[test]
    fn a_wrapped_paragraph_starts_with_its_first_word() {
        let sentence = "اقفل الترافيك لو النفق وقع ولو البرنامج نفسه وقع ويندوز بيشيل القفل معاه";
        let mut measure = |s: &str| s.chars().count() as f32 * 10.0;
        let wrapped = super::shape_wrapped(sentence, 120.0, &mut measure);
        let lines: Vec<&str> = wrapped.split('\n').collect();
        assert!(lines.len() > 2, "the sentence did not wrap: {lines:?}");
        let first_word = sentence.split(' ').next().unwrap();
        let shaped_first_word = super::shape(first_word).to_string();
        // inside a shaped line the first word of that line sits at its right
        // end, so the drawn first line has to end with it
        let first_line = lines[0];
        assert!(
            first_line.ends_with(&shaped_first_word),
            "the paragraph reads bottom first: first word {first_word:?} is not at the end of the first line {first_line:?}"
        );
        // and the whole-sentence shape is the broken input this replaces: there
        // the first word of the sentence is the last thing in the string, which
        // is exactly why a wrapping layout put it on the bottom line
        let whole = super::shape(sentence).to_string();
        assert!(
            whole.ends_with(&shaped_first_word),
            "the premise of this test no longer holds: shaping the whole sentence does not put its first word last"
        );
    }

    use super::*;

    fn sh(s: &str) -> String {
        shape(s).into_owned()
    }

    /// The whole sentence, in the order a reader says it.
    ///
    /// The rules above check that letters are joined and that a word comes out
    /// the right way round. None of them would have caught a window drawing a
    /// line whose words were in the wrong order, which is exactly what a page
    /// looks like when the shaping never happens: every word is correct on its
    /// own and the sentence reads backwards. So this writes down what a reader
    /// sees, word by word, from the right.
    #[test]
    fn a_whole_sentence_is_in_the_order_a_reader_says_it() {
        let rtl = |s: &str| shape_in(s, true).into_owned();
        // "the file (chrome.exe) is not here": the last word is the leftmost,
        // and the brackets close around the Latin phrase they were written
        // around instead of landing at the end of the Arabic run
        let logical = "الملف (chrome.exe) مش موجود";
        assert_eq!(
            rtl(logical),
            format!("{} {} (chrome.exe) {}", sh("موجود"), sh("مش"), sh("الملف")),
        );

        // a sentence that starts with a number: the number is still the first
        // thing said, so it is the rightmost thing drawn, and the unit stays
        // glued to it
        let logical = "38.0 GB من 100 GB مستخدم";
        assert_eq!(
            rtl(logical),
            format!("{} 100 GB {} 38.0 GB", sh("مستخدم"), sh("من")),
        );

        // the same sentence laid out by guessing the direction from its first
        // strong character comes out the other way round - "GB" is Latin - which
        // is why a sentence out of the table says which direction it is
        assert_ne!(sh(logical), rtl(logical), "the guess and the table disagree");

        // and a shaped line is not shaped twice: the second pass would turn it
        // round again and hand the window the logical order back
        let once = rtl(logical);
        assert_eq!(shape_in(&once, true), once);
        assert!(is_shaped(&once));
    }

    #[test]
    fn plain_ascii_is_handed_back_untouched_and_unowned() {
        for s in ["Tokyo-1", "", "185.1.2.3:443", "vmess + ws + tls"] {
            assert!(!needs_shaping(s));
            assert!(matches!(shape(s), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn one_letter_stands_alone() {
        assert_eq!(sh("\u{0628}"), "\u{FE8F}"); // beh, isolated
        assert_eq!(sh("\u{0621}"), "\u{FE80}"); // hamza, no joins either side
    }

    #[test]
    fn two_letters_join_and_read_right_to_left() {
        // beh-beh: the first is initial, the second final, and the final one is
        // drawn first because it is the leftmost glyph on screen
        assert_eq!(sh("\u{0628}\u{0628}"), "\u{FE90}\u{FE91}");
        // alef never joins forward: beh initial, alef final
        assert_eq!(sh("\u{0628}\u{0627}"), "\u{FE8E}\u{FE91}");
        // and alef-beh has no join at all
        assert_eq!(sh("\u{0627}\u{0628}"), "\u{FE8F}\u{FE8D}");
    }

    #[test]
    fn the_three_letter_word_takes_all_three_forms() {
        // seen-yeh-reh: initial, medial, final
        assert_eq!(
            sh("\u{0633}\u{064A}\u{0631}"),
            "\u{FEAE}\u{FEF4}\u{FEB3}"
        );
    }

    #[test]
    fn lam_and_alef_become_one_glyph() {
        assert_eq!(sh("\u{0644}\u{0627}"), "\u{FEFB}"); // isolated ligature
        // after a joining letter the ligature takes its final form
        assert_eq!(sh("\u{0628}\u{0644}\u{0627}"), "\u{FEFC}\u{FE91}");
        assert_eq!(sh("\u{0644}\u{0623}"), "\u{FEF7}");
    }

    #[test]
    fn marks_are_dropped_and_do_not_break_a_join() {
        // beh + fatha + beh: the mark would land on the wrong side of its
        // letter once the run is reversed, so it is not drawn
        assert_eq!(sh("\u{0628}\u{064E}\u{0628}"), "\u{FE90}\u{FE91}");
        assert_eq!(sh("\u{0628}\u{064E}"), "\u{FE8F}");
    }

    #[test]
    fn tatweel_keeps_the_join_alive() {
        assert_eq!(sh("\u{0628}\u{0640}"), "\u{0640}\u{FE91}");
    }

    #[test]
    fn a_number_inside_arabic_keeps_its_own_order() {
        // "server 1": the digits stay 1, and the Arabic word turns round
        let out = sh("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} 1");
        assert_eq!(out, "1 \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}");
        assert!(out.starts_with('1'));
    }

    /// §6.1: a number at the start of an Arabic sentence must not migrate to the
    /// other end when the sentence is reordered, and it must not turn round.
    #[test]
    fn a_number_at_the_start_of_an_arabic_sentence_keeps_its_own_direction() {
        // the digits are one run and keep their order: 16 is not 61
        let first = sh("16 \u{0641}\u{0644}\u{062A}\u{0631}");
        assert!(first.contains("16"), "{first}");
        assert!(!first.contains("61"), "{first}");
        // and the same at the other end of the sentence
        let last = sh("\u{0641}\u{0644}\u{062A}\u{0631} 16");
        assert!(last.contains("16"), "{last}");
        assert!(!last.contains("61"), "{last}");
        // a measurement with its unit stays glued to it
        let ms = sh("42 ms \u{0632}\u{0645}\u{0646}");
        assert!(ms.contains("42 ms"), "{ms}");
    }

    /// §6.2: the core writes English, a server name can be Arabic, and a log row
    /// must shape only the Arabic run and leave the timestamp where it is.
    #[test]
    fn a_mixed_log_line_shapes_only_its_arabic_run() {
        let line = "20:14:07 connected to \u{0633}\u{064A}\u{0631}\u{0641}\u{0631} \u{0628}\u{0631}\u{0644}\u{064A}\u{0646}";
        let shaped = sh(line);
        assert!(
            shaped.starts_with("20:14:07"),
            "the timestamp column moved: {shaped}"
        );
        assert!(shaped.contains("connected to"), "the English was reordered: {shaped}");
        assert!(
            shaped
                .chars()
                .any(|c| ('\u{FE70}'..='\u{FEFF}').contains(&c)),
            "the Arabic name was not shaped: {shaped}"
        );
    }

    #[test]
    fn an_ascii_first_string_keeps_the_ascii_first() {
        // base direction is the first strong character: the Latin stays on the
        // left and only the Arabic run turns round
        let out = sh("Server \u{0633}\u{064A}\u{0631}\u{0641}\u{0631}");
        assert_eq!(out, "Server \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}");
        assert!(is_rtl_base("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} 1"));
        assert!(!is_rtl_base("Server 1 \u{0633}"));
    }

    #[test]
    fn the_bundled_font_is_a_font_and_carries_the_arabic_block() {
        // the shaper writes code points the font has to have. The subset was
        // checked glyph by glyph when it was built; what a test can hold on to
        // is that the bytes shipped are a TrueType font with a cmap at all, so a
        // placeholder or an empty file fails here instead of on a user's screen.
        let b = include_bytes!("../assets/arabic.ttf");
        assert!(b.len() > 50_000, "font is {} bytes", b.len());
        assert_eq!(&b[0..4], &[0x00, 0x01, 0x00, 0x00], "not a TrueType font");
        let tables = u16::from_be_bytes([b[4], b[5]]) as usize;
        let tags: Vec<&[u8]> = (0..tables)
            .map(|i| {
                let off = 12 + i * 16;
                &b[off..off + 4]
            })
            .collect();
        for want in [b"cmap".as_slice(), b"glyf".as_slice(), b"head".as_slice()] {
            assert!(tags.contains(&want), "no {:?} table", want);
        }
    }

    #[test]
    fn the_rows_on_the_check_image_draw_exactly_what_a_reader_expects() {
        // Not the tables: the whole drawn string, for the rows of the check
        // image, so a change to the joiner or the ordering shows up as a diff in
        // the thing a person actually sees rather than as a table entry that
        // still looks plausible. Each pair is the raw content string and the
        // string the window must receive.
        let cases = [
        // a name with a number in it
        ("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} 1", "1 \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}"),
        // two Arabic words
        ("\u{0645}\u{0635}\u{0631} \u{0627}\u{0644}\u{0642}\u{0627}\u{0647}\u{0631}\u{0629}", "\u{FE93}\u{FEAE}\u{FEEB}\u{FE8E}\u{FED8}\u{FEDF}\u{FE8D} \u{FEAE}\u{FEBC}\u{FEE3}"),
        // a longer name with a number
        ("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} \u{0627}\u{0644}\u{0633}\u{0639}\u{0648}\u{062F}\u{064A}\u{0629} 2", "2 \u{FE94}\u{FEF3}\u{FEA9}\u{FEEE}\u{FECC}\u{FEB4}\u{FEDF}\u{FE8D} \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}"),
        // an ASCII prefix and an Arabic name
        ("Tokyo-1 \u{0633}\u{064A}\u{0631}\u{0641}\u{0631}", "Tokyo-1 \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}"),
        // the lam-alef ligature
        ("\u{0644}\u{0627} \u{0628}\u{0623}\u{0633}", "\u{FEB1}\u{FE84}\u{FE91} \u{FEFB}"),
        // a mark inside a word
        ("\u{0628}\u{064E}\u{0627}\u{0628}", "\u{FE8F}\u{FE8E}\u{FE91}"),
        ];
        for (raw, want) in cases {
            assert_eq!(shape(raw), want, "raw {raw:?}");
        }
    }

    #[test]
    fn an_arabic_indic_digit_becomes_the_latin_digit_the_rest_of_the_window_uses() {
        // numbers are Latin 0-9 everywhere: a latency, a port, a count, a date
        assert_eq!(sh("\u{0661}\u{0662}\u{0663}"), "123");
        assert_eq!(sh("\u{06F1}\u{06F2}"), "12");
        // and inside a sentence it changes nothing else
        assert_eq!(
            sh("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} \u{0661}"),
            sh("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} 1")
        );
        assert_eq!(sh("\u{0633}\u{064A}\u{0631}\u{0641}\u{0631} \u{0661}"), "1 \u{FEAE}\u{FED3}\u{FEAE}\u{FEF4}\u{FEB3}");
    }

    #[test]
    fn no_arabic_indic_digit_survives_the_shaper() {
        let s = "\u{0660}\u{0669} \u{06F5} \u{0628}\u{0663}";
        let out = sh(s);
        assert!(
            !out.chars().any(|c| matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9)),
            "{out:?}"
        );
    }
}

#[cfg(test)]
mod shaped_input_tests {
    use super::*;

    /// A paragraph that arrives already shaped is not cut again.
    ///
    /// Wrapping shaped text moves its lines: the Settings DNS warning was drawn
    /// with its second half above its first at 520 for exactly this reason, and
    /// nothing failed because the letters were all joined.
    #[test]
    fn a_paragraph_that_arrives_shaped_is_not_wrapped_again() {
        let shaped = shape_in("سطر طويل من الكلام العربي اللي بيتكسر على أكتر من سطر", true).into_owned();
        assert!(is_shaped(&shaped), "the test string is shaped");
        let mut measure = |s: &str| s.chars().count() as f32 * 6.0;
        let out = shape_wrapped(&shaped, 40.0, &mut measure);
        assert_eq!(out, shaped, "a shaped paragraph must come back untouched");
        assert_eq!(out.lines().count(), 1, "and it must not be cut again");
    }
}
