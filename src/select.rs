//! The server list's selection: one active row, plus the rows picked with Ctrl
//! or Shift.
//!
//! The active row is the caller's `selected`, the same field that was there
//! before multi-select existed, so a plain click behaves exactly as it always
//! did. This struct only adds to it: a set of picked rows and the anchor a
//! Shift click extends from. With an empty set the list draws and acts as a
//! single-selection list.

use std::collections::BTreeSet;

#[derive(Default, Clone)]
pub struct Selection {
    set: BTreeSet<usize>,
    anchor: Option<usize>,
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    /// A click on a row. `ctrl` toggles, `shift` extends from the anchor, and
    /// neither is the plain single selection.
    pub fn click(&mut self, active: &mut usize, idx: usize, ctrl: bool, shift: bool) {
        if shift {
            let from = self.anchor.unwrap_or(*active);
            let (lo, hi) = if from <= idx { (from, idx) } else { (idx, from) };
            self.set = (lo..=hi).collect();
            *active = idx;
        } else if ctrl {
            if !self.set.insert(idx) {
                self.set.remove(&idx);
            }
            self.anchor = Some(idx);
            *active = idx;
        } else {
            *active = idx;
            self.set.clear();
            self.anchor = Some(idx);
        }
    }

    /// Ctrl+A: every row in the list.
    pub fn all(&mut self, active: usize, len: usize) {
        self.set = (0..len).collect();
        if self.anchor.is_none() {
            self.anchor = Some(active);
        }
    }

    /// Escape, a click on empty space, or the Clear button.
    pub fn clear(&mut self) {
        self.set.clear();
        self.anchor = None;
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    /// Two or more rows: the count and the batch actions are worth showing.
    pub fn is_multi(&self) -> bool {
        self.set.len() >= 2
    }

    /// The picked rows, in order. A batch action that moves or exports rows has
    /// to act on exactly what is drawn as picked, so the set is read rather than
    /// rebuilt from a count.
    pub fn picked_rows(&self) -> Vec<usize> {
        self.set.iter().copied().collect()
    }

    /// Is this row drawn as picked? With nothing multi-picked this is the plain
    /// single selection.
    pub fn picked(&self, active: usize, idx: usize) -> bool {
        if self.set.is_empty() {
            active == idx
        } else {
            self.set.contains(&idx)
        }
    }

    /// The rows a batch delete would remove, highest index last. `live` is the
    /// row the tunnel is using, which is never removed while it is up.
    pub fn delete_list(&self, len: usize, live: Option<usize>) -> Vec<usize> {
        self.set
            .iter()
            .copied()
            .filter(|i| *i < len)
            .filter(|i| Some(*i) != live)
            .collect()
    }

    /// After the list shrank, forget rows that no longer exist.
    pub fn prune(&mut self, len: usize) {
        self.set.retain(|i| *i < len);
        if self.set.is_empty() {
            self.anchor = None;
        }
        if let Some(a) = self.anchor {
            if a >= len {
                self.anchor = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_names(len: usize) -> Vec<usize> {
        (0..len).collect()
    }

    #[test]
    fn a_plain_click_is_the_single_selection() {
        let mut s = Selection::new();
        let mut active = 0usize;
        s.all(active, 5);
        assert_eq!(s.len(), 5);
        s.click(&mut active, 2, false, false);
        assert_eq!(active, 2);
        assert!(s.is_empty(), "a plain click must drop the multi-selection");
        assert!(s.picked(2, 2));
        assert!(!s.picked(2, 1));
        assert!(!s.is_multi());
    }

    #[test]
    fn ctrl_toggles_one_row_and_leaves_the_rest() {
        let mut s = Selection::new();
        let mut active = 0usize;
        s.click(&mut active, 1, true, false);
        s.click(&mut active, 3, true, false);
        assert_eq!(s.len(), 2);
        assert!(s.picked(3, 1) && s.picked(3, 3));
        assert!(!s.picked(3, 0));
        // toggling the same row off again
        s.click(&mut active, 3, true, false);
        assert_eq!(s.len(), 1);
        assert!(s.picked(3, 1));
        // and the last one off leaves the plain single selection
        s.click(&mut active, 1, true, false);
        assert!(s.is_empty());
        assert!(s.picked(1, 1));
    }

    #[test]
    fn shift_extends_from_the_anchor_in_both_directions() {
        let mut s = Selection::new();
        let mut active = 2usize;
        s.click(&mut active, 2, false, false); // anchor = 2
        s.click(&mut active, 5, false, true);
        assert_eq!(s.delete_list(8, None), vec![2, 3, 4, 5]);
        assert_eq!(active, 5);
        // back upwards from the same anchor
        s.click(&mut active, 0, false, true);
        assert_eq!(s.delete_list(8, None), vec![0, 1, 2]);
        // a ctrl click moves the anchor, so the next shift starts there
        s.click(&mut active, 6, true, false);
        s.click(&mut active, 4, false, true);
        assert_eq!(s.delete_list(8, None), vec![4, 5, 6]);
    }

    #[test]
    fn the_live_row_is_never_in_a_batch_delete() {
        let mut s = Selection::new();
        let mut active = 0usize;
        s.all(active, 4);
        assert_eq!(s.delete_list(4, None), vec![0, 1, 2, 3]);
        assert_eq!(s.delete_list(4, Some(1)), vec![0, 2, 3]);
        // a stale index past the end is not counted either
        assert_eq!(s.delete_list(2, None), vec![0, 1]);
    }

    #[test]
    fn clearing_and_pruning_leave_no_ghosts() {
        let mut s = Selection::new();
        let mut active = 0usize;
        s.all(active, 3);
        assert!(s.is_multi());
        s.clear();
        assert!(s.is_empty());
        assert!(s.picked(1, 1), "back to the plain single selection");
        let mut s = Selection::new();
        s.all(active, 6);
        s.prune(3);
        assert_eq!(s.delete_list(3, None), vec![0, 1, 2]);
        let _ = row_names(0);
    }
}
