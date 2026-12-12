//! Where the window's scrollbar thumb sits inside its bar.
//!
//! egui 0.29's `ScrollArea` has no option for which side its scrollbar is on,
//! and the window needs one: the bar is a quiet rail down the edge, and the
//! edge follows the language the same way the rail does (see `ui::page_scroll`).
//! So the window hides egui's bar, reserves a strip of its own on the side it
//! wants, and draws the thumb there.
//!
//! The geometry is here, pure, because it is the half of that work which can be
//! checked without a window: the thumb never leaves its track, the top of the
//! track is the top of the content, and dragging the thumb down by a fraction
//! moves the content by the same fraction. The other half - the strip on the
//! right side of a page in Arabic - needs his screen.

/// The narrowest a thumb may get. A thumb too small to see is a bar that cannot
/// be dragged, and a list that cannot be reached.
pub const MIN_THUMB: f32 = 24.0;

/// A thumb's place inside its track: `top` is measured from the track's top, so
/// the caller adds its own origin and never has to know the track's position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thumb {
    pub top: f32,
    pub height: f32,
}

/// The thumb for this content in this track, or `None` when the content fits
/// and there is nothing to scroll.
///
/// A non-finite or degenerate size answers `None` rather than a rectangle
/// somewhere off the page: a nested scroll area inside another one reports the
/// size it was given, and that is not always a size a bar can be drawn in.
pub fn thumb(track_h: f32, view: f32, content: f32, offset: f32) -> Option<Thumb> {
    if !track_h.is_finite() || !view.is_finite() || !content.is_finite() || !offset.is_finite() {
        return None;
    }
    if track_h <= 1.0 || view <= 0.0 || content <= view + 0.5 {
        return None;
    }
    let h = (track_h * (view / content)).clamp(MIN_THUMB, track_h);
    let max_offset = content - view;
    let t = if max_offset > 0.0 {
        (offset / max_offset).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(Thumb {
        top: t * (track_h - h),
        height: h,
    })
}

/// The scroll offset that puts the thumb's top at `top` inside the track.
///
/// This is the drag, inverted: the pointer moves the thumb, and the content
/// moves by whatever fraction the thumb moved. `top` may be past either end,
/// because a drag can be; the answer is clamped to the content, so the thumb
/// cannot be dragged off its track and the list cannot be scrolled past its
/// own ends.
pub fn offset_for_thumb_top(track_h: f32, view: f32, content: f32, top: f32) -> f32 {
    if !track_h.is_finite() || !view.is_finite() || !content.is_finite() || !top.is_finite() {
        return 0.0;
    }
    let Some(t) = thumb(track_h, view, content, 0.0) else {
        return 0.0;
    };
    let room = track_h - t.height;
    if room <= 0.0 {
        return 0.0;
    }
    let frac = (top / room).clamp(0.0, 1.0);
    frac * (content - view).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing to scroll is no bar at all: a thumb on a page that already fits
    /// would claim there is more to see.
    #[test]
    fn a_page_that_fits_has_no_thumb() {
        assert!(thumb(300.0, 300.0, 300.0, 0.0).is_none());
        assert!(thumb(300.0, 300.0, 120.0, 0.0).is_none(), "content shorter than the view");
        assert!(thumb(300.0, 300.0, 300.4, 0.0).is_none(), "half a pixel is not a scroll");
        assert!(thumb(300.0, 300.0, 301.0, 0.0).is_some());
    }

    /// A size that cannot be drawn in is no bar either: an infinite or zero
    /// track would put the thumb somewhere that is not on the page.
    #[test]
    fn a_track_that_cannot_be_drawn_in_has_no_thumb() {
        assert!(thumb(0.0, 100.0, 1000.0, 0.0).is_none());
        assert!(thumb(f32::INFINITY, 100.0, 1000.0, 0.0).is_none());
        assert!(thumb(300.0, f32::INFINITY, 1000.0, 0.0).is_none());
        assert!(thumb(300.0, 100.0, f32::NAN, 0.0).is_none());
        assert!(thumb(300.0, 0.0, 1000.0, 0.0).is_none());
    }

    /// The thumb's length is the share of the content the view shows, and the
    /// ends are exact: at the top of the content the thumb is at the top of the
    /// track, and at the bottom of the content it is at the bottom.
    #[test]
    fn the_thumb_is_the_share_you_can_see_and_its_ends_are_exact() {
        let (track, view, content) = (300.0f32, 100.0f32, 400.0f32);
        let t = thumb(track, view, content, 0.0).expect("scrollable");
        assert!((t.height - 75.0).abs() < 0.01, "a quarter of the content, {}", t.height);
        assert!((t.top - 0.0).abs() < 0.01, "at the top: {}", t.top);
        let end = thumb(track, view, content, content - view).expect("scrollable");
        assert!(
            (end.top + end.height - track).abs() < 0.01,
            "at the bottom the thumb ends at the track's end: {} + {}",
            end.top,
            end.height
        );
        // and half way down is half of the room the thumb has to move in
        let half = thumb(track, view, content, (content - view) / 2.0).expect("scrollable");
        assert!((half.top - (track - t.height) / 2.0).abs() < 0.01, "{}", half.top);
    }

    /// A long list gives a thumb that stops shrinking at MIN_THUMB: it has to
    /// stay something a pointer can catch.
    #[test]
    fn a_long_list_keeps_a_thumb_you_can_grab() {
        let t = thumb(300.0, 100.0, 100_000.0, 0.0).expect("scrollable");
        assert_eq!(t.height, MIN_THUMB);
        // and it still travels the whole track
        let end = thumb(300.0, 100.0, 100_000.0, 100_000.0 - 100.0).expect("scrollable");
        assert!((end.top + end.height - 300.0).abs() < 0.01);
    }

    /// The thumb only ever moves forwards as the content scrolls, and it never
    /// leaves the track whatever it is handed.
    #[test]
    fn the_thumb_never_leaves_its_track() {
        let (track, view, content) = (240.0f32, 90.0f32, 1300.0f32);
        let mut last = -1.0;
        for i in 0..=40 {
            let offset = (content - view) * i as f32 / 40.0;
            let t = thumb(track, view, content, offset).expect("scrollable");
            assert!(t.top >= -0.01, "top {} at offset {offset}", t.top);
            assert!(t.top + t.height <= track + 0.01, "bottom {} at offset {offset}", t.top + t.height);
            assert!(t.top > last, "the thumb went backwards at offset {offset}");
            last = t.top;
        }
        // an offset past the end (a wheel can deliver one) is not a thumb past
        // the end
        let past = thumb(track, view, content, 9999.0).expect("scrollable");
        assert!((past.top + past.height - track).abs() < 0.01);
        let before = thumb(track, view, content, -50.0).expect("scrollable");
        assert!(before.top.abs() < 0.01);
    }

    /// The drag and the drawing agree: putting the thumb where the pointer
    /// says and then drawing the thumb from that offset gives back the same
    /// place. Without this a drag drifts away from the pointer.
    #[test]
    fn dragging_the_thumb_and_drawing_it_agree() {
        let (track, view, content) = (300.0f32, 120.0f32, 900.0f32);
        for i in 0..=20 {
            let top = (track - thumb(track, view, content, 0.0).unwrap().height) * i as f32 / 20.0;
            let offset = offset_for_thumb_top(track, view, content, top);
            let t = thumb(track, view, content, offset).expect("scrollable");
            assert!((t.top - top).abs() < 0.01, "asked for {top}, drew {}", t.top);
            assert!(offset >= 0.0 && offset <= content - view + 0.01, "offset {offset}");
        }
    }

    /// A drag past either end stops at the content's own ends rather than
    /// scrolling into nothing.
    #[test]
    fn a_drag_past_the_end_stops_at_the_end() {
        let (track, view, content) = (300.0f32, 120.0f32, 900.0f32);
        assert_eq!(offset_for_thumb_top(track, view, content, -80.0), 0.0);
        assert!((offset_for_thumb_top(track, view, content, 999.0) - (content - view)).abs() < 0.01);
        // and a page that fits never scrolls, whatever the pointer did
        assert_eq!(offset_for_thumb_top(300.0, 300.0, 300.0, 100.0), 0.0);
    }
}
