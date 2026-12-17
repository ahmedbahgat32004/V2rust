//! Frames drawn while the window was not on screen.
//!
//! A minimised window is still `WS_VISIBLE` to Windows, so `is_visible()` says
//! yes and the loop keeps drawing: the app sits in the taskbar all day and
//! spends frames nobody sees. The vendored eframe patch treats minimised as not
//! shown, and this counts what still got through, so the claim is a number in
//! the diagnostics rather than a sentence in a comment.
//!
//! The number to want is zero. It is printed in the bundle as "frames drawn
//! while minimised", and a five-minute minimise that leaves anything above zero
//! means something is asking for a frame the window cannot use.

use std::sync::atomic::{AtomicU64, Ordering};

static HIDDEN_FRAMES: AtomicU64 = AtomicU64::new(0);

/// One frame drawn while the window was minimised.
pub fn hidden_frame() {
    HIDDEN_FRAMES.fetch_add(1, Ordering::Relaxed);
}

pub fn hidden_frames() -> u64 {
    HIDDEN_FRAMES.load(Ordering::Relaxed)
}

pub fn reset() {
    HIDDEN_FRAMES.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_counter_starts_at_zero_and_counts_what_it_is_given() {
        super::reset();
        assert_eq!(super::hidden_frames(), 0, "a fresh process has drawn nothing hidden");
        for i in 1..=3 {
            super::hidden_frame();
            assert_eq!(super::hidden_frames(), i);
        }
        super::reset();
        assert_eq!(super::hidden_frames(), 0);
    }
}
