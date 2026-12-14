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

/// How the ring changes colour when the state changes.
///
/// The obvious way, lerping the two colours in RGB, passes through a third colour
/// in the middle: pink to green goes through olive, and olive is a state the app
/// does not have. These are the two ways out, and which one is right is a matter
/// of how they look in motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingColour {
    /// What it does today: one stroke whose colour is the blend of the two.
    Blend,
    /// The old colour fades out and the new one fades in at the same radius, so
    /// the ring is briefly dimmer but never a colour that is neither state.
    Dip,
    /// The colour changes in one frame, at the midpoint, and only the mark
    /// carries the transition. Nothing ever shows a third colour.
    Cut,
}

/// How to paint the ring: the opacity of the colour being left and of the one
/// being taken up. Never both at once except in `Blend`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingPaint {
    pub from_a: f32,
    pub to_a: f32,
}

/// The ring's paint for a cross-fade at `conn`.
pub fn ring_paint(conn: f32, how: RingColour) -> RingPaint {
    let conn = conn.clamp(0.0, 1.0);
    match how {
        RingColour::Blend => RingPaint {
            from_a: 1.0,
            to_a: conn,
        },
        RingColour::Dip => {
            let a = (1.0 - 2.0 * conn).abs();
            if conn < 0.5 {
                RingPaint { from_a: a, to_a: 0.0 }
            } else {
                RingPaint { from_a: 0.0, to_a: a }
            }
        }
        RingColour::Cut => {
            if conn < 0.5 {
                RingPaint { from_a: 1.0, to_a: 0.0 }
            } else {
                RingPaint { from_a: 0.0, to_a: 1.0 }
            }
        }
    }
}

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

/// Whether the disc is still moving, and therefore whether it is worth a frame.
///
/// False in both settled states, and false in the middle of an attempt whose
/// burst is over: the ring is whole and the outline square sits still until the
/// phase changes, so a connecting window costs nothing after its first 180 ms.
pub fn moving(conn: f32, attempt: Option<f32>) -> bool {
    if attempt.map(|p| p < 1.0).unwrap_or(false) {
        return true;
    }
    let conn = conn.clamp(0.0, 1.0);
    conn > 0.0 && conn < 1.0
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
        for conn in [0.0f32, 0.5, 1.0] {
            let last = frame(conn, Some(1.0));
            let still = frame(conn, None);
            assert_eq!(last.ring, still.ring, "the burst left the ring unfinished");
            assert_eq!(last.conn, still.conn);
            // the one thing that differs is the outline, and it ends with the
            // attempt: a settled disc has none, a running one keeps it
            assert!(still.hollow < 0.001, "a settled disc drew an outline");
            assert!(last.hollow > 0.999, "an attempt lost its outline");
        }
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

    /// The two ways of changing the ring's colour never show a colour that is
    /// neither state: the old and the new are never both on, and the dip leaves
    /// the ring dim but never mixed.
    #[test]
    fn the_ring_never_shows_a_colour_that_is_neither_state() {
        for i in 0..=200 {
            let conn = i as f32 / 200.0;
            for how in [RingColour::Dip, RingColour::Cut] {
                let p = ring_paint(conn, how);
                assert!(
                    p.from_a == 0.0 || p.to_a == 0.0,
                    "{how:?} showed both colours at conn {conn:.2}: {:?}",
                    p
                );
            }
            // the dip keeps something on screen and the cut keeps it solid
            let dip = ring_paint(conn, RingColour::Dip);
            assert!(dip.from_a.max(dip.to_a) <= 1.0);
            let cut = ring_paint(conn, RingColour::Cut);
            assert_eq!(cut.from_a.max(cut.to_a), 1.0, "the cut left a gap");
        }
        // and the blend is the one that does show both, which is the point
        let mid = ring_paint(0.5, RingColour::Blend);
        assert!(mid.from_a > 0.0 && mid.to_a > 0.0);
    }

    /// The disc settles to nothing: in either resting state, and in an attempt
    /// whose burst is over, it asks for no frames at all. This is the number the
    /// release note quotes - the disc does not appear in `frames by cause` once
    /// the transition has finished.
    #[test]
    fn a_settled_disc_asks_for_no_frames() {
        assert!(!moving(0.0, None), "stopped and still");
        assert!(!moving(1.0, None), "connected and still");
        assert!(!moving(1.0, Some(1.0)), "connecting, burst over");
        // and it does ask while anything is moving
        assert!(moving(0.4, None), "mid cross-fade");
        assert!(moving(0.0, Some(0.0)), "burst just started");
        assert!(moving(1.0, Some(0.5)), "burst running");
    }

    /// The burst is inside the window the app moves in, and short enough that a
    /// state change is felt rather than watched.
    #[test]
    fn the_burst_is_inside_the_motion_window() {
        const { assert!(BURST_MS >= 120, "shorter than the window the app moves in") };
        const { assert!(BURST_MS <= BURST_SLOWEST_MS) };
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

    /// The ring's colour hand-off, for the picture that decides between the three
    /// ways of doing it. Off unless `V2R_RING_JSON` names a file.
    #[test]
    fn the_ring_storyboard_numbers() {
        let Some(path) = std::env::var_os("V2R_RING_JSON") else {
            return;
        };
        let steps = [0u64, 50, 100, 150, BURST_MS];
        let mut rows: Vec<String> = Vec::new();
        for (name, how) in [
            ("blend", RingColour::Blend),
            ("dip", RingColour::Dip),
            ("cut", RingColour::Cut),
        ] {
            for ms in steps {
                let p = (ms as f32 / BURST_MS as f32).clamp(0.0, 1.0);
                let conn = 1.0 - anim::curve(p);
                let f = frame(conn, None);
                let paint = ring_paint(conn, how);
                rows.push(format!(
                    "  {{\"how\": \"{name}\", \"ms\": {ms}, \"ring\": {:.4}, \"conn\": {:.4}, \"from_a\": {:.4}, \"to_a\": {:.4}, \"triangle\": {:.4}, \"square\": {:.4}}}",
                    f.ring,
                    f.conn,
                    paint.from_a,
                    paint.to_a,
                    f.triangle(),
                    f.square()
                ));
            }
        }
        std::fs::write(path, format!("[\n{}\n]\n", rows.join(",\n"))).expect("the ring storyboard");
    }
}
