//! Cutting a string down to the width it has, without losing its ends.
//!
//! A program's path on the Apps page was cut to a fixed 34 characters from the
//! left, so `C:\Program Files\Avast\AvastSvc.exe` arrived on screen as
//! `…ogram Files\Avast\AvastSvc.exe`: the drive and the start of the path, which
//! is what tells two installations of the same program apart, were the first
//! things to go. The row also grew a rule column at its trailing edge, so the
//! width it had when that number was chosen is not the width it has now.
//!
//! So: keep both ends and lose the middle, and measure against the width the row
//! really has rather than against a character count.

/// Elide the middle of `text` until `measure` says it fits in `budget`.
///
/// The head is kept short (a drive and one letter of the first folder) and the
/// tail grows backwards from the end, because the file name is what identifies
/// the program. Text that already fits is returned untouched.
pub fn elide_middle(text: &str, budget: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= budget {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let head = 4.min(chars.len());
    let head_s: String = chars[..head].iter().collect();
    let room = chars.len().saturating_sub(head);
    // longest tail first: the first one that fits is the most of the name we
    // can keep
    for tail in (1..=room).rev() {
        let t: String = chars[chars.len() - tail..].iter().collect();
        let s = format!("{head_s}…{t}");
        if measure(&s) <= budget {
            return s;
        }
    }
    format!("{head_s}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Six pixels a character: the shape of a measurement without a font.
    fn six(s: &str) -> f32 {
        s.chars().count() as f32 * 6.0
    }

    #[test]
    fn a_path_that_fits_is_not_touched() {
        let p = r"C:\Tools\x.exe";
        assert_eq!(elide_middle(p, 200.0, six), p);
    }

    #[test]
    fn a_long_path_keeps_its_drive_and_its_file_name() {
        let p = r"C:\Program Files\Avast\AvastSvc.exe";
        let cut = elide_middle(p, 200.0, six);
        assert!(cut.starts_with(r"C:\"), "{cut} keeps the drive");
        assert!(cut.ends_with("AvastSvc.exe"), "{cut} keeps the file name");
        assert!(cut.contains('…'), "{cut} says something was dropped");
        assert!(six(&cut) <= 200.0, "{cut} fits the width it was given");
        assert!(cut.chars().count() < p.chars().count());
    }

    #[test]
    fn a_narrow_row_loses_more_than_a_wide_one() {
        let p = r"C:\Users\ahmed\AppData\Local\Programs\ZapFast\zapfast.exe";
        let wide = elide_middle(p, 400.0, six);
        let narrow = elide_middle(p, 160.0, six);
        assert!(narrow.chars().count() < wide.chars().count());
        assert!(narrow.ends_with("zapfast.exe"), "{narrow} keeps the file name");
        assert!(six(&narrow) <= 160.0);
    }

    #[test]
    fn a_budget_too_small_for_anything_still_says_it_was_cut() {
        let p = r"C:\Program Files\Avast\AvastSvc.exe";
        let cut = elide_middle(p, 10.0, six);
        assert!(cut.ends_with('…'));
        assert!(!cut.contains("AvastSvc.exe"));
    }
}
