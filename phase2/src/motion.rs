//! Motion: short, retargetable tweens.
//!
//! Every animation in the app is a value chasing a target over a fixed, short time.
//! Retargeting takes the value the screen is showing right now as the new start, so a
//! second tap mid-flight bends the motion instead of restarting it. Nothing here is a
//! loop: a tween that has arrived reports `settled`, and the caller stops asking for
//! frames.
//!
//! No egui or clock dependency: the caller passes the time in seconds, so the rules
//! below are tested on the host.

/// Pressed feedback: fast enough to feel like part of the tap.
pub const PRESS: f32 = 0.09;
/// A screen coming in or going out.
pub const SCREEN: f32 = 0.17;
/// The disc changing state.
pub const STATE: f32 = 0.20;
/// A figure rolling to a new value.
pub const FIGURE: f32 = 0.22;
/// Rows arriving in a list.
pub const ROWS: f32 = 0.19;

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t.clamp(0.0, 1.0)
}

/// Straight-line blend in plain sRGB, alpha included. Colours are 0..1 components.
pub fn blend(from: [f32; 4], to: [f32; 4], t: f32) -> [f32; 4] {
    // Exact at both ends: a colour that has arrived is the colour that was asked for.
    if t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    let t = t.clamp(0.0, 1.0);
    [
        lerp(from[0], to[0], t),
        lerp(from[1], to[1], t),
        lerp(from[2], to[2], t),
        lerp(from[3], to[3], t),
    ]
}

/// One value on its way to a target.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    started: f64,
    duration: f32,
}

impl Tween {
    /// A tween that is already at rest on `value`.
    pub fn settled_at(value: f32) -> Self {
        Self { from: value, to: value, started: 0.0, duration: 0.0 }
    }

    /// Heads for `to` from wherever it is at `now`, over `duration` seconds.
    pub fn retarget(&mut self, to: f32, now: f64, duration: f32) {
        if (to - self.to).abs() < f32::EPSILON && self.duration > 0.0 {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.started = now;
        self.duration = duration.max(0.0);
    }

    pub fn value(&self, now: f64) -> f32 {
        if self.duration <= 0.0 {
            return self.to;
        }
        let t = ((now - self.started) as f32 / self.duration).clamp(0.0, 1.0);
        lerp(self.from, self.to, ease_out_cubic(t))
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn settled(&self, now: f64) -> bool {
        self.duration <= 0.0 || (now - self.started) as f32 >= self.duration
    }
}

/// One number rolling to a new value, at full precision for byte counters.
#[derive(Clone, Copy, Debug)]
pub struct Roller {
    from: f64,
    to: f64,
    started: f64,
    duration: f32,
}

impl Roller {
    pub fn settled_at(value: f64) -> Self {
        Self { from: value, to: value, started: 0.0, duration: 0.0 }
    }

    pub fn retarget(&mut self, to: f64, now: f64, duration: f32) {
        if to == self.to && self.duration > 0.0 {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.started = now;
        self.duration = duration.max(0.0);
    }

    pub fn value(&self, now: f64) -> f64 {
        if self.duration <= 0.0 {
            return self.to;
        }
        let t = ((now - self.started) as f32 / self.duration).clamp(0.0, 1.0);
        let eased = ease_out_cubic(t) as f64;
        self.from + (self.to - self.from) * eased
    }

    pub fn settled(&self, now: f64) -> bool {
        self.duration <= 0.0 || (now - self.started) as f32 >= self.duration
    }

    /// What the roller is heading for, so a caller can tell a retarget that moves from one
    /// that repeats the same target every frame.
    pub fn target(&self) -> f64 {
        self.to
    }
}

/// How often the traffic rates may start a new roll. The sampler keeps its quarter-second
/// accuracy; this only decides how often the numbers on screen are allowed to move, because a
/// phone screen does not need a rate roller four times a second and every roll asks for frames
/// until it lands. The totals are not throttled: a byte that arrives is a byte on screen.
pub const RATE: f32 = 1.0;

/// Whether something last done at `last` is due again at `now`, over `interval` seconds.
pub fn due(last: f64, now: f64, interval: f32) -> bool {
    now - last >= interval as f64
}

/// A staggered arrival: row `index` of `count` starts a little after the one before
/// it, and the whole list is done in `ROWS` plus the stagger.
pub fn stagger(index: usize, progress: f32) -> f32 {
    let delay = (index as f32 * 0.35 / 6.0).min(0.45);
    let span = (1.0 - delay).max(0.25);
    ease_out_cubic(((progress - delay) / span).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_roll_is_due_once_a_second_and_not_before() {
        assert!(!due(10.0, 10.25, RATE), "a quarter second after the last roll is too soon");
        assert!(!due(10.0, 10.75, RATE));
        assert!(due(10.0, 11.0, RATE), "a second later it is due");
        assert!(due(10.0, 14.5, RATE), "and it does not need to be exact");
    }

    #[test]
    fn a_tween_arrives_and_reports_settled() {
        let mut tween = Tween::settled_at(0.0);
        tween.retarget(1.0, 10.0, STATE);
        assert_eq!(tween.value(10.0), 0.0);
        assert!(!tween.settled(10.0 + STATE as f64 * 0.5));
        assert!((tween.value(10.0 + STATE as f64) - 1.0).abs() < 1e-6);
        assert!(tween.settled(10.0 + STATE as f64));
    }

    #[test]
    fn retargeting_continues_from_the_value_on_screen() {
        let mut tween = Tween::settled_at(0.0);
        tween.retarget(1.0, 0.0, 1.0);
        let midway = tween.value(0.5);
        assert!(midway > 0.0 && midway < 1.0, "{midway}");
        // Turn around halfway: no jump, and it heads back from where it was.
        tween.retarget(0.0, 0.5, 1.0);
        assert!((tween.value(0.5) - midway).abs() < 1e-6);
        assert!(tween.value(0.6) < midway);
        assert!((tween.value(1.6)).abs() < 1e-6);
    }

    #[test]
    fn retargeting_to_the_same_target_does_not_restart() {
        let mut tween = Tween::settled_at(0.0);
        tween.retarget(1.0, 0.0, 1.0);
        let midway = tween.value(0.4);
        tween.retarget(1.0, 0.4, 1.0);
        assert!((tween.value(0.4) - midway).abs() < 1e-6);
        assert!((tween.value(1.4) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_zero_length_tween_is_instant_and_settled() {
        let mut tween = Tween::settled_at(0.0);
        tween.retarget(5.0, 3.0, 0.0);
        assert_eq!(tween.value(3.0), 5.0);
        assert!(tween.settled(3.0));
    }

    #[test]
    fn the_easing_is_monotonic_and_lands_exactly() {
        let mut previous = -1.0;
        for step in 0..=100 {
            let value = ease_out_cubic(step as f32 / 100.0);
            assert!(value >= previous, "{value} after {previous}");
            previous = value;
        }
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_roller_keeps_full_precision_on_byte_counters() {
        let mut roller = Roller::settled_at(0.0);
        roller.retarget(9_007_199_254_740_993.0, 0.0, FIGURE);
        assert!((roller.value(FIGURE as f64) - 9_007_199_254_740_993.0).abs() < 1.0);
        assert!(roller.settled(FIGURE as f64));
    }

    #[test]
    fn a_roller_only_moves_while_it_is_rolling() {
        let roller = Roller::settled_at(42.0);
        assert_eq!(roller.value(100.0), 42.0);
        assert!(roller.settled(0.0));
    }

    #[test]
    fn the_blend_hits_both_ends_and_keeps_alpha() {
        let from = [0.0, 0.5, 1.0, 1.0];
        let to = [1.0, 0.5, 0.0, 0.4];
        assert_eq!(blend(from, to, 0.0), from);
        assert_eq!(blend(from, to, 1.0), to);
        let middle = blend(from, to, 0.5);
        assert!((middle[0] - 0.5).abs() < 1e-6);
        assert!((middle[3] - 0.7).abs() < 1e-6);
    }

    #[test]
    fn a_staggered_row_waits_its_turn_and_finishes_with_the_list() {
        assert_eq!(stagger(0, 0.0), 0.0);
        assert_eq!(stagger(9, 0.0), 0.0);
        assert!((stagger(0, 1.0) - 1.0).abs() < 1e-6);
        assert!((stagger(9, 1.0) - 1.0).abs() < 1e-6);
        // A later row is behind an earlier one at the same moment.
        assert!(stagger(5, 0.5) < stagger(0, 0.5));
    }
}
