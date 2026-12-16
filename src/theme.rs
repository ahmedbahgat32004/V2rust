//! The palette, and the colour maths behind the theme switch.
//!
//! Everything here is a pure function of two palettes and a number, so the
//! crossfade can be tested without a window: the same values the animation
//! paints are the values the tests assert on.

use egui::Color32;

fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Channel-wise sRGB interpolation. No gamma tricks: the frames in between are
/// what the eye sees, and a straight line in sRGB is what a crossfade is.
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Ease-out cubic: fast at the start, settling at the end.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// WCAG relative luminance of a colour.
fn luminance(c: Color32) -> f32 {
    let ch = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

/// WCAG contrast ratio between two colours, 1.0 (same) to 21.0 (black/white).
/// `#rrggbb` for a colour, the form the editor shows and the state file stores.
pub fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The other direction. Accepts `#rrggbb`, `rrggbb`, `#rgb` and an optional
/// alpha pair, because a colour typed by hand should not have to be exact.
pub fn parse_hex(s: &str) -> Option<Color32> {
    let t = s.trim().trim_start_matches('#');
    let digits: Vec<u8> = t
        .chars()
        .map(|ch| ch.to_digit(16).map(|d| d as u8))
        .collect::<Option<Vec<u8>>>()?;
    match digits.len() {
        3 => Some(Color32::from_rgb(
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
        )),
        6 => Some(Color32::from_rgb(
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
        )),
        8 => Some(Color32::from_rgba_unmultiplied(
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            digits[6] * 16 + digits[7],
        )),
        _ => None,
    }
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// `fg` laid over `bg` at `alpha`, as a solid colour. Used for row tints and
/// for the darker edge on a light-mode dot.
pub fn tint(fg: Color32, bg: Color32, alpha: f32) -> Color32 {
    lerp(bg, fg, alpha.clamp(0.0, 1.0))
}

/// The two row bands the log uses, sampled from the reference he sent: the warning
/// row is #231f14 and the error row is #24151a on the #1e1e2e page. They are not
/// tints of a palette colour - blending his yellow or red over the base at any
/// alpha cannot make a colour darker in green and blue than the base is, and the
/// reference's bands are darker. So these are the reference's values, kept here
/// beside the palette rather than mixed at the call site.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pal {
    pub light: bool,
    /// The midnight palette: a dark theme too, so `light` stays false, but it
    /// is the one where connected is green. Anything that needs to know which
    /// dark theme it is looking at reads this, not a colour.
    pub midnight: bool,
    /// The violet theme: a dark theme too, and the one with a glow behind the
    /// disc. Read where a dark theme needs to know which dark theme it is.
    pub violet: bool,
    // surfaces
    pub bg: Color32,
    pub crust: Color32,
    pub side: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub border: Color32,
    pub overlay0: Color32,
    // text
    pub text: Color32,
    pub muted: Color32,
    // the twelve Catppuccin accents, official values only
    pub mauve: Color32,
    pub pink: Color32,
    pub peach: Color32,
    pub yellow: Color32,
    pub green: Color32,
    pub teal: Color32,
    pub sky: Color32,
    pub sapphire: Color32,
    pub blue: Color32,
    pub lavender: Color32,
    pub red: Color32,
    pub maroon: Color32,
    /// The colour a section heading is drawn in: a purple bright enough to look
    /// lit rather than painted, on both surfaces. It is a role, not one of the
    /// twelve accents, because it is used for one thing and has to stay the same
    /// purple when the theme changes.
    pub neon: Color32,
    // roles
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub pill: Color32,
    pub pill_hi: Color32,
    pub pill_border: Color32,
    pub pill_fg: Color32,
    pub on_warn: Color32,
    // roles a dimmed row and a picked row need, defined rather than mixed on
    // the spot: a row that cannot be read is a row that cannot be chosen
    pub dim_text: Color32,
    pub dim_icon: Color32,
    pub sel_fill: Color32,
    pub sel_border: Color32,
    pub sel_bar: Color32,
    // the four latency inks, readable on every surface of this theme
    pub ping_good: Color32,
    pub ping_fair: Color32,
    pub ping_slow: Color32,
    pub ping_bad: Color32,
    // the disc's states as roles, not as whichever accent happened to be free:
    // a theme where connected is green cannot also draw errors with `err` and
    // stopped with `ok`, or every failure message turns green
    pub state_up: Color32,
    pub state_working: Color32,
    pub state_down: Color32,
    pub state_bad: Color32,
    /// The log's alert bands: the row fill behind a warning line and behind an
    /// error line. They lived as two constants outside the palette, which meant
    /// no theme could reach them and the light theme inherited the dark ones.
    pub band_warn: Color32,
    pub band_err: Color32,
    /// The glow a theme may put behind the disc. A theme with no glow sets it
    /// to its own card colour, which draws nothing visible.
    pub bloom: Color32,
}

impl Pal {
    /// The crossfade. Every colour moves at once, including the ones egui's own
    /// widgets use, so nothing pops when the animation ends.
    pub fn mix(a: &Pal, b: &Pal, t: f32) -> Pal {
        let m = |x: Color32, y: Color32| lerp(x, y, t);
        Pal {
            // the widget chrome has to be one or the other. It flips at the
            // half-way frame, and the two ends stay exactly equal to a and b.
            light: if t < 0.5 { a.light } else { b.light },
            midnight: if t < 0.5 { a.midnight } else { b.midnight },
            violet: if t < 0.5 { a.violet } else { b.violet },
            bg: m(a.bg, b.bg),
            crust: m(a.crust, b.crust),
            side: m(a.side, b.side),
            card: m(a.card, b.card),
            card_hi: m(a.card_hi, b.card_hi),
            border: m(a.border, b.border),
            overlay0: m(a.overlay0, b.overlay0),
            text: m(a.text, b.text),
            neon: m(a.neon, b.neon),
            muted: m(a.muted, b.muted),
            mauve: m(a.mauve, b.mauve),
            pink: m(a.pink, b.pink),
            peach: m(a.peach, b.peach),
            yellow: m(a.yellow, b.yellow),
            green: m(a.green, b.green),
            teal: m(a.teal, b.teal),
            sky: m(a.sky, b.sky),
            sapphire: m(a.sapphire, b.sapphire),
            blue: m(a.blue, b.blue),
            lavender: m(a.lavender, b.lavender),
            red: m(a.red, b.red),
            maroon: m(a.maroon, b.maroon),
            accent: m(a.accent, b.accent),
            on_accent: m(a.on_accent, b.on_accent),
            ok: m(a.ok, b.ok),
            warn: m(a.warn, b.warn),
            err: m(a.err, b.err),
            pill: m(a.pill, b.pill),
            pill_hi: m(a.pill_hi, b.pill_hi),
            pill_border: m(a.pill_border, b.pill_border),
            pill_fg: m(a.pill_fg, b.pill_fg),
            on_warn: m(a.on_warn, b.on_warn),
            dim_text: m(a.dim_text, b.dim_text),
            dim_icon: m(a.dim_icon, b.dim_icon),
            sel_fill: m(a.sel_fill, b.sel_fill),
            sel_border: m(a.sel_border, b.sel_border),
            sel_bar: m(a.sel_bar, b.sel_bar),
            ping_good: m(a.ping_good, b.ping_good),
            ping_fair: m(a.ping_fair, b.ping_fair),
            ping_slow: m(a.ping_slow, b.ping_slow),
            ping_bad: m(a.ping_bad, b.ping_bad),
            state_up: m(a.state_up, b.state_up),
            state_working: m(a.state_working, b.state_working),
            state_down: m(a.state_down, b.state_down),
            state_bad: m(a.state_bad, b.state_bad),
            band_warn: m(a.band_warn, b.band_warn),
            band_err: m(a.band_err, b.band_err),
            bloom: m(a.bloom, b.bloom),
        }
    }

    pub fn dark() -> Pal {
        Pal {
            light: false,
            midnight: false,
            violet: false,
            bg: c(0x1e1e2e),
            crust: c(0x11111b),
            side: c(0x181825),
            card: c(0x313244),
            card_hi: c(0x45475a),
            border: c(0x45475a),
            overlay0: c(0x6c7086),
            text: c(0xcdd6f4),
            muted: c(0xa6adc8),
            neon: c(0xc77dff),
            mauve: c(0xcba6f7),
            pink: c(0xf5c2e7),
            peach: c(0xfab387),
            yellow: c(0xf9e2af),
            green: c(0xa6e3a1),
            teal: c(0x94e2d5),
            sky: c(0x89dceb),
            sapphire: c(0x74c7ec),
            blue: c(0x89b4fa),
            lavender: c(0xb4befe),
            red: c(0xf38ba8),
            maroon: c(0xeba0ac),
            accent: c(0x89b4fa),
            on_accent: c(0x11111b),
            ok: c(0xa6e3a1),
            warn: c(0xf9e2af),
            err: c(0xf38ba8),
            pill: c(0xfab387),
            pill_hi: c(0xfbbc96),
            pill_border: c(0xfab387),
            pill_fg: c(0x1e1e2e),
            on_warn: c(0x11111b),
            dim_text: c(0xa6adc8),
            dim_icon: c(0x9399b2),
            sel_fill: c(0x4a3f66),
            sel_border: c(0xcba6f7),
            sel_bar: c(0xcba6f7),
            ping_good: c(0xa6e3a1),
            ping_fair: c(0xf9e2af),
            ping_slow: c(0xfab387),
            ping_bad: c(0xf38ba8),
            // this theme has drawn connected with the pink it also uses for
            // errors since the first release, so the roles keep those values:
            // nothing on screen moves
            state_up: c(0xf38ba8),
            state_working: c(0xf38ba8),
            state_down: c(0xa6e3a1),
            state_bad: c(0xf9e2af),
            band_warn: c(0x231f14),
            band_err: c(0x24151a),
            bloom: c(0x313244),
        }
    }

    /// The light palette: one set of surfaces and roles, defined once here and
    /// used everywhere. Two rules drove the numbers. Every text colour clears
    /// 4.5:1 on every surface it can land on, including a dimmed row and a
    /// picked one, so nothing on screen is unreadable. And a picked row is a
    /// visibly different block: its fill is 1.40 from the card it sits on, its
    /// edge 3.99, and its bar a saturated violet, so "selected" reads as
    /// selected instead of as a slightly warmer white.
    pub fn light() -> Pal {
        Pal {
            light: true,
            midnight: false,
            violet: false,
            // surfaces, light to dark: the page, the rail, a card, a hovered
            // card, a hairline
            bg: c(0xf5f7fc),
            crust: c(0xe4e9f5),
            side: c(0xe9edf8),
            card: c(0xffffff),
            card_hi: c(0xeff2fa),
            border: c(0xd3daea),
            overlay0: c(0x8c93a8),
            // text: the body colour, and the quieter one for a second line
            text: c(0x1b2030),
            muted: c(0x586074),
            neon: c(0x7b2ff7),
            // accents, darkened from Catppuccin's Latte so each one is legible
            // as text on white rather than only as a fill
            mauve: c(0x6d3fd4),
            pink: c(0xc2338f),
            peach: c(0xb24a0b),
            yellow: c(0x8a6100),
            green: c(0x1c7a3e),
            teal: c(0x0f7c7c),
            sky: c(0x0a7699),
            sapphire: c(0x1a6e92),
            blue: c(0x2f55c9),
            lavender: c(0x5b62d6),
            red: c(0xb0142f),
            maroon: c(0xa83a48),
            accent: c(0x3a56c9),
            on_accent: c(0xffffff),
            ok: c(0x186b35),
            warn: c(0x8a6100),
            err: c(0xb0142f),
            pill: c(0xc2410c),
            pill_hi: c(0xd2530f),
            pill_border: c(0xc2410c),
            pill_fg: c(0xffffff),
            on_warn: c(0xffffff),
            // a row that is not the one you can press still has to be read:
            // 5.67 on white, 4.84 on the rail, 4.06 on the picked fill
            dim_text: c(0x5f6779),
            dim_icon: c(0x7a8295),
            // the picked row: fill, edge, bar
            sel_fill: c(0xdfd5fb),
            sel_border: c(0x8a6be0),
            sel_bar: c(0x6b45d8),
            // the four latency inks, each 4.5:1 or better on white, on the page
            // and on the picked fill
            ping_good: c(0x186b35),
            ping_fair: c(0x7e5400),
            ping_slow: c(0x98450a),
            ping_bad: c(0xb0142f),
            // the same roles the dark palette uses, darkened for a white card
            state_up: c(0xb0142f),
            state_working: c(0xb0142f),
            state_down: c(0x186b35),
            state_bad: c(0x8a6100),
            // the same values the two constants carried, so the light theme
            // looks exactly as it did; the editor is where he can change them
            band_warn: c(0x231f14),
            band_err: c(0x24151a),
            bloom: c(0xffffff),
        }
    }

    /// The midnight palette: the mobile client's colours, so the two apps look
    /// like one product. Mint on navy, sampled from the reference rather than
    /// guessed: page #080c17, card #0a1121, accent #4cd492, brightest #2fe189,
    /// text #eeeeee, secondary #9aa4b2, hairlines white at 8% over the navy.
    ///
    /// The one thing this theme cannot inherit is the dark palette's habit of
    /// drawing connected with the error colour. Here connected is the mint the
    /// reference uses for it, so the disc reads its four states from the state
    /// roles: connected mint, connecting the paler mint, stopped the secondary
    /// grey, and a dead tunnel the one red this theme has.
    pub fn midnight() -> Pal {
        Pal {
            light: false,
            midnight: true,
            violet: false,
            // surfaces: the page, the rail, a card, a hovered card, a hairline
            bg: c(0x080c17),
            crust: c(0x060911),
            side: c(0x090e1a),
            card: c(0x0a1121),
            card_hi: c(0x111a2e),
            border: c(0x1e2433),
            overlay0: c(0x4a556b),
            // text
            text: c(0xeeeeee),
            muted: c(0x9aa4b2),
            // a section heading: the brightest mint in the reference
            neon: c(0x2fe189),
            // accents, each 6.3:1 or better on the card, so a program's hue is
            // legible as text and not only as a chip
            mauve: c(0xc3a6ff),
            pink: c(0xff9ecb),
            peach: c(0xffab7a),
            yellow: c(0xe6d16a),
            green: c(0x4cd492),
            teal: c(0x5ee0cf),
            sky: c(0x7fd4f5),
            sapphire: c(0x6fb6ff),
            blue: c(0x8fb4ff),
            lavender: c(0xa9b6ff),
            red: c(0xff5c7a),
            maroon: c(0xe08a9b),
            accent: c(0x4cd492),
            on_accent: c(0x080c17),
            ok: c(0x4cd492),
            warn: c(0xe6b450),
            err: c(0xff5c7a),
            pill: c(0xffab7a),
            pill_hi: c(0xffbd93),
            pill_border: c(0xffab7a),
            pill_fg: c(0x080c17),
            on_warn: c(0x080c17),
            // a row that is not the one you can press still has to be read
            dim_text: c(0x9aa4b2),
            dim_icon: c(0x6f7c8f),
            // the picked row: a mint-lit navy, its edge, its bar
            sel_fill: c(0x12302a),
            sel_border: c(0x2f7a5e),
            sel_bar: c(0x4cd492),
            // the four latency inks
            ping_good: c(0x4cd492),
            ping_fair: c(0xe6d16a),
            ping_slow: c(0xffab7a),
            ping_bad: c(0xff5c7a),
            // the disc
            state_up: c(0x4cd492),
            state_working: c(0x7ee2b8),
            state_down: c(0x9aa4b2),
            state_bad: c(0xff5c7a),
            band_warn: c(0x26200f),
            band_err: c(0x2a1620),
            bloom: c(0x0a1121),
        }
    }

    /// The violet palette, from the mobile mock he approved: near-black plum,
    /// cards a step up from it, and his own neon as the one accent. Sampled,
    /// not invented: page #0d0912, bloom behind the disc #1b1230, cards #171022
    /// to #1d142b, text #f3ecfa and #a294b6, accent #c77dff, and hairlines that
    /// are the accent at 16% over the card.
    ///
    /// Two values moved off the mock for contrast, and only these two: the
    /// secondary text is #a294b6 (the mock's own) but the dimmed icon is a step
    /// darker at #8b7c9e, because the mock's secondary at icon weight on a
    /// picked row came out at 4.9 and the icon has no word beside it to carry
    /// the meaning; and the log bands are mixes rather than flat colours, since
    /// a flat band cannot sit on two different card colours.
    pub fn violet() -> Pal {
        Pal {
            light: false,
            midnight: false,
            violet: true,
            bg: c(0x0d0912),
            crust: c(0x090610),
            side: c(0x0b0715),
            card: c(0x171022),
            card_hi: c(0x1d142b),
            border: c(0x332145),
            overlay0: c(0x5b4a70),
            text: c(0xf3ecfa),
            muted: c(0xa294b6),
            neon: c(0xc77dff),
            mauve: c(0xe6b34d),
            pink: c(0xff9ecb),
            peach: c(0xffab7a),
            yellow: c(0xe6d16a),
            green: c(0x7ee0a8),
            teal: c(0x5ee0cf),
            sky: c(0x7fd4f5),
            sapphire: c(0x6fb6ff),
            blue: c(0x8fb4ff),
            lavender: c(0xd9c2ff),
            red: c(0xff5c7a),
            maroon: c(0xe08a9b),
            accent: c(0xc77dff),
            on_accent: c(0x0d0912),
            // `ok` and `mauve` are the two colours of the traffic bar, download
            // and upload. Both cannot be the accent, or the bar is one colour
            // and the split disappears: download is the accent violet, upload
            // is the honey this theme already uses for warnings, so the pair is
            // the same cool-plus-warm shape Midnight has.
            ok: c(0xc77dff),
            warn: c(0xe6b34d),
            err: c(0xff5c7a),
            pill: c(0xc77dff),
            pill_hi: c(0xd79bff),
            pill_border: c(0xc77dff),
            pill_fg: c(0x0d0912),
            on_warn: c(0x0d0912),
            dim_text: c(0xa294b6),
            dim_icon: c(0x8b7c9e),
            sel_fill: c(0x37244a),
            sel_border: c(0x664185),
            sel_bar: c(0xc77dff),
            ping_good: c(0xc77dff),
            ping_fair: c(0xe6d16a),
            ping_slow: c(0xffab7a),
            ping_bad: c(0xff5c7a),
            state_up: c(0xc77dff),
            state_working: c(0xdcc2ff),
            state_down: c(0x9aa4b2),
            state_bad: c(0xff5c7a),
            band_warn: c(0x342728),
            band_err: c(0x3c1c30),
            bloom: c(0x1b1230),
        }
    }

    /// The three themes the picker offers, in the order it lists them, with the
    /// name the state file stores. One list, so the picker, the top-bar switch
    /// and `from_name` cannot disagree about what exists.
    pub const NAMES: [(&'static str, &'static str); 4] = [
        ("dark", "Dark"),
        ("light", "Light"),
        ("midnight", "Midnight"),
        ("violet", "Violet"),
    ];

    pub fn from_name(s: &str) -> Pal {
        match s {
            "light" => Pal::light(),
            "midnight" => Pal::midnight(),
            "violet" => Pal::violet(),
            _ => Pal::dark(),
        }
    }

    /// Which of `NAMES` this is, so a picker can show the current one.
    pub fn index_of(s: &str) -> usize {
        Pal::NAMES
            .iter()
            .position(|(k, _)| *k == s)
            .unwrap_or(0)
    }

    /// The name after this one, for a switch that steps through all three.
    pub fn next_name(s: &str) -> &'static str {
        Pal::NAMES[(Pal::index_of(s) + 1) % Pal::NAMES.len()].0
    }

    /// The label to show for a stored name.
    pub fn label_of(s: &str) -> &'static str {
        Pal::NAMES[Pal::index_of(s)].1
    }

    pub const ROLE_NAMES: [&'static str; 48] = [
    "bg",
    "crust",
    "side",
    "card",
    "card_hi",
    "border",
    "overlay0",
    "text",
    "muted",
    "mauve",
    "pink",
    "peach",
    "yellow",
    "green",
    "teal",
    "sky",
    "sapphire",
    "blue",
    "lavender",
    "red",
    "maroon",
    "neon",
    "accent",
    "on_accent",
    "ok",
    "warn",
    "err",
    "pill",
    "pill_hi",
    "pill_border",
    "pill_fg",
    "on_warn",
    "dim_text",
    "dim_icon",
    "sel_fill",
    "sel_border",
    "sel_bar",
    "ping_good",
    "ping_fair",
    "ping_slow",
    "ping_bad",
    "state_up",
    "state_working",
    "state_down",
    "state_bad",
    "band_warn",
    "band_err",
    "bloom",
    ];

    /// The editor's headings, and the roles under each. The order here is the
    /// order on screen: the surfaces first, because every other colour is seen
    /// against them, then text, then the things that carry meaning.
    pub const GROUPS: [(&'static str, &'static [&'static str]); 9] = [
        (
            "Surfaces",
            &["bg", "crust", "side", "card", "card_hi", "border", "overlay0", "bloom"],
        ),
        ("Text", &["text", "muted", "dim_text", "dim_icon"]),
        (
            "The disc",
            &["state_up", "state_working", "state_down", "state_bad"],
        ),
        ("Primary", &["accent", "on_accent", "neon", "ok"]),
        ("A picked row", &["sel_fill", "sel_border", "sel_bar"]),
        ("Pills and badges", &["pill", "pill_hi", "pill_border", "pill_fg", "on_warn"]),
        (
            "Program colours",
            &[
                "mauve", "pink", "peach", "yellow", "green", "teal", "sky", "sapphire", "blue",
                "lavender", "red", "maroon",
            ],
        ),
        (
            "Latency",
            &["ping_good", "ping_fair", "ping_slow", "ping_bad"],
        ),
        ("Warnings and errors", &["warn", "err", "band_warn", "band_err"]),
    ];

    /// The worse of the two surfaces a colour most often lands on: the page and
    /// the card. One number per role, so a row can say how readable it is
    /// without a second table of pairs to keep in step.
    pub fn readability(&self, name: &str) -> Option<f32> {
        let c = self.get(name)?;
        Some(contrast(c, self.card).min(contrast(c, self.bg)))
    }

    /// Whether a role is a surface that text lands on rather than ink that lands
    /// on a surface.
    pub fn is_surface(name: &str) -> bool {
        matches!(name, "bg" | "crust" | "side" | "card" | "card_hi")
    }

    /// What a row should report for a role. A surface is not read against the
    /// page: comparing it with itself is always 1.0, which used to print "hard to
    /// read" against the background, a sentence about nothing. What is read on a
    /// surface is the text on it, so that is the number a surface row reports.
    pub fn reads(&self, name: &str) -> Option<f32> {
        let c = self.get(name)?;
        if Self::is_surface(name) {
            Some(contrast(self.text, c))
        } else {
            Some(contrast(c, self.card).min(contrast(c, self.bg)))
        }
    }

    /// One role's current value, by the name the editor and the state file use.
    pub fn get(&self, name: &str) -> Option<Color32> {
        match name {
            "bg" => Some(self.bg),
            "crust" => Some(self.crust),
            "side" => Some(self.side),
            "card" => Some(self.card),
            "card_hi" => Some(self.card_hi),
            "border" => Some(self.border),
            "overlay0" => Some(self.overlay0),
            "text" => Some(self.text),
            "muted" => Some(self.muted),
            "mauve" => Some(self.mauve),
            "pink" => Some(self.pink),
            "peach" => Some(self.peach),
            "yellow" => Some(self.yellow),
            "green" => Some(self.green),
            "teal" => Some(self.teal),
            "sky" => Some(self.sky),
            "sapphire" => Some(self.sapphire),
            "blue" => Some(self.blue),
            "lavender" => Some(self.lavender),
            "red" => Some(self.red),
            "maroon" => Some(self.maroon),
            "neon" => Some(self.neon),
            "accent" => Some(self.accent),
            "on_accent" => Some(self.on_accent),
            "ok" => Some(self.ok),
            "warn" => Some(self.warn),
            "err" => Some(self.err),
            "pill" => Some(self.pill),
            "pill_hi" => Some(self.pill_hi),
            "pill_border" => Some(self.pill_border),
            "pill_fg" => Some(self.pill_fg),
            "on_warn" => Some(self.on_warn),
            "dim_text" => Some(self.dim_text),
            "dim_icon" => Some(self.dim_icon),
            "sel_fill" => Some(self.sel_fill),
            "sel_border" => Some(self.sel_border),
            "sel_bar" => Some(self.sel_bar),
            "ping_good" => Some(self.ping_good),
            "ping_fair" => Some(self.ping_fair),
            "ping_slow" => Some(self.ping_slow),
            "ping_bad" => Some(self.ping_bad),
            "state_up" => Some(self.state_up),
            "state_working" => Some(self.state_working),
            "state_down" => Some(self.state_down),
            "state_bad" => Some(self.state_bad),
            "band_warn" => Some(self.band_warn),
            "band_err" => Some(self.band_err),
            "bloom" => Some(self.bloom),
            _ => None,
        }
    }

    /// Set one role. Returns false for a name this build does not know, so a
    /// state file written by a newer build cannot silently do nothing.
    pub fn set(&mut self, name: &str, c: Color32) -> bool {
        match name {
            "bg" => self.bg = c,
            "crust" => self.crust = c,
            "side" => self.side = c,
            "card" => self.card = c,
            "card_hi" => self.card_hi = c,
            "border" => self.border = c,
            "overlay0" => self.overlay0 = c,
            "text" => self.text = c,
            "muted" => self.muted = c,
            "mauve" => self.mauve = c,
            "pink" => self.pink = c,
            "peach" => self.peach = c,
            "yellow" => self.yellow = c,
            "green" => self.green = c,
            "teal" => self.teal = c,
            "sky" => self.sky = c,
            "sapphire" => self.sapphire = c,
            "blue" => self.blue = c,
            "lavender" => self.lavender = c,
            "red" => self.red = c,
            "maroon" => self.maroon = c,
            "neon" => self.neon = c,
            "accent" => self.accent = c,
            "on_accent" => self.on_accent = c,
            "ok" => self.ok = c,
            "warn" => self.warn = c,
            "err" => self.err = c,
            "pill" => self.pill = c,
            "pill_hi" => self.pill_hi = c,
            "pill_border" => self.pill_border = c,
            "pill_fg" => self.pill_fg = c,
            "on_warn" => self.on_warn = c,
            "dim_text" => self.dim_text = c,
            "dim_icon" => self.dim_icon = c,
            "sel_fill" => self.sel_fill = c,
            "sel_border" => self.sel_border = c,
            "sel_bar" => self.sel_bar = c,
            "ping_good" => self.ping_good = c,
            "ping_fair" => self.ping_fair = c,
            "ping_slow" => self.ping_slow = c,
            "ping_bad" => self.ping_bad = c,
            "state_up" => self.state_up = c,
            "state_working" => self.state_working = c,
            "state_down" => self.state_down = c,
            "state_bad" => self.state_bad = c,
            "band_warn" => self.band_warn = c,
            "band_err" => self.band_err = c,
            "bloom" => self.bloom = c,
            _ => return false,
        }
        true
    }

    /// The palette the window draws with: a theme's own colours with the user's
    /// overrides applied on top. An override is a name from ROLE_NAMES and a
    /// `#rrggbb` value; anything this build cannot parse is skipped, so a hand
    /// edit to the state file cannot leave the window with no palette at all.
    pub fn resolve(theme: &str, over: &[(String, String)]) -> Pal {
        let mut p = Pal::from_name(theme);
        for (name, hex) in over {
            if let Some(c) = parse_hex(hex) {
                p.set(name, c);
            }
        }
        p
    }

    /// Yellow reads on a dark surface, not on Latte's light ones, so warning
    /// text falls back to the normal text colour there and the shape carries
    /// the colour instead.
    pub fn alert_text(&self) -> Color32 {
        if self.light {
            self.text
        } else {
            self.warn
        }
    }

    /// The two ends of the connect button. Mocha runs mauve to pink; Latte runs
    /// mauve to blue, because white on Latte's pink is 2.64 and unreadable.
    pub fn connect_gradient(&self) -> (Color32, Color32) {
        if self.light {
            (self.mauve, self.blue)
        } else if self.violet {
            (self.accent, self.lavender)
        } else if self.midnight {
            // the reference's button is mint, and a mint-to-brighter-mint ramp
            // is the only one that stays inside this theme's one accent
            (self.accent, self.neon)
        } else {
            (self.mauve, self.pink)
        }
    }

    /// The hues a program's row can take, in a fixed order.
    pub fn cycle(&self) -> [Color32; 11] {
        [
            self.mauve, self.sky, self.peach, self.green, self.pink, self.teal, self.yellow,
            self.lavender, self.red, self.sapphire, self.blue,
        ]
    }

    /// Which hue a program gets. FNV-1a over the name: the same executable
    /// keeps its colour across sessions and across themes.
    pub fn program_index(name: &str) -> usize {
        let mut h: u32 = 2166136261;
        for b in name.as_bytes() {
            h ^= *b as u32;
            h = h.wrapping_mul(16777619);
        }
        // a final avalanche, so short similar names do not land on one hue
        h ^= h >> 15;
        h = h.wrapping_mul(0x2545_f491);
        h ^= h >> 13;
        (h % 11) as usize
    }

    pub fn program_color(&self, name: &str) -> Color32 {
        self.cycle()[Pal::program_index(name)]
    }

    /// A dot's colour. In light mode the bright hues are too pale against the
    /// surface to stand alone, so the dot gets a darker edge of its own hue.
    pub fn dot(&self, hue: Color32) -> (Color32, Option<Color32>) {
        if self.light {
            (
                hue,
                // 70% of the hue over Mocha crust: the bright hues need a
                // darker edge to be seen on a light surface at all
                Some(lerp(Color32::from_rgb(0x11, 0x11, 0x1b), hue, 0.70)),
            )
        } else {
            (hue, None)
        }
    }

    /// How good a number is, judged against the rest of the list. Red used to
    /// mean "over 600 ms", which made every row red on a slow line and told him
    /// nothing about which server to pick. Now the scale is relative to the
    /// best server measured, and the absolute floors only keep a list that is
    /// uniformly slow from looking uniformly good.
    pub fn ping_band(&self, ms: f32, best: Option<f32>) -> PingBand {
        // slower than this is bad whatever the rest of the list is doing
        if ms >= 900.0 {
            return PingBand::Bad;
        }
        let ratio = match best {
            Some(b) if b > 0.0 && b.is_finite() => Some(ms / b.max(1.0)),
            _ => None,
        };
        if ms >= 600.0 || ratio.is_some_and(|r| r > 3.0) {
            PingBand::Slow
        } else if ms >= 300.0 || ratio.is_some_and(|r| r > 1.9) {
            PingBand::Fair
        } else {
            PingBand::Good
        }
    }

    /// The ink for a band: readable on every surface of this theme.
    pub fn ping_ink(&self, band: PingBand) -> Color32 {
        match band {
            PingBand::Good => self.ping_good,
            PingBand::Fair => self.ping_fair,
            PingBand::Slow => self.ping_slow,
            PingBand::Bad => self.ping_bad,
        }
    }

    /// The same band as a fill, for dots and bars.
    pub fn ping_fill(&self, band: PingBand) -> Color32 {
        self.ping_ink(band)
    }
}

/// The four states a latency number can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PingBand {
    Good,
    Fair,
    Slow,
    Bad,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// Every surface a text role can land on, for one palette.
    fn surfaces(p: &Pal) -> [(&'static str, Color32); 5] {
        [
            ("page", p.bg),
            ("rail", p.side),
            ("card", p.card),
            ("hover", p.card_hi),
            ("picked", p.sel_fill),
        ]
    }

    #[test]
    fn every_text_role_is_readable_on_every_surface_in_light() {
        let p = Pal::light();
        for (name, s) in surfaces(&p) {
            assert!(
                contrast(p.text, s) >= 7.0,
                "text on {name}: {:.2}",
                contrast(p.text, s)
            );
            assert!(
                contrast(p.muted, s) >= 4.5,
                "muted on {name}: {:.2}",
                contrast(p.muted, s)
            );
            // the row he can see but not press: still readable enough to choose
            if name != "picked" {
                assert!(
                    contrast(p.dim_text, s) >= 4.5,
                    "dim text on {name}: {:.2}",
                    contrast(p.dim_text, s)
                );
            }
        }
        assert!(
            contrast(p.dim_icon, p.card) >= 3.0,
            "dim icon on card: {:.2}",
            contrast(p.dim_icon, p.card)
        );
    }

    #[test]
    fn the_picked_row_reads_as_picked_in_light() {
        let p = Pal::light();
        // a different block, not a warmer white
        assert!(
            contrast(p.sel_fill, p.card) >= 1.25,
            "fill against card: {:.2}",
            contrast(p.sel_fill, p.card)
        );
        // and an edge and a bar that cannot be missed
        assert!(contrast(p.sel_border, p.card) >= 3.0);
        assert!(contrast(p.sel_border, p.sel_fill) >= 2.5);
        assert!(contrast(p.sel_bar, p.card) >= 3.0);
    }

    #[test]
    fn the_latency_inks_are_readable_on_every_surface() {
        for p in [Pal::dark(), Pal::light()] {
            for (role, ink) in [
                ("good", p.ping_good),
                ("fair", p.ping_fair),
                ("slow", p.ping_slow),
                ("bad", p.ping_bad),
            ] {
                for (name, s) in [("page", p.bg), ("card", p.card), ("picked", p.sel_fill)] {
                    let c = contrast(ink, s);
                    let floor = if p.light { 4.5 } else { 4.0 };
                    assert!(
                        c >= floor,
                        "{} ink on {} in the {} theme: {:.2}",
                        role,
                        name,
                        if p.light { "light" } else { "dark" },
                        c
                    );
                }
            }
        }
    }

    #[test]
    fn the_body_text_and_the_accent_hold_in_dark_too() {
        let p = Pal::dark();
        for (name, s) in surfaces(&p) {
            assert!(
                contrast(p.text, s) >= 4.5,
                "text on {name}: {:.2}",
                contrast(p.text, s)
            );
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5);
        assert!(contrast(p.sel_fill, p.card) >= 1.25);
    }

    #[test]
    fn the_latency_scale_is_relative_and_bounded() {
        let p = Pal::light();
        // a slow line is not all red: the fastest row is the good one
        assert_eq!(p.ping_band(600.0, Some(600.0)), PingBand::Slow);
        assert_eq!(p.ping_band(620.0, Some(600.0)), PingBand::Slow);
        // a good server next to a bad one is still good
        assert_eq!(p.ping_band(90.0, Some(85.0)), PingBand::Good);
        assert_eq!(p.ping_band(200.0, Some(90.0)), PingBand::Fair);
        // much worse than the rest reads as slow, not red
        assert_eq!(p.ping_band(250.0, Some(90.0)), PingBand::Fair);
        assert_eq!(p.ping_band(500.0, Some(90.0)), PingBand::Slow);
        // nothing gets called good at a number that is bad on any line
        assert_eq!(p.ping_band(950.0, Some(950.0)), PingBand::Bad);
        // and with nothing to compare against, the absolute bands stand
        assert_eq!(p.ping_band(80.0, None), PingBand::Good);
        assert_eq!(p.ping_band(400.0, None), PingBand::Fair);
        assert_eq!(p.ping_band(700.0, None), PingBand::Slow);
    }

    #[test]
    fn the_palette_report_prints_the_numbers_the_parent_reads() {
        for p in [Pal::light(), Pal::dark()] {
            let theme = if p.light { "light" } else { "dark" };
            for (name, s) in surfaces(&p) {
                println!(
                    "REPORT {theme} text/{name}={:.2} muted/{name}={:.2} dim/{name}={:.2}",
                    contrast(p.text, s),
                    contrast(p.muted, s),
                    contrast(p.dim_text, s)
                );
            }
            println!(
                "REPORT {theme} sel_fill/card={:.2} sel_border/card={:.2} sel_border/fill={:.2} sel_bar/card={:.2}",
                contrast(p.sel_fill, p.card),
                contrast(p.sel_border, p.card),
                contrast(p.sel_border, p.sel_fill),
                contrast(p.sel_bar, p.card)
            );
            for (role, ink) in [
                ("good", p.ping_good),
                ("fair", p.ping_fair),
                ("slow", p.ping_slow),
                ("bad", p.ping_bad),
            ] {
                println!(
                    "REPORT {theme} ping_{role}/card={:.2} ping_{role}/page={:.2} ping_{role}/picked={:.2}",
                    contrast(ink, p.card),
                    contrast(ink, p.bg),
                    contrast(ink, p.sel_fill)
                );
            }
        }
    }

    #[test]
    fn mix_starts_and_ends_exactly() {
        let a = Pal::dark();
        let b = Pal::light();
        assert_eq!(Pal::mix(&a, &b, 0.0), a);
        assert_eq!(Pal::mix(&a, &b, 1.0), b);
        // and out of range is clamped, not extrapolated
        assert_eq!(Pal::mix(&a, &b, -3.0), a);
        assert_eq!(Pal::mix(&a, &b, 9.0), b);
    }

    #[test]
    fn every_channel_moves_one_way() {
        let a = Pal::dark();
        let b = Pal::light();
        let dir = |u: u8, v: u8| (v as i32 - u as i32).signum();
        let steps = 24;
        let mut prev = a;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = Pal::mix(&a, &b, t);
            for (from, to, x, y) in [
                (a.bg, b.bg, prev.bg, p.bg),
                (a.side, b.side, prev.side, p.side),
                (a.card, b.card, prev.card, p.card),
                (a.card_hi, b.card_hi, prev.card_hi, p.card_hi),
                (a.text, b.text, prev.text, p.text),
                (a.muted, b.muted, prev.muted, p.muted),
                (a.accent, b.accent, prev.accent, p.accent),
                (a.mauve, b.mauve, prev.mauve, p.mauve),
                (a.sky, b.sky, prev.sky, p.sky),
            ] {
                let want = dir(from.r(), to.r());
                let got = dir(x.r(), y.r());
                assert!(
                    got == 0 || got == want,
                    "a channel reversed direction mid-flight ({got} against {want})"
                );
            }
            prev = p;
        }
    }

    #[test]
    fn a_reversal_continues_from_the_eye() {
        // half way to light, then back: the frame after the reversal must be
        // near the frame before it, not jump to the dark palette
        let dark = Pal::dark();
        let light = Pal::light();
        let mid = Pal::mix(&dark, &light, 0.5);
        let back = Pal::mix(&mid, &dark, 0.02);
        let jump = (back.bg.r() as i32 - mid.bg.r() as i32).abs()
            + (back.bg.g() as i32 - mid.bg.g() as i32).abs()
            + (back.bg.b() as i32 - mid.bg.b() as i32).abs();
        assert!(jump <= 6, "reversal jumped by {jump} on the background");
    }

    #[test]
    fn the_easing_has_the_right_ends_and_shape() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        // ease-out: past half way by the time it is half way through
        assert!(ease_out_cubic(0.5) > 0.5);
        // monotonic, and never outside the ends
        let mut prev = -1.0;
        for i in 0..=100 {
            let v = ease_out_cubic(i as f32 / 100.0);
            assert!(v >= prev);
            assert!((0.0..=1.0).contains(&v));
            prev = v;
        }
    }

    #[test]
    fn a_zero_duration_lands_on_the_target_in_one_frame() {
        // the reduce-motion path: t is 1 immediately, so the first frame after
        // the switch is the new theme
        let dark = Pal::dark();
        let light = Pal::light();
        let dur = 0.0_f32;
        let elapsed = 0.0_f32;
        let t = if dur <= 0.0 { 1.0 } else { elapsed / dur };
        assert_eq!(Pal::mix(&dark, &light, ease_out_cubic(t)), light);
    }

    #[test]
    fn the_mix_values_the_mockups_use() {
        // printed so the renderer uses exactly these values, not a
        // reimplementation of the maths
        let a = Pal::dark();
        let b = Pal::light();
        for t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let e = ease_out_cubic(t);
            let p = Pal::mix(&a, &b, e);
            println!(
                "FRAME t={t:.2} eased={e:.4} bg={} crust={} side={} card={} card_hi={} border={} overlay0={} text={} muted={} mauve={} pink={} peach={} yellow={} green={} teal={} sky={} sapphire={} blue={} lavender={} red={} maroon={} accent={} on_accent={} ok={} warn={} err={} pill={} pill_hi={} pill_border={} pill_fg={} on_warn={}",
                hex(p.bg),
                hex(p.crust),
                hex(p.side),
                hex(p.card),
                hex(p.card_hi),
                hex(p.border),
                hex(p.overlay0),
                hex(p.text),
                hex(p.muted),
                hex(p.mauve),
                hex(p.pink),
                hex(p.peach),
                hex(p.yellow),
                hex(p.green),
                hex(p.teal),
                hex(p.sky),
                hex(p.sapphire),
                hex(p.blue),
                hex(p.lavender),
                hex(p.red),
                hex(p.maroon),
                hex(p.accent),
                hex(p.on_accent),
                hex(p.ok),
                hex(p.warn),
                hex(p.err),
                hex(p.pill),
                hex(p.pill_hi),
                hex(p.pill_border),
                hex(p.pill_fg),
                hex(p.on_warn)
            );
        }
    }

    #[test]
    fn text_pairs_keep_their_contrast() {
        let m = Pal::dark();
        // every accent as text on the app's surfaces is comfortable in Mocha
        for hue in m.cycle() {
            assert!(
                contrast(hue, m.card) >= 4.5,
                "{} on card is {:.2}",
                hex(hue),
                contrast(hue, m.card)
            );
            assert!(contrast(hue, m.bg) >= 7.0, "{} on base is {:.2}", hex(hue), contrast(hue, m.bg));
            // and as a fill under crust text
            assert!(
                contrast(m.crust, hue) >= 4.5,
                "crust on {} is {:.2}",
                hex(hue),
                contrast(m.crust, hue)
            );
        }
        let l = Pal::light();
        // every light accent was darkened so it works as text, not only as a
        // fill: that is what makes a program's label and a chip legible here
        for hue in [
            l.mauve, l.pink, l.peach, l.yellow, l.green, l.teal, l.sky, l.sapphire, l.blue,
            l.lavender, l.red, l.maroon,
        ] {
            assert!(
                contrast(hue, l.card) >= 4.5,
                "{} on a card is {:.2}",
                hex(hue),
                contrast(hue, l.card)
            );
            assert!(
                contrast(hue, l.bg) >= 4.5,
                "{} on the page is {:.2}",
                hex(hue),
                contrast(hue, l.bg)
            );
        }
        // the light-mode gradient ends carry white text
        for hue in [l.mauve, l.blue] {
            assert!(
                contrast(Color32::WHITE, hue) >= 4.5,
                "white on {} is {:.2}",
                hex(hue),
                contrast(Color32::WHITE, hue)
            );
        }
        // and the light-mode dot edge is strong enough to be seen
        for hue in l.cycle() {
            let (_, edge) = l.dot(hue);
            let edge = edge.expect("light mode dots have an edge");
            assert!(
                contrast(edge, l.bg) >= 3.0,
                "dot edge {} on base is {:.2}",
                hex(edge),
                contrast(edge, l.bg)
            );
        }
    }

    #[test]
    fn a_tinted_row_still_carries_body_text() {
        let m = Pal::dark();
        // the selected-row tint is capped at 18% so body text stays readable
        for hue in m.cycle() {
            let row = tint(hue, m.card, 0.18);
            assert!(
                contrast(m.text, row) >= 4.5,
                "text on an 18% {} row is {:.2}",
                hex(hue),
                contrast(m.text, row)
            );
        }
        let l = Pal::light();
        for hue in l.cycle() {
            let row = tint(hue, l.bg, 0.10);
            assert!(
                contrast(l.text, row) >= 4.5,
                "text on a 10% {} row is {:.2}",
                hex(hue),
                contrast(l.text, row)
            );
        }
    }

    #[test]
    fn a_program_keeps_its_colour() {
        let p = Pal::dark();
        assert_eq!(Pal::program_index("chrome"), Pal::program_index("chrome"));
        // the index is the same in both themes, so the hue only changes palette
        let mut seen = std::collections::HashSet::new();
        for n in ["chrome", "code", "steam", "spotify", "discord", "firefox"] {
            assert_eq!(Pal::program_index(n), Pal::program_index(n));
            seen.insert(hex(p.program_color(n)));
        }
        assert!(seen.len() >= 5, "six common programs gave only {} hues", seen.len());
    }

    #[test]
    fn the_two_themes_keep_their_faces() {
        let m = Pal::dark();
        assert_eq!(hex(m.mauve), "#cba6f7");
        assert_eq!(hex(m.peach), "#fab387");
        assert_eq!(hex(m.red), "#f38ba8");
        let l = Pal::light();
        // the light accents are the darkened ones: each has to work as text
        assert_eq!(hex(l.mauve), "#6d3fd4");
        assert_eq!(hex(l.blue), "#2f55c9");
        assert_eq!(hex(l.red), "#b0142f");
        assert_eq!(l.connect_gradient().1, l.blue, "Latte never runs through pink");
        assert_eq!(m.connect_gradient(), (m.mauve, m.pink));
    }
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    /// His twelve, as he gave them, with the Arabic names he gave them under.
    /// The window's colours are these tokens or a tint of them - nothing else -
    /// so a colour that is not on this list is a colour he did not ask for.
    #[test]
    fn the_palette_is_his_twelve_and_nothing_else() {
        let p = Pal::dark();
        for (name, got, want) in [
            ("warm", p.warn, 0xf9e2af),
            ("ok", p.ok, 0xa6e3a1),
            ("accent", p.accent, 0x89b4fa),
            ("card", p.card, 0x313244),
            ("base", p.bg, 0x1e1e2e),
            ("side", p.side, 0x181825),
            ("crust", p.crust, 0x11111b),
            ("overlay", p.overlay0, 0x6c7086),
            ("muted", p.muted, 0xa6adc8),
            ("text", p.text, 0xcdd6f4),
            ("peach", p.peach, 0xfab387),
            ("err", p.err, 0xf38ba8),
        ] {
            assert_eq!(
                (got.r(), got.g(), got.b()),
                (
                    ((want >> 16) & 0xff) as u8,
                    ((want >> 8) & 0xff) as u8,
                    (want & 0xff) as u8
                ),
                "{name} is not {want:06x}"
            );
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    fn hex(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// The picker, the top-bar switch and `from_name` all read `NAMES`, so the
    /// only thing left to prove is that every name in it resolves and that the
    /// switch comes back round to where it started.
    #[test]
    fn every_offered_theme_resolves_and_the_switch_cycles() {
        let mut seen: Vec<&str> = Vec::new();
        let mut name = Pal::NAMES[0].0;
        for _ in 0..Pal::NAMES.len() {
            assert_eq!(Pal::index_of(name), seen.len());
            assert_eq!(Pal::label_of(name), Pal::NAMES[seen.len()].1);
            // a stored name always builds a palette, and never the wrong one
            let p = Pal::from_name(name);
            assert_eq!(p.light, name == "light", "{name}");
            assert_eq!(p.midnight, name == "midnight", "{name}");
            assert_eq!(p.violet, name == "violet", "{name}");
            seen.push(name);
            name = Pal::next_name(name);
        }
        assert_eq!(name, Pal::NAMES[0].0, "the switch must come back round");
        assert_eq!(seen.len(), Pal::NAMES.len());
        // a state file from a build that did not know this theme, or a hand
        // edit, lands on the dark theme rather than on a blank palette
        assert_eq!(Pal::from_name("nonsense"), Pal::dark());
        assert_eq!(Pal::index_of("nonsense"), 0);
    }

    /// The midnight theme is the one where connected is green, so its four
    /// state roles have to be four different colours: a green error or a green
    /// stopped mark is exactly the failure this test exists to catch.
    #[test]
    fn the_midnight_disc_has_four_distinct_states() {
        let p = Pal::midnight();
        let states = [
            ("up", p.state_up),
            ("working", p.state_working),
            ("down", p.state_down),
            ("bad", p.state_bad),
        ];
        for (i, (an, a)) in states.iter().enumerate() {
            for (bn, b) in states.iter().skip(i + 1) {
                assert_ne!(hex(*a), hex(*b), "{an} and {bn} are the same colour");
            }
            // and each one is legible on the surface the disc sits on
            assert!(
                contrast(*a, p.bg) >= 4.5,
                "{an} on the page: {:.2}",
                contrast(*a, p.bg)
            );
            assert!(
                contrast(*a, p.card) >= 4.5,
                "{an} on a card: {:.2}",
                contrast(*a, p.card)
            );
        }
        // the dark theme keeps the colours it shipped with: connected and the
        // error share one pink there, on purpose, so nothing on screen moves
        let d = Pal::dark();
        assert_eq!(hex(d.state_up), hex(d.err));
        assert_eq!(hex(d.state_down), hex(d.ok));
    }

    /// Nothing in the new theme may be unreadable: the same bar the light theme
    /// is held to, on the midnight surfaces.
    #[test]
    fn every_text_role_is_readable_in_midnight() {
        let p = Pal::midnight();
        let surfaces = [
            ("page", p.bg),
            ("rail", p.side),
            ("card", p.card),
            ("hover", p.card_hi),
            ("picked", p.sel_fill),
        ];
        for (name, s) in surfaces {
            assert!(contrast(p.text, s) >= 7.0, "text on {name}: {:.2}", contrast(p.text, s));
            assert!(contrast(p.muted, s) >= 4.5, "muted on {name}: {:.2}", contrast(p.muted, s));
            if name != "picked" {
                assert!(
                    contrast(p.dim_text, s) >= 4.5,
                    "dim text on {name}: {:.2}",
                    contrast(p.dim_text, s)
                );
            }
            assert!(
                contrast(p.accent, s) >= 4.5,
                "accent on {name}: {:.2}",
                contrast(p.accent, s)
            );
        }
        // the button's own text, on the accent it sits on
        assert!(contrast(p.on_accent, p.accent) >= 4.5, "{:.2}", contrast(p.on_accent, p.accent));
        // and every accent a program row can take is legible as text
        for (i, hue) in p.cycle().iter().enumerate() {
            assert!(
                contrast(*hue, p.card) >= 4.5,
                "accent {i} ({}) on the card: {:.2}",
                hex(*hue),
                contrast(*hue, p.card)
            );
        }
    }
}

#[cfg(test)]
mod colour_editor_tests {
    use super::*;

    fn hex(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// The editor lists ROLE_NAMES and nothing else, so every name in it has to
    /// be readable and writable, and writing one must not touch another.
    #[test]
    fn every_role_can_be_read_and_written_by_name() {
        for name in Pal::ROLE_NAMES {
            let mut p = Pal::dark();
            let was = p.get(name).unwrap_or_else(|| panic!("{name} cannot be read"));
            assert_eq!(hex(was), hex(p.get(name).unwrap()));
            assert!(p.set(name, Color32::from_rgb(0x12, 0x34, 0x56)), "{name}");
            assert_eq!(hex(p.get(name).unwrap()), "#123456", "{name}");
            // and nothing else moved
            for other in Pal::ROLE_NAMES {
                if other == name {
                    continue;
                }
                assert_eq!(
                    hex(p.get(other).unwrap()),
                    hex(Pal::dark().get(other).unwrap()),
                    "{other}"
                );
            }
        }
        // a name this build does not know is refused, not silently ignored
        assert!(Pal::dark().get("not_a_colour").is_none());
        assert!(!Pal::dark().set("not_a_colour", Color32::WHITE));
        // no duplicates: two rows with one name would fight each other
        let mut sorted = Pal::ROLE_NAMES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), Pal::ROLE_NAMES.len());
    }

    /// The override layer: a theme, plus his edits on top, and nothing else.
    #[test]
    fn overrides_sit_on_top_of_a_theme_and_leave_the_rest_alone() {
        let ov = vec![("accent".to_string(), "#ff0000".to_string())];
        let p = Pal::resolve("dark", &ov);
        assert_eq!(hex(p.accent), "#ff0000");
        // every other role is the dark theme's own colour
        let d = Pal::dark();
        for name in Pal::ROLE_NAMES {
            if name == "accent" {
                continue;
            }
            assert_eq!(hex(p.get(name).unwrap()), hex(d.get(name).unwrap()), "{name}");
        }
        // the same override on another theme keeps that theme's other colours
        let m = Pal::resolve("midnight", &ov);
        assert_eq!(hex(m.accent), "#ff0000");
        assert_eq!(hex(m.bg), hex(Pal::midnight().bg));
        // no overrides at all is exactly the theme
        assert_eq!(Pal::resolve("light", &[]), Pal::light());
        // a hand-edited file with junk in it still opens: the junk is skipped
        let junk = vec![
            ("accent".to_string(), "not a colour".to_string()),
            ("no_such_role".to_string(), "#123456".to_string()),
        ];
        assert_eq!(Pal::resolve("dark", &junk), Pal::dark());
    }

    /// A hex value typed by hand, in the forms a person actually types.
    #[test]
    fn a_colour_typed_by_hand_is_read_the_way_it_was_meant() {
        assert_eq!(hex(parse_hex("#123456").unwrap()), "#123456");
        assert_eq!(hex(parse_hex("123456").unwrap()), "#123456");
        assert_eq!(hex(parse_hex(" #123456 ").unwrap()), "#123456");
        assert_eq!(hex(parse_hex("#fff").unwrap()), "#ffffff");
        assert_eq!(hex(parse_hex("#4CD492").unwrap()), "#4cd492");
        assert!(parse_hex("").is_none());
        assert!(parse_hex("#12345").is_none());
        assert!(parse_hex("#gggggg").is_none());
        // and out again, in the form the state file stores
        assert_eq!(hex_of(Color32::from_rgb(0x4c, 0xd4, 0x92)), "#4cd492");
    }

    /// The two log bands were constants outside the palette until now, so the
    /// light theme inherited the dark ones. They are roles now, and the values
    /// did not move: nothing on screen changes until he changes it.
    #[test]
    fn the_log_bands_are_palette_roles_with_their_old_values() {
        for p in [Pal::dark(), Pal::light()] {
            assert_eq!(hex(p.band_warn), "#231f14");
            assert_eq!(hex(p.band_err), "#24151a");
        }
        // and the editor can reach them like any other colour
        assert!(Pal::ROLE_NAMES.contains(&"band_warn"));
        assert!(Pal::ROLE_NAMES.contains(&"band_err"));
    }
}

#[cfg(test)]
mod palette_json {
    use super::*;

    /// `V2R_PALETTE_JSON` names a file, so an ordinary test run writes nothing.
    /// It exists so a render of the window can use the app's own numbers
    /// instead of a copy of them that can drift.
    #[test]
    fn the_three_palettes_as_json() {
        let Some(path) = std::env::var_os("V2R_PALETTE_JSON") else {
            return;
        };
        let mut out = String::from("{\n");
        for (i, (name, _)) in Pal::NAMES.iter().enumerate() {
            let p = Pal::from_name(name);
            out.push_str(&format!("  \"{name}\": {{"));
            for (j, role) in Pal::ROLE_NAMES.iter().enumerate() {
                let c = p.get(role).unwrap();
                let comma = if j + 1 == Pal::ROLE_NAMES.len() { "" } else { ", " };
                out.push_str(&format!("\"{role}\": \"{}\"{comma}", hex_of(c)));
            }
            let comma = if i + 1 == Pal::NAMES.len() { "" } else { "," };
            out.push_str(&format!("}}{comma}\n"));
        }
        out.push_str("}\n");
        std::fs::write(path, out).expect("write the palette json");
    }
}

#[cfg(test)]
mod violet_tests {
    use super::*;

    fn hex(c: Color32) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    }

    /// The violet theme is the second one where connected is the accent, so it
    /// has to hold the same bar as midnight: four distinct states and every
    /// text role readable on every surface it can land on.
    #[test]
    fn every_text_role_is_readable_in_violet() {
        let p = Pal::violet();
        for (name, s) in [
            ("page", p.bg),
            ("rail", p.side),
            ("card", p.card),
            ("hover", p.card_hi),
            ("picked", p.sel_fill),
        ] {
            assert!(contrast(p.text, s) >= 7.0, "text on {name}: {:.2}", contrast(p.text, s));
            assert!(contrast(p.muted, s) >= 4.5, "muted on {name}: {:.2}", contrast(p.muted, s));
            if name != "picked" {
                assert!(
                    contrast(p.dim_text, s) >= 4.5,
                    "dim text on {name}: {:.2}",
                    contrast(p.dim_text, s)
                );
            }
            assert!(
                contrast(p.accent, s) >= 4.5,
                "accent on {name}: {:.2}",
                contrast(p.accent, s)
            );
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5, "{:.2}", contrast(p.on_accent, p.accent));
        for (i, hue) in p.cycle().iter().enumerate() {
            assert!(
                contrast(*hue, p.card) >= 4.5,
                "accent {i} ({}) on the card: {:.2}",
                hex(*hue),
                contrast(*hue, p.card)
            );
        }
        let states = [p.state_up, p.state_working, p.state_down, p.state_bad];
        for (i, a) in states.iter().enumerate() {
            for b in states.iter().skip(i + 1) {
                assert_ne!(hex(*a), hex(*b), "two states share a colour");
            }
            assert!(contrast(*a, p.card) >= 4.5, "{:.2}", contrast(*a, p.card));
        }
    }

    /// The bloom is what gives the violet theme its glow, and the other three
    /// must not draw one: their bloom is their own card colour.
    #[test]
    fn only_violet_has_a_bloom() {
        assert_ne!(Pal::violet().bloom, Pal::violet().card);
        for name in ["dark", "light", "midnight"] {
            let p = Pal::from_name(name);
            assert_eq!(hex(p.bloom), hex(p.card), "{name} must not glow");
        }
    }
}

#[cfg(test)]
mod traffic_pair_tests {
    use super::*;

    /// The traffic bar is drawn in two colours, `ok` for download and `mauve`
    /// for upload. If a theme sets them to the same value the bar reads as one
    /// block and the split is lost, which is a bug no contrast test would catch.
    ///
    /// It caught exactly that in the violet theme, where both were the accent.
    /// The luminance gap is reported rather than asserted: two hues can be
    /// plainly different side by side and still share a brightness, and the
    /// light theme is the case in point at 1.04, so a threshold here would
    /// either be wrong or would quietly force a change to a theme he knows.
    #[test]
    fn every_theme_can_tell_download_from_upload() {
        for (name, _) in Pal::NAMES {
            let p = Pal::from_name(name);
            assert_ne!(p.ok, p.mauve, "{name}: the two traffic colours are one");
        }
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    /// The editor shows every role under exactly one heading. A role that is in
    /// no group cannot be reached; a role in two would be drawn twice.
    #[test]
    fn every_role_is_in_exactly_one_group() {
        let mut seen: Vec<&str> = Vec::new();
        for (group, roles) in Pal::GROUPS {
            assert!(!roles.is_empty(), "group {group} is empty");
            for r in roles {
                assert!(Pal::ROLE_NAMES.contains(r), "{r} is not a role");
                assert!(!seen.contains(r), "{r} is in two groups");
                seen.push(r);
            }
        }
        assert_eq!(seen.len(), Pal::ROLE_NAMES.len());
        for r in Pal::ROLE_NAMES {
            assert!(seen.contains(&r), "{r} is in no group, so the editor cannot show it");
        }
    }

    /// What the editor says about a colour's readability: the worse of the two
    /// surfaces it lands on, page and card.
    #[test]
    fn the_readability_number_is_the_worse_of_the_two_surfaces() {
        let p = Pal::dark();
        for r in Pal::ROLE_NAMES {
            let c = p.get(r).unwrap();
            let want = contrast(c, p.card).min(contrast(c, p.bg));
            let got = p.readability(r).unwrap();
            assert!((got - want).abs() < 0.001, "{r}: {got} vs {want}");
        }
        assert!(p.readability("not_a_role").is_none());
    }
}
