//! The disc's frame: what the circle looks like at one moment of a state change.
//!
//! The circle carries the whole state, so its motion is a short deliberate burst
//! and then stillness. Nothing here loops, nothing here moves the radius, and
//! every value is a paint property: the ring's drawn fraction, the cross-fade
//! between the stopped and connected colours, and whether the mark is an outline.
//!
//! Two rules that came out of the old animation's three faults:
//! - no arc that turns forever. The ring draws itself once, at the start of an
//!   attempt, and stays whole. At the end of the burst the frame is the settled
//!   frame, so there is nothing to keep running.
//! - the burst belongs to the attempt, not to the arrival. It starts on the
//!   click, and the arrival only retargets the colours, from wherever they are.

use crate::anim;

/// How long the burst lasts: inside the 120 to 220 ms window the app moves in.
pub const BURST_MS: u64 = 180;

/// The longest the burst may take, for the rule's test.
pub const BURST_SLOWEST_MS: u64 = 220;

/// One frame of the disc, as numbers a painter can use and a test can check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// How much of the ring is drawn, 0..1. One turn at most, then whole.
    pub ring: f32,
    /// 0 is the stopped look, 1 the connected look: the colour cross-fade.
    pub conn: f32,
    /// 1 while an attempt is running: the square is an outline, so "becoming"
    /// never reads as "already there".
    pub hollow: f32,
}

/// The hand-off between the two marks. It is sequential, not a cross-fade: two
/// marks drawn on top of each other at half opacity read as a mistake rather than
/// as a transition. The triangle leaves over the first 55 percent of the fade and
/// the square arrives over the last 55, so the two overlap only in the middle and
/// only faintly, and there is never a frame with no mark at all - an empty beat in
/// the middle reads as a dropped frame.
const TRI_GONE: f32 = 0.60;
const SQ_FROM: f32 = 0.40;

impl Frame {
    /// The triangle's opacity: leaving.
    pub fn triangle(&self) -> f32 {
        (1.0 - self.conn / TRI_GONE).clamp(0.0, 1.0)
    }

    /// The square's opacity: arriving.
    pub fn square(&self) -> f32 {
        ((self.conn - SQ_FROM) / (1.0 - SQ_FROM)).clamp(0.0, 1.0)
    }
}

/// The frame for one moment of a state change.
///
/// `conn` is the retargeted cross-fade, handed in by the caller so a second
/// click carries on from wherever the value is instead of starting again.
/// `attempt` is how far the current attempt has run, 0..1, or `None` when no
/// attempt is running.
pub fn frame(conn: f32, attempt: Option<f32>) -> Frame {
    let conn = conn.clamp(0.0, 1.0);
    match attempt {
        Some(p) => Frame {
            ring: anim::curve(p.clamp(0.0, 1.0)),
            conn,
            hollow: 1.0,
        },
        None => Frame {
            ring: 1.0,
            conn,
            hollow: 0.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The burst ends where stillness begins: at the last frame of an attempt
    /// the ring is whole, so nothing has to keep running afterwards.
    #[test]
    fn the_burst_ends_where_stillness_begins() {
        let last = frame(1.0, Some(1.0));
        let still = frame(1.0, None);
        assert_eq!(last.ring, 1.0);
        assert_eq!(last.ring, still.ring);
        assert_eq!(last.conn, still.conn);
        // the one thing that differs is the outline, and it ends with the attempt
        assert_eq!(last.hollow, 1.0);
        assert_eq!(still.hollow, 0.0);
    }

    /// The ring only ever grows: a frame that jumped backwards would be a loop
    /// starting again.
    #[test]
    fn the_ring_never_draws_backwards() {
        let mut last = 0.0;
        for i in 0..=100 {
            let f = frame(0.0, Some(i as f32 / 100.0));
            assert!(f.ring >= last, "the ring went backwards at {i}");
            last = f.ring;
        }
        assert_eq!(last, 1.0);
    }

    /// The marks hand over one after the other: neither is ever strong while the
    /// other is, and there is never a frame with no mark at all.
    #[test]
    fn the_marks_hand_over_without_a_gap_or_a_collision() {
        let mut strongest_both = 0.0f32;
        let mut weakest_any = 1.0f32;
        for i in 0..=200 {
            let f = frame(i as f32 / 200.0, None);
            strongest_both = strongest_both.max(f.triangle().min(f.square()));
            weakest_any = weakest_any.min(f.triangle().max(f.square()));
        }
        assert!(
            strongest_both < 0.2,
            "both marks were {strongest_both:.2} on screen at once"
        );
        assert!(
            weakest_any > 0.15,
            "a frame carried almost no mark at all: {weakest_any:.2}"
        );
        // and each of them is fully on at its own end of the transition
        assert_eq!(frame(0.0, None).triangle(), 1.0);
        assert_eq!(frame(1.0, None).square(), 1.0);
    }

    /// The cross-fade is the caller's, and it is clamped: a value from outside
    /// the range cannot draw a mark at negative opacity.
    #[test]
    fn the_cross_fade_is_clamped() {
        assert_eq!(frame(-3.0, None).conn, 0.0);
        assert_eq!(frame(9.0, None).conn, 1.0);
        assert_eq!(frame(0.42, None).conn, 0.42);
    }

    /// The burst is inside the window the app moves in, and short enough that a
    /// state change is felt rather than watched.
    #[test]
    fn the_burst_is_inside_the_motion_window() {
        assert!(BURST_MS >= 120, "shorter than the window the app moves in");
        assert!(BURST_MS <= BURST_SLOWEST_MS);
    }

    /// The storyboard numbers: a connect and a stop, five frames each, written
    /// out so the user can approve the shape before any of it ships. Off unless
    /// `V2R_DISC_JSON` names a file, so an ordinary test run writes nothing.
    #[test]
    fn the_storyboard_numbers() {
        let Some(path) = std::env::var_os("V2R_DISC_JSON") else {
            return;
        };
        let steps = [0u64, 50, 100, 150, BURST_MS];
        let mut rows: Vec<String> = Vec::new();
        for (name, forward) in [("connecting", true), ("stopping", false)] {
            for ms in steps {
                let p = (ms as f32 / BURST_MS as f32).clamp(0.0, 1.0);
                let eased = anim::curve(p);
                let conn = if forward { eased } else { 1.0 - eased };
                let f = if forward { frame(conn, Some(p)) } else { frame(conn, None) };
                rows.push(format!(
                    "  {{\"state\": \"{name}\", \"ms\": {ms}, \"ring\": {:.4}, \"conn\": {:.4}, \"hollow\": {:.1}, \"triangle\": {:.4}, \"square\": {:.4}}}",
                    f.ring,
                    f.conn,
                    f.hollow,
                    f.triangle(),
                    f.square()
                ));
            }
        }
        let json = format!("[\n{}\n]\n", rows.join(",\n"));
        std::fs::write(path, json).expect("the storyboard file");
    }
}
