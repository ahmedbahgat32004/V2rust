//! The window itself: the frame, the top bar, the rail, and the small pieces every panel draws with.

/// The two ways a page asks for its words: `tr` for a sentence and `trf` for a
/// sentence with holes in it. Every page module gets them through `use super::*`.
pub(crate) use v2rayrust::lang::{tr, trf, trf_plain};

pub(crate) mod apps;
pub(crate) mod dialogs;
/// The design package's status card.
pub(crate) mod card;
pub(crate) mod home;
/// The design package's list order and search bar.
pub(crate) mod list;
pub(crate) mod log;
pub(crate) mod resolver;
/// The design package's risk strip. Wired into Home in the next slice; the
/// module is gated on the feature so the switch build never carries it.
pub(crate) mod risk;
pub(crate) mod settings;
pub(crate) mod subs;
pub(crate) mod traffic;

use crate::*;

use eframe::egui;
use egui::{Align, Align2, Color32, FontFamily, FontId, RichText, Rounding, Stroke, TextStyle};
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use v2rayrust::admin;
use v2rayrust::diag;
use v2rayrust::core_proc::{self};
use v2rayrust::store::{self};
use v2rayrust::sysproxy::{self};
use v2rayrust::theme::{lerp, tint, Pal};
use v2rayrust::vpn::Mode;


/// The tone of a section chip: a role, so a chip never invents a colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChipTone {
    Neutral,
    Ok,
    Warn,
    Err,
}

impl App {
    /// Remember where the window is, so a relaunch opens where it was left.
    /// While the window is maximised the reported rectangle is the maximised
    /// one, so the last normal size is kept and only the flag changes.
    /// Write a state that was deliberately not written in the frame that
    /// changed it - the connect transition, where a stall is the one thing he
    /// would notice. It lands a moment later, on a frame that is being built
    /// anyway, and never in the same frame as the change.
    ///
    /// How much later is 0.2 to 1.2 seconds, not 200 ms: the window draws on an
    /// idle tick of a second, so a save that comes due just after one waits for
    /// the next. That is the point - nothing is waiting for it.
    ///
    /// Never while a pointer button is down. He may already be dragging a row
    /// by the time it comes due, and a save inside a drag frame is exactly the
    /// stall this is avoiding.
    pub(crate) fn write_deferred_save(&mut self, ctx: &egui::Context) {
        let Some(at) = self.save_due else { return };
        if at.elapsed() < Duration::from_millis(200) {
            return;
        }
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.save_due = None;
        self.save();
    }

    pub(crate) fn note_window(&mut self, ctx: &egui::Context) {
        let (rect, max) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.maximized.unwrap_or(false))
        });
        let Some(r) = rect else { return };
        let next = if max {
            let base = self.win_last.unwrap_or(store::WinRect {
                x: r.min.x,
                y: r.min.y,
                w: r.width(),
                h: r.height(),
                maximized: true,
            });
            store::WinRect {
                maximized: true,
                ..base
            }
        } else {
            store::WinRect {
                x: r.min.x,
                y: r.min.y,
                w: r.width(),
                h: r.height(),
                maximized: false,
            }
        };
        if self.win_last.map(|c| c == next).unwrap_or(false) {
            return;
        }
        self.win_last = Some(next);
        // one small file, at most once a second, and never in a frame where it
        // would matter
        if self.win_saved_at.elapsed() > Duration::from_secs(1) {
            self.win_saved_at = Instant::now();
            self.st.window = Some(next);
            self.save();
        }
    }

    /// A config or core failure: the exact text goes to the log, a sentence the
    /// user can act on goes to the window.
    pub(crate) fn log(&self, s: impl Into<String>) {
        core_proc::push(&self.logs, format!("{} {}", clock(), s.into()));
    }

    /// The theme switch is one frame: the palette is swapped and the window is
    /// drawn again in the new colours. Nothing is captured, nothing animates,
    /// and there is no code path here that can fail.

    /// The theme switch is one frame: the palette is swapped and the window is
    /// drawn again in the new colours. Nothing is captured, nothing animates,
    /// and there is no code path here that can fail.
    /// The language, applied to the running window in the same frame the setting
    /// changes: the table is read on every draw, so nothing has to be rebuilt.
    pub(crate) fn set_lang(&mut self, l: v2rayrust::lang::Lang) {
        if self.st.lang == l {
            return;
        }
        self.st.lang = l;
        v2rayrust::lang::set(l);
        self.save();
    }

    pub(crate) fn set_theme(&mut self, name: &str) {
        if self.st.theme == name {
            return;
        }
        self.st.theme = name.to_string();
        // the theme's own colours, with whatever he set by hand still on top:
        // picking a theme must not throw his edits away
        self.pal = Pal::resolve(&self.st.theme, &self.st.theme_overrides);
        self.knob = None;
        self.save();
    }

    /// One colour, set by hand. The override is stored as a role name and a
    /// `#rrggbb` value and the palette is rebuilt from the theme plus every
    /// override, so a theme change still moves everything he did not touch.
    pub(crate) fn set_colour(&mut self, name: &str, hex: &str) {
        let Some(c) = v2rayrust::theme::parse_hex(hex) else {
            return;
        };
        if !Pal::ROLE_NAMES.contains(&name) {
            return;
        }
        let v = v2rayrust::theme::hex_of(c);
        match self.st.theme_overrides.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = v,
            None => self.st.theme_overrides.push((name.to_string(), v)),
        }
        self.pal = Pal::resolve(&self.st.theme, &self.st.theme_overrides);
        self.knob = None;
        // Not save(): this runs on every frame of a drag. A save serialises the
        // state, re-seals every credential and writes the file, and doing that
        // on the drawing thread is the stall the deferred path exists for. The
        // colour is on screen this frame either way, because the palette above
        // is already the new one; the file catches up when the pointer is up.
        self.save_due = Some(std::time::Instant::now());
    }

    /// Drop one override: that colour goes back to whatever the theme says.
    pub(crate) fn reset_colour(&mut self, name: &str) {
        let before = self.st.theme_overrides.len();
        self.st.theme_overrides.retain(|(n, _)| n != name);
        if self.st.theme_overrides.len() == before {
            return;
        }
        self.pal = Pal::resolve(&self.st.theme, &self.st.theme_overrides);
        self.knob = None;
        self.save();
    }

    /// Drop them all: the theme's own colours, exactly as it shipped.
    pub(crate) fn reset_colours(&mut self) {
        if self.st.theme_overrides.is_empty() {
            return;
        }
        self.st.theme_overrides.clear();
        self.pal = Pal::resolve(&self.st.theme, &self.st.theme_overrides);
        self.knob = None;
        self.save();
    }

    /// Whether a colour is currently set by hand rather than by the theme.
    pub(crate) fn overridden(&self, name: &str) -> bool {
        self.st.theme_overrides.iter().any(|(n, _)| n == name)
    }

    /// The text size: one of the steps `fonts::SCALES` names. Nothing is rebuilt
    /// here - the state changes and `apply_fonts` picks it up in this frame, so
    /// the window never draws a frame at a size it was not laid out for.
    pub(crate) fn set_font_scale(&mut self, s: f32) {
        let s = v2rayrust::fonts::clamp_scale(s);
        if (self.st.font_scale - s).abs() < 0.001 {
            return;
        }
        self.st.font_scale = s;
        self.save();
    }

    /// The family Latin is drawn in. Only a face this machine offered can be set,
    /// so a stale id cannot reach the font set from here.
    pub(crate) fn set_font_family(&mut self, id: &str) {
        if self.st.font_family == id {
            return;
        }
        if !self.font_families.iter().any(|(f, _)| f == id) {
            return;
        }
        self.st.font_family = id.to_string();
        self.save();
    }

    /// Apply the size and the family the settings ask for, in the frame a change
    /// lands. The size is one number every call site reads when it makes its
    /// font id, so a new size is a new galley and no font set is rebuilt at all.
    /// The family is a different set of faces, so that one does rebuild - and
    /// only when the family itself changed, never on a size change and never
    /// inside the theme transition, which draws on every frame it runs.
    pub(crate) fn apply_fonts(&mut self, ctx: &egui::Context) {
        let want = (
            v2rayrust::fonts::clamp_scale(self.st.font_scale),
            self.st.font_family.clone(),
        );
        if self.fonts_applied == want {
            return;
        }
        v2rayrust::fonts::set_scale(want.0);
        if self.fonts_applied.1 != want.1 {
            ctx.set_fonts(v2rayrust::fonts::definitions(&want.1));
        }
        self.fonts_applied = want;
        // every galley in the window was measured at the old size, so the next
        // frame has to be drawn: this one is already on its way out
        v2rayrust::wakes::request_now_if(true, "fonts");
        ctx.request_repaint();
    }

    /// Is this row drawn as picked? With nothing multi-picked this is the plain
    /// single selection, so the list looks and behaves as it always has.

    /// Where the toggle knob is drawn, 0 = dark end, 1 = light end.
    pub(crate) fn knob_pos(&self) -> f32 {
        if self.st.theme == "light" {
            1.0
        } else {
            0.0
        }
    }

    /// Tessellate one screenful of the list - eight cards, each with a rounded
    /// body, a border and its own line of text - and say what it produced and
    /// what it cost. egui keeps its own paint stats to itself in this version, so
    /// this is the measurement we can make: if eight cards tessellate in a
    /// fraction of a millisecond, the rest of a frame is the driver and the
    /// present, and no amount of drawing less would bring it down.
    fn tessellation_probe(&self, ctx: &egui::Context) -> String {
        let ppp = ctx.pixels_per_point();
        let galley = ctx.fonts(|f| {
            f.layout_no_wrap(
                "Server-000  203.0.113.10:443  vless+ws+tls".to_owned(),
                egui::FontId::proportional(px(12.0)),
                egui::Color32::WHITE,
            )
        });
        let clip = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(440.0, 720.0));
        let mut shapes: Vec<egui::epaint::ClippedShape> = Vec::new();
        for i in 0..8 {
            let y = 10.0 + i as f32 * 76.0;
            let r = egui::Rect::from_min_size(egui::pos2(10.0, y), egui::vec2(400.0, 68.0));
            shapes.push(egui::epaint::ClippedShape {
                clip_rect: clip,
                shape: egui::Shape::rect_filled(r, egui::Rounding::same(10.0), egui::Color32::from_rgb(30, 30, 34)),
            });
            shapes.push(egui::epaint::ClippedShape {
                clip_rect: clip,
                shape: egui::Shape::rect_stroke(
                    r,
                    egui::Rounding::same(10.0),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(60, 60, 70)),
                ),
            });
            shapes.push(egui::epaint::ClippedShape {
                clip_rect: clip,
                shape: egui::Shape::galley(
                    egui::pos2(20.0, y + 20.0),
                    galley.clone(),
                    egui::Color32::WHITE,
                ),
            });
        }
        let n_shapes = shapes.len();
        let t = std::time::Instant::now();
        let prims = ctx.tessellate(shapes, ppp);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let (mut verts, mut idxs) = (0usize, 0usize);
        for p in &prims {
            if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                verts += m.vertices.len();
                idxs += m.indices.len();
            }
        }
        format!(
            "tessellation: 8 cards, {n_shapes} shapes, {verts} vertices, {idxs} indices, {} draw call(s) in {:.2} ms",
            prims.len(),
            ms
        )
    }

    pub(crate) fn save(&mut self) {
        self.st.clamp_selection();
        if self.protect_state {
            // the guard is on the servers array, not on the whole file: a theme,
            // a port or a new subscription must still be kept
            if !self.protect_logged {
                self.protect_logged = true;
                self.log(
                    "warning: this run could not read every server, so the servers in the file are left exactly as they are and only the settings are written. Nothing is lost.",
                );
            }
            let path = store::state_path();
            if let Err(e) = store::save_keeping_servers(&self.st, &path) {
                self.log(format!("warning: could not save the settings: {e}"));
            }
            return;
        }
        let path = store::state_path();
        // the copy from before this build, taken once, before the first write
        // that could reshape the file
        match store::backup_once(&path) {
            Ok(Some(bak)) => self.log(format!(
                "Saved a copy of the server file from before this build at {}.",
                bak.display()
            )),
            Ok(None) => {}
            Err(e) => self.log(format!(
                "warning: could not copy the server file before saving: {e}"
            )),
        }
        if let Err(e) = self.st.save(&path) {
            self.log(format!("warning: could not save the server list: {e}"));
            // a failed save must not leave a half-written file behind: the
            // backup is the known-good copy, and putting it back is the only
            // action that cannot make things worse
            let bak = store::backup_path(&path);
            if bak.exists() {
                match std::fs::copy(&bak, &path) {
                    Ok(_) => self.log(format!(
                        "The save failed, so the file was put back from {}.",
                        bak.display()
                    )),
                    Err(e2) => self.log(format!(
                        "warning: the save failed and the backup could not be put back: {e2}"
                    )),
                }
            }
        }
    }

    /// The picture for a program row: its own icon when the executable is
    /// known, and the letter tile otherwise. Read once per path and kept.
    pub(crate) fn row_icon(
        &mut self,
        ctx: &egui::Context,
        path: Option<&str>,
        name: &str,
    ) -> Option<egui::TextureHandle> {
        let key = match path {
            Some(p) => format!("path:{p}"),
            None => format!("name:{name}"),
        };
        if !self.icons.contains_key(&key) {
            let tex = path.and_then(|p| {
                v2rayrust::programicon::file_icon_rgba(p, 32).map(|(w, h, px)| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                    ctx.load_texture(format!("icon:{key}"), img, egui::TextureOptions::LINEAR)
                })
            });
            self.icons.insert(key.clone(), tex);
        }
        self.icons.get(&key).and_then(|t| t.clone())
    }

    /// The same mark the Apps page uses for a row with no executable behind it.

    pub(crate) fn paint_letter_tile(&self, ui: &egui::Ui, rect: egui::Rect, name: &str) {
        let p = self.pal;
        let tiles = [p.accent, p.mauve, p.sky, p.green, p.peach, p.teal];
        let i = v2rayrust::programicon::tile_index(name, tiles.len());
        ui.painter().rect_filled(rect, Rounding::same(4.0), tiles[i]);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            v2rayrust::programicon::tile_letter(name),
            FontId::new(px(10.5), FontFamily::Proportional),
            p.on_accent,
        );
    }

    /// The trailing end of a row: the right edge in English, the left edge in
    /// Arabic. The leading end and the trailing end are the two halves of the
    /// same property, so a control that belongs at the end of a row stays at the
    /// end of the row whichever way the words run.
    /// Which edge the leading rail sits on: the right in Arabic, the left in
    /// English. One answer for every quiet rail down the leading edge, so no
    /// call site has to ask about the language.
    pub(crate) fn lead_right() -> bool {
        matches!(v2rayrust::lang::get(), v2rayrust::lang::Lang::Arabic)
    }

    pub(crate) fn trailing_layout() -> egui::Layout {
        match v2rayrust::lang::get() {
            v2rayrust::lang::Lang::Arabic => egui::Layout::left_to_right(egui::Align::Center),
            v2rayrust::lang::Lang::English => egui::Layout::right_to_left(egui::Align::Center),
        }
    }

    /// Which edge the window's scrollbar sits on: the mirror of the rail. In
    /// English the rail is on the left and the bar on the right, which is where
    /// egui puts it anyway; in Arabic the rail is on the right, so the bar is on
    /// the left. One answer for every page, so no page asks about the language
    /// and no page can disagree with another.
    pub(crate) fn scroll_bar_left() -> bool {
        Self::lead_right()
    }

        /// The rail's five pages, top to bottom, in one place: the drawing, the
    /// order and the glyph test all read this list, so the rail cannot drift
    /// away from the pages it leads to.
    ///
    /// The fifth slot is gone. The DNS lookup is a row inside Settings, which
    /// is where it has been since the redesign, so the rail is five buttons and
    /// the order is the owner's: Home, Log, Apps, Traffic, Settings.
    pub(crate) const RAIL: [Page; 5] = [
        Page::Home,
        Page::Log,
        Page::Apps,
        Page::Traffic,
        Page::Settings,
    ];

    /// The glyph a page wears in the rail. The shapes are fixed by the numbers
    /// the font subset was cut with, and the rail's order does not renumber
    /// them: deleting the globe took a slot out, not a glyph. A page that moves
    /// in the rail keeps its own mark.
    pub(crate) fn glyph_for(page: Page) -> &'static str {
        match page {
            Page::Home => NF_SERVER,
            Page::Log => NF_TERMINAL,
            Page::Apps => NF_APPS,
            Page::Traffic => NF_CHART,
            Page::Settings => NF_GEAR,
        }
    }

pub(crate) fn rail_button(&self, ui: &mut egui::Ui, page: Page, active: bool) -> bool {
        let p = self.pal;
        let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
        let c = r.center();
        if active {
            // the identity is the bar; the fill only warms the tile
            let tint_a = if p.light { 0.10 } else { 0.18 };
            ui.painter().rect_filled(
                r.shrink(4.0),
                Rounding::same(9.0),
                tint(p.mauve, p.side, tint_a),
            );
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(r.left() - 10.0, r.center().y - 9.0),
                    egui::vec2(3.0, 18.0),
                ),
                Rounding::same(2.0),
                p.mauve,
            );
        }
        let col = if active { p.accent } else { p.muted };
        let glyph = Self::glyph_for(page);
        ui.painter()
            .text(c, Align2::CENTER_CENTER, glyph, nf_font(18.0), col);
        let tip = match page {
            Page::Home => t("Servers"),
            Page::Log => t("Log"),
            Page::Apps => t("Apps: which programs use the tunnel"),
            Page::Traffic => t("Traffic per app"),
            Page::Settings => t("Settings"),
        };
        resp.on_hover_text(tip).clicked()
    }

    pub(crate) fn draw_rail(&mut self, ui: &mut egui::Ui) {
        // the design package draws the mark instead of the accent disc, and the
        // palette is only needed by the classic one
        
        let page_before = self.page;
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
            // The design package wears the owner's mark in the rail's top slot:
            // the same circle, the same centre, the same 30 px across, with the
            // picture already masked to that circle so nothing here draws a
            // second shape over it. The pixels are raw RGBA rather than a PNG,
            // because decoding a PNG would mean a new dependency.
                        {
                if self.logo.is_none() {
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [60, 60],
                        include_bytes!("../../assets/logo60.rgba"),
                    );
                    self.logo = Some(ui.ctx().load_texture(
                        "rail-logo",
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                if let Some(t) = &self.logo {
                    ui.painter().image(
                        t.id(),
                        egui::Rect::from_center_size(r.center(), egui::vec2(30.0, 30.0)),
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
            }
            ui.add_space(22.0);
            for (i, page) in Self::RAIL.iter().enumerate() {
                if i > 0 {
                    ui.add_space(4.0);
                }
                if self.rail_button(ui, *page, self.page == *page) {
                    self.page = *page;
                }
            }
        });
        if self.page != page_before {
            self.page_anim = Some(Instant::now());
        }
        ui.with_layout(egui::Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(10.0);
            self.rail_status(ui);
        });
    }

    // The connection indicator and the live numbers, pinned to the foot of the
    // rail: one dot, the session timer, and the two traffic totals.

    // The connection indicator and the live numbers, pinned to the foot of the
    // rail: one dot, the session timer, and the two traffic totals.
    pub(crate) fn rail_status(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let (r, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 62.0),
            egui::Sense::hover(),
        );
        let cx = r.center().x;
        ui.painter().line_segment(
            [
                egui::pos2(r.left() + 15.0, r.top()),
                egui::pos2(r.right() - 15.0, r.top()),
            ],
            Stroke::new(1.0_f32, p.border),
        );
        let col = self.status_color();
        let dy = r.top() + 20.0;
        // The dot no longer breathes. It did: a 2 s sine while connected, which
        // is 8 frames a second asked for on a timer, forever, to move a dot
        // nothing is looking at. That was the largest single reason a connected
        // idle window was never quiet. The colour already says the state, and the
        // connecting arc on the button still moves while something is actually
        // happening, which is the only time motion carries meaning.
        let (hr, ha) = (5.0, 0.28);
        ui.painter()
            .circle_filled(egui::pos2(cx, dy), hr, col.gamma_multiply(ha));
        ui.painter().circle_filled(egui::pos2(cx, dy), 3.4, col);
        let live = self.state.phase == Phase::Connected;
        let t = match self.session_start {
            Some(t0) if live => v2rayrust::usage::fmt_duration(t0.elapsed().as_secs()),
            _ => "--:--:--".to_string(),
        };
        ui.painter().text(
            egui::pos2(cx, dy + 17.0),
            Align2::CENTER_CENTER,
            t,
            FontId::monospace(px(10.0)),
            if live { p.text } else { p.muted },
        );
        resp.on_hover_text(Self::tip(
            ui,
            &v2rayrust::lang::trf_plain(
                "{} Session time starts when the tunnel is confirmed.",
                &[&self.status_text()],
            ),
        ));
    }

    pub(crate) fn icon_button(&self, ui: &mut egui::Ui, which: u8) -> bool {
        let p = self.pal;
        let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
        let c = r.center();
        if resp.hovered() {
            ui.painter()
                .rect_filled(r.shrink(2.0), Rounding::same(7.0), p.card_hi);
        }
        let col = if resp.hovered() { p.text } else { p.muted };
        let (glyph, size, gcol) = match which {
            0 => (I_SHARE, 16.0, col),
            1 => (I_PENCIL, 16.0, col),
            2 => (I_TRASH, 16.0, col),
            _ => (I_SHIELD, 17.0, if p.light { col } else { p.warn }),
        };
        ui.painter()
            .text(c, Align2::CENTER_CENTER, glyph, icon_font(size), gcol);
        resp.clicked()
    }

    /// The running totals, in one rounded shape beside the connect button.
    /// Sized to fit the space left of the button, and it shortens rather than
    /// ever colliding with it.

    pub(crate) fn draw_top(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal_centered(|ui| {
            // The page's name comes from the table like every other word: a
            // window in Arabic with an English heading is the first thing he
            // sees and the wrongest.
            let title = match self.page {
                Page::Home => t("Home"),
                Page::Log => t("Log"),
                Page::Traffic => t("Traffic"),
                Page::Apps => t("Apps"),
                Page::Settings => t("Settings"),
            };
            ui.label(RichText::new(title).size(px(20.0)).strong().color(p.text));
            ui.add_space(14.0);
            // the address has to fit between the title and the controls on the
            // right, so measure before drawing and shorten rather than overlap
            let room = (ui.available_width() - 205.0).max(0.0);
            let ipfont = FontId::monospace(px(11.5));
            let tw = |t: &str| {
                ui.painter()
                    .layout_no_wrap(t.to_string(), ipfont.clone(), Color32::WHITE)
                    .size()
                    .x
            };
            if let Some((ip, country, cc)) = self.pub_ip.clone() {
                let mut cands: Vec<String> = Vec::new();
                // the flag and the name of the country, then the code alone
                // when the row cannot fit the name, then the address by itself:
                // a name is never shortened into a different place
                if let Some(label) = v2rayrust::ipread::country_label(&country, &cc) {
                    cands.push(format!("{ip}  \u{b7}  {label}"));
                }
                if !cc.trim().is_empty() {
                    cands.push(format!(
                        "{ip}  \u{b7}  {}",
                        cc.trim().to_ascii_uppercase()
                    ));
                }
                cands.push(ip.clone());
                let shown = cands.into_iter().find(|c| tw(c) <= room - 24.0);
                let tip = Self::tip(
                    ui,
                    &v2rayrust::lang::trf_plain(
                        "The address the world sees while you are connected: {}{}. This is your server's address, not this PC's: the request leaves through the tunnel over IPv4 and your server makes the last hop with its own address. The IPv6 switch covers traffic from this PC, not the server's own outbound. Read through the tunnel just now, not from your config.",
                        &[
                            &ip,
                            &(if country.is_empty() {
                                String::new()
                            } else {
                                // the country, in brackets, only when the reading has one
                                format!("{}{}{}", " (", country, ")")
                            }),
                        ],
                    ),
                );
                // The glyph is drawn whenever there is an address, and the words
                // follow it when the row has room for them. A narrow window used
                // to drop the address silently - the one thing he asked for in
                // the first week - so the reading now always has somewhere to be
                // read, even when the words do not fit.
                let globe = ui
                    .label(RichText::new(NF_GLOBE).font(nf_font(12.0)).color(p.muted))
                    .on_hover_text(tip.clone());
                let _ = globe;
                if let Some(shown) = shown {
                    ui.add_space(4.0);
                    ui.label(RichText::new(shown).font(ipfont).color(p.muted))
                        .on_hover_text(tip);
                    ui.add_space(8.0);
                }
            } else if self.state.phase == Phase::Connected && self.ip_note.is_none() {
                // a reading in flight shows as pending: the old address is
                // never left on screen while the new one is being read
                if room > 110.0 {
                    ui.label(
                        RichText::new(t("checking\u{2026}"))
                            .font(FontId::monospace(px(11.0)))
                            .color(p.muted),
                    )
                    .on_hover_text(Self::tip(
                        ui,
                        "Reading the address the world sees, through the tunnel. Until that reading lands, no address is shown at all.",
                    ));
                    ui.add_space(8.0);
                }
            } else if let Some(e) = self.tunnel_bad.clone() {
                if room > 110.0 {
                    ui.label(
                        RichText::new(t("no traffic"))
                            .font(FontId::monospace(px(11.0)))
                            .color(p.warn),
                    )
                    .on_hover_text(Self::tip(
                        ui,
                        &v2rayrust::lang::trf_plain(
                            "The tunnel is up, but nothing is getting through it. {}",
                            &[&diag::plain(&e.to_string())],
                        ),
                    ));
                    ui.add_space(8.0);
                }
            } else if let Some(e) = self.ip_note.clone() {
                if room > 110.0 {
                    ui.label(
                        RichText::new(t("IP unknown"))
                            .font(FontId::monospace(px(11.0)))
                            .color(p.muted),
                    )
                    .on_hover_text(Self::tip(
                        ui,
                        &v2rayrust::lang::trf_plain(
                            "Could not read the public address through the tunnel: {}",
                            &[&diag::plain(&e.to_string())],
                        ),
                    ));
                    ui.add_space(8.0);
                }
            }
            // One trailing group, in his order read from the right: the mode
            // control at the trailing edge, then the day/night toggle, then the
            // shield. A right-to-left layout puts the first thing added at the
            // trailing edge, so the order added here is the order seen from it.
            ui.with_layout(Self::trailing_layout(), |ui| {
                let labels = [t("VPN"), t("Proxy")];
                let active = if self.mode == Mode::Vpn { 0 } else { 1 };
                if let Some(i) = Self::segmented(ui, "seg:mode", &labels, active, 116.0, 28.0) {
                    self.set_mode(if i == 0 { Mode::Vpn } else { Mode::Proxy });
                }
                ui.add_space(8.0);
                let k = self.knob_pos();
                let (tr, tresp) =
                    ui.allocate_exact_size(egui::vec2(44.0, 24.0), egui::Sense::click());
                // This used to ask for a frame every 16 ms while `k < 1.0`, and
                // `k` is the theme's own position - 1.0 in the light theme and
                // 0.0 in the dark one. So in the dark theme, which is the one he
                // runs, that condition was true on every frame forever: 60 frames
                // a second on a connected, untouched window. There is no motion
                // here to animate, so nothing is asked for, and the flag is
                // cleared instead of being left set for the next frame to re-arm.
                self.knob = None;
                let track = tr.shrink2(egui::vec2(0.0, 1.0));
                ui.painter()
                    .rect_filled(track, Rounding::same(12.0), tint(p.accent, p.card, 0.30));
                if tresp.hovered() {
                    ui.painter().rect_stroke(
                        track,
                        Rounding::same(12.0),
                        Stroke::new(1.0_f32, p.border),
                    );
                }
                // the sun on the left in yellow, the moon on the right in
                // lavender, each fading as the knob crosses
                let sun_a = (1.0 - k).powf(1.3);
                let moon_a = k.powf(1.3);
                let ly = track.center().y;
                ui.painter().text(
                    egui::pos2(track.left() + 8.0, ly),
                    Align2::CENTER_CENTER,
                    I_SUN,
                    icon_font(11.0),
                    p.yellow.gamma_multiply(0.35 + 0.65 * sun_a),
                );
                ui.painter().text(
                    egui::pos2(track.right() - 8.0, ly),
                    Align2::CENTER_CENTER,
                    I_MOON,
                    icon_font(11.0),
                    p.lavender.gamma_multiply(0.35 + 0.65 * moon_a),
                );
                // the knob itself, in the mixed accent
                let kx = track.left() + 12.0 + (track.width() - 24.0) * k;
                ui.painter()
                    .circle_filled(egui::pos2(kx, ly), 9.0, p.accent);
                ui.painter().circle_filled(
                    egui::pos2(kx, ly),
                    3.4,
                    if k > 0.5 { p.lavender } else { p.yellow },
                );
                let tip = match Pal::next_name(&self.st.theme) {
                    "light" => v2rayrust::lang::tr("Switch to light"),
                    "midnight" => v2rayrust::lang::tr("Switch to midnight"),
                    _ => v2rayrust::lang::tr("Switch to dark"),
                };
                if tresp.on_hover_text(tip).clicked() {
                    let next = Pal::next_name(&self.st.theme);
                    self.set_theme(next);
                }
                ui.add_space(8.0);
                if self.icon_button(ui, 4) {
                    self.restore_network();
                }
            });
        });
    }

    /// Whether the new presentation is on, for the pieces of a page that draw
    /// themselves: the switch lives in the state file, and the pages read it
    /// from the frame's memory rather than taking it as another argument.

    /// An on/off pill in the palette's own terms: `ok` when it is on, the card
    /// surface when it is off, and the word inside it either way, so the state
    /// is readable without relying on the colour. Painted into a rect the
    /// caller already owns, so a row keeps its layout when the look changes.
    pub(crate) fn pill(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        on: bool,
        id: egui::Id,
    ) -> bool {
        let (fill, ink, edge) = if on {
            (tint(p.ok, p.bg, 0.30), p.ok, p.ok)
        } else {
            (p.card_hi, p.muted, p.border)
        };
        let resp = ui.interact(rect, id, egui::Sense::click());
        ui.painter()
            .rect(rect, Rounding::same(8.0), fill, Stroke::new(1.0_f32, edge));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            if on { "on" } else { "off" },
            FontId::proportional(px(9.5)),
            ink,
        );
        resp.clicked()
    }

    /// A tooltip, wrapped the right way round.
    ///
    /// A tooltip is a paragraph drawn by the same layout, which wraps from the
    /// left, so it has the same defect a page paragraph had: shaped first, the
    /// sentence's first words end up on its bottom line. The width and the font
    /// are the ones egui will draw the tooltip with, so the breaks land where
    /// the lines will really break.
    pub(crate) fn tip(ui: &egui::Ui, text: &str) -> String {
        let text = v2rayrust::lang::tr_any(text);
        let font = ui
            .style()
            .text_styles
            .get(&egui::TextStyle::Body)
            .cloned()
            .unwrap_or_else(|| egui::FontId::proportional(px(12.0)));
        let colour = ui.visuals().text_color();
        let width = (ui.style().spacing.tooltip_width - 12.0).max(160.0);
        let mut measure = |s: &str| {
            ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), colour).size().x)
        };
        v2rayrust::arabic::shape_wrapped(text, width, &mut measure)
    }

    /// A paragraph, wrapped and then shaped line by line.
    ///
    /// `tr`/`shape` put the runs of a whole string in reading order, which is
    /// right for a word and wrong for a paragraph: egui wraps from the left, so
    /// wrapping an already reversed string puts the sentence's first words on
    /// the bottom line and the paragraph reads backwards. This asks the font how
    /// wide each candidate line is at the width it will be drawn at, wraps the
    /// text in the order it was written, and shapes each line on its own.
    pub(crate) fn paragraph(ui: &mut egui::Ui, text: &str, size: f32, colour: egui::Color32) {
        // The words first, then the shape: `tr_any` hands back the Arabic
        // unshaped, which is what a paragraph needs. This is the one draw every
        // long sentence goes through, and the fail-closed notice - the most
        // important sentence in the app - was the one it drew in English.
        let text = v2rayrust::lang::tr_any(text);
        let width = ui.available_width();
        let font = egui::FontId::proportional(px(size));
        let shaped = {
            let mut measure = |s: &str| {
                ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), colour).size().x)
            };
            v2rayrust::arabic::shape_wrapped(text, width, &mut measure)
        };
        ui.label(RichText::new(shaped).size(px(size)).color(colour));
    }

    /// A small chip that summarises a section, so its state is readable while
    /// the section is closed. The tone is a role, not a colour: a chip that
    /// carries a state gets ok/warn/err, and one that carries a count gets the
    /// neutral surface.
    pub(crate) fn chip(ui: &mut egui::Ui, p: &Pal, text: &str, tone: ChipTone) {
        let (fill, ink) = match tone {
            ChipTone::Neutral => (p.card_hi, p.muted),
            ChipTone::Ok => (tint(p.ok, p.bg, 0.22), p.ok),
            ChipTone::Warn => (tint(p.warn, p.bg, 0.22), p.warn),
            ChipTone::Err => (tint(p.err, p.bg, 0.22), p.err),
        };
        egui::Frame::none()
            .fill(fill)
            .rounding(Rounding::same(4.0))
            .inner_margin(egui::Margin::symmetric(5.0, 1.5))
            .show(ui, |ui| {
                ui.label(RichText::new(v2rayrust::lang::tr_any_shaped(text)).size(px(9.5)).color(ink));
            });
    }

    /// A segmented control, drawn by the library so that its widget ids are
    /// scoped to `salt`. The salt is the row: a control drawn inside a repeated
    /// block that does not say which row it belongs to is a control egui keeps
    /// one rect for, and the press then lands on the wrong row or on none.
    pub(crate) fn segmented(
        ui: &mut egui::Ui,
        salt: &str,
        labels: &[&str],
        active: usize,
        w: f32,
        h: f32,
    ) -> Option<usize> {
        let p = ui
            .ctx()
            .memory(|m| m.data.get_temp::<Pal>(egui::Id::new("pal")))
            .unwrap_or_else(Pal::dark);
        let pal = v2rayrust::design::seg::SegPal {
            track: p.card_hi,
            fill: p.accent,
            on: p.on_accent,
            ink: p.muted,
        };
        // The first choice sits at the leading edge, which is the right in
        // Arabic. The library draws left to right, so the list is handed to it
        // reversed and the answer is turned back: the choice a press lands on
        // is the one under the pointer, not the one its index happens to be.
        if Self::lead_right() {
            let n = labels.len();
            let rev: Vec<&str> = labels.iter().rev().copied().collect();
            return v2rayrust::design::seg::segmented(ui, salt, &rev, n - 1 - active, w, h, &pal)
                .map(|i| n - 1 - i);
        }
        v2rayrust::design::seg::segmented(ui, salt, labels, active, w, h, &pal)
    }

    /// A row of small tabs, each as wide as its own word, left aligned: it
    /// reads as a control on the page rather than a bar stretched across it.
    /// The selected one is filled with the accent, the rest sit on the card
    /// colour and warm on hover.
    pub(crate) fn tabs(
        ui: &mut egui::Ui,
        labels: &[&str],
        active: usize,
        h: f32,
    ) -> Option<usize> {
        let p = ui
            .ctx()
            .memory(|m| m.data.get_temp::<Pal>(egui::Id::new("pal")))
            .unwrap_or_else(Pal::dark);
        let mut clicked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, lab) in labels.iter().enumerate() {
                let word = v2rayrust::lang::tr_any_shaped(lab);
                let tw = ui
                    .painter()
                    .layout_no_wrap(word.to_string(), FontId::proportional(px(10.5)), p.text)
                    .size()
                    .x;
                let (r, resp) =
                    ui.allocate_exact_size(egui::vec2(tw + 22.0, h), egui::Sense::click());
                let sel = i == active;
                let fill = if sel {
                    p.accent
                } else if resp.hovered() {
                    p.card_hi
                } else {
                    p.card
                };
                ui.painter().rect_filled(r, Rounding::same(6.0), fill);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    word,
                    FontId::proportional(px(10.5)),
                    if sel { p.on_accent } else { p.muted },
                );
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
        clicked
    }

    pub(crate) fn ctx_copy(&mut self, text: String) {
        self.to_copy = Some(text);
    }

    /// A link on the clipboard, marked so Windows keeps it out of clipboard
    /// history and off the account's other machines.
    ///
    /// The link is the server's credentials in one line, and a copy of it in a
    /// history that syncs is a copy of them on a machine the user did not put it
    /// on. The copy is made with the two formats that say so set in the same
    /// clipboard session. If that does not work - another program holding the
    /// clipboard, a Windows that does not know the format - the link is copied
    /// the ordinary way, because a share that does not copy is worse than a
    /// share that is in the history.
    pub(crate) fn copy_link_text(&mut self, text: String) {
        match v2rayrust::privclip::copy(&text) {
            Ok(()) => {}
            Err(e) => {
                self.log(format!(
                    "warning: the link could not be copied privately ({e}), so it was copied the ordinary way and may be in the clipboard history."
                ));
                self.ctx_copy(text);
            }
        }
    }

}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The UI thread is made by the platform, so it names itself before the
        // report can see it. It is the one thread missing from the list, and the
        // one where the kernel time is.
        v2rayrust::cpuprof::register_here("ui");
        // A frame on a minimised window is a frame nobody sees. Counted, so the
        // diagnostics can answer "does it spin in the taskbar" with a number
        // instead of an intention.
        let minimised = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimised {
            v2rayrust::frames::hidden_frame();
        }
        // A minimised window is a window nobody can see, so it is the same state
        // as one closed to the tray: the body below is skipped and no frame is
        // armed. Without this the whole page body ran at the app's own cadence
        // while the window sat in the taskbar - 8411 frames in his 1.216
        // session, every one of them drawn and thrown away. The counter above
        // still reports the frames that arrive between the window minimising and
        // the next frame noticing, so the number stays honest and near zero.
        let hidden = v2rayrust::frames::unseen(self.hidden, minimised);
        // Who caused this frame. A pointer, a key, focus or a scroll belongs to
        // the person using the window, and the report names it that way; the
        // scheduler credits everything else to the site whose cadence came due or
        // to egui itself.
        let input = ctx.input(|i| {
            !i.events.is_empty()
                || i.pointer.any_down()
                || i.pointer.delta() != egui::Vec2::ZERO
        });
        v2rayrust::wakes::frame_start(input);
        // The text size and the family come from the settings, and the frame a
        // change lands is the frame they are applied in. This is a comparison of
        // two values on every frame and a font rebuild on the frame something
        // moved, never a rebuild per frame.
        self.apply_fonts(ctx);
        // A bring-up answering from its own thread: the click already drew the
        // state, so the only thing this can do is correct it.
        if let Some(rx) = self.rx_bringup.take() {
            match rx.try_recv() {
                Ok(b) => self.apply_brought(b),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.rx_bringup = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.fail_connect(
                        "The connection attempt stopped without an answer. Try again.".to_string(),
                    );
                }
            }
        }
        // The switch's rebuild for a new network: the frame that noticed the
        // move only handed it to a worker, and this is where its answer lands.
        self.tick_rearm();
        // A stop answering from its own thread: the click already drew Idle and
        // started the disc's stop burst, so this only says what the teardown did
        // and puts the window's own flags back in step.
        // The channel stays open while any worker is alive, and more than one can
        // answer on it: a cancel the bring-up outran, a failure that arrives
        // while a stop is still finishing. It is closed only when the last
        // sender is gone, which is when every worker has finished.
        match self.release.poll() {
            v2rayrust::releasechan::Answer::Done(d) => {
                v2rayrust::gaps::note("stop answered");
                self.apply_released(d.work, d.steps, d.hold);
                self.say_stopped(d.kind, d.clicked);
            }
            v2rayrust::releasechan::Answer::Empty => {
                // A worker is still finishing: come back for its answer even
                // when nothing else in the window is moving.
                //
                // Two ways, and the second one is the fix for a window that drew
                // nothing for the length of a stop: egui's own request is a
                // deadline the framework merges and may drop, while a want() goes
                // through this app's scheduler, which is the mechanism that
                // produces every frame his bundles do show. His 18 December
                // bundle has a stop that took 2785 ms with a 2786 ms gap between
                // frames, so the request alone was not enough.
                if self.release.busy() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                    v2rayrust::wakes::want("stop", v2rayrust::wakes::Cadence::from_ms(50));
                }
            }
            v2rayrust::releasechan::Answer::Lost => {
                // a worker ended without answering: the machine may be half
                // released, and that is said rather than assumed away
                self.say_stop_lost();
            }
        }
        // Counted before anything below can return early: this is the number
        // that says whether the loop is reaching the body at all, and it is the
        // one that separates a spinning event loop from a busy frame body.
        self.updates += 1;
        // Nothing sleeps in here any more. Frames used to be paced by sleeping up
        // to 33 ms inside the body while the pointer moved, which bought CPU with
        // latency on every click that landed in the same second. The scheduler
        // paces instead: it arms one repaint per frame, on a display period, and
        // the loop does the waiting.
        let build_t0 = std::time::Instant::now();
        // The frame budget: every frame is a span, and a frame over 50 ms names
        // the part that spent it. The name-based guard catches a regression we
        // already had; this catches the one we are about to write, whatever
        // function it is hidden in.
        let mut frame_span = v2rayrust::frames::Span::start();
        // The wall clock from our last frame ending to this one starting: with
        // eframe, that is the previous frame's tessellation, its GL submit and
        // its present. Counted only for frames that came close together, because
        // a frame a second later measures the wait for the next event, not the
        // cost of a repaint.
        if let (Some(end), Some(start)) = (self.last_frame_end, self.last_frame_start) {
            if build_t0.duration_since(start) < Duration::from_millis(50) {
                let after = build_t0.duration_since(end);
                self.frame_after_ms += after.as_secs_f64() * 1000.0;
                self.frame_after_n += 1;
            }
        }
        self.last_frame_start = Some(build_t0);
        // One line every ten seconds: how many frames this window drew. A
        // connected window with nothing happening should be one or two a second,
        // not sixty, and this is the number that says which it is.
        self.frames_drawn += 1;
        if self.frames_since.elapsed() >= Duration::from_secs(10) {
            let secs = self.frames_since.elapsed().as_secs_f32().max(0.1);
            let per = self.frames_drawn as f32 / secs;
            if self.st.detailed_log {
                // frames first, then whose processor time it was: the second
                // half is what names the cost when the first half is innocent
                let threads = v2rayrust::cpuprof::report_in(&mut self.cpu_prev, secs);
                // kernel against user, so a cost that no thread of ours is
                // paying shows up as kernel time rather than as a mystery
                let split = match v2rayrust::cpuprof::process_times() {
                    Some((k, u)) => {
                        let prev = self.proc_prev.unwrap_or((k, u));
                        self.proc_prev = Some((k, u));
                        format!(
                            "process: kernel {:.2}s, user {:.2}s since the last line",
                            (k - prev.0).max(0.0),
                            (u - prev.1).max(0.0)
                        )
                    }
                    None => String::new(),
                };
                self.log(format!(
                    "frames: {} in {:.1} s ({:.1}/s), our frame {:.1} ms, after our frame {:.1} ms, surface {}x{} px at {:.2}x, phase {}; cpu: {}",
                    self.frames_drawn,
                    secs,
                    per,
                    self.frame_build_ms / self.frames_drawn.max(1) as f64,
                    self.frame_after_ms / self.frame_after_n.max(1) as f64,
                    (ctx.screen_rect().width() * ctx.pixels_per_point()).round() as i64,
                    (ctx.screen_rect().height() * ctx.pixels_per_point()).round() as i64,
                    ctx.pixels_per_point(),
                    if self.state.phase == Phase::Idle { "idle" } else { "up" },
                    if threads.is_empty() { "no named thread has used measurable time".to_string() } else { threads }
                ));
                self.frame_build_ms = 0.0;
                self.frame_after_ms = 0.0;
                self.frame_after_n = 0;
                // what one screenful costs epaint, measured here
                self.log(self.tessellation_probe(ctx));
                if !split.is_empty() {
                    self.log(format!("cpu: {split}"));
                }
                // what the process is holding: the CPU half says what we spend,
                // this says what we keep
                let log_now: Vec<String> = self
                    .logs
                    .lock()
                    .map(|g| g.iter().cloned().collect())
                    .unwrap_or_default();
                let traffic_now = self
                    .traffic
                    .lock()
                    .map(|g| {
                        let rows = g.rows.len() + g.session.len();
                        let names: usize = g
                            .session
                            .iter()
                            .map(|(n, p, _, _)| n.len() + p.as_ref().map(|x| x.len()).unwrap_or(0))
                            .sum();
                        rows * 96 + names
                    })
                    .unwrap_or(0);
                let config_now = v2rayrust::lockdir::last_config(&v2rayrust::store::data_dir())
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map(|m| m.len() as usize)
                    .unwrap_or(0);
                let buffers = v2rayrust::mem::Buffers {
                    log: v2rayrust::mem::log_bytes(&log_now),
                    servers: v2rayrust::mem::servers_bytes(&self.st.servers),
                    traffic: traffic_now,
                    config: config_now,
                };
                // the one thing we ask the framework to hold that can be
                // megabytes: the glyph atlas it grows as glyphs are used, and
                // how many textures we have allocated in total
                let (aw, ah) = ctx.fonts(|f| {
                    let s = f.texture_atlas().lock().size();
                    (s[0] as u32, s[1] as u32)
                });
                let ntex = ctx.tex_manager().read().num_allocated();
                self.log(v2rayrust::mem::line(
                    &buffers,
                    v2rayrust::mem::process(),
                    Some((aw, ah, ntex)),
                ));
                // and who asked for the frames: if the count is high and this
                // names one site, that site is the armer
                let (who, named) = v2rayrust::wakes::take_counted();
                // frames and the named requests side by side, with the
                // difference: a named total below the frame count is frames
                // egui asked for itself, and until this line existed the report
                // could name fewer requests than it drew without saying so
                // frames_drawn is a u32 because it is a count of frames in a
                // window; the repaint counter is a u64, so the frames are
                // widened here rather than narrowed there
                let drawn = self.frames_drawn as u64;
                // what was painted and what the scheduler armed: one repaint per
                // frame, so these two numbers are the same number unless the loop
                // is being woken by something else
                let armed = v2rayrust::wakes::take();
                self.log(format!(
                    "updates: {}, {}",
                    self.updates,
                    v2rayrust::wakes::report_line(drawn, armed, hidden)
                ));
                // every frame has a cause: the site whose cadence won, input, or
                // egui. The counts add up to the frames drawn, so a line that
                // names fewer frames is a line that lost one.
                if !who.is_empty() {
                    self.log(format!("frames by cause: {who} (named {named})"));
                }
                // how evenly they arrived, which is what smoothness is: p50, p99,
                // the worst gap, and how many frames arrived well after the
                // deadline the scheduler gave them.
                let (p50, p99, worst, over, n) = v2rayrust::wakes::take_intervals();
                self.log(format!(
                    "intervals: p50 {p50} ms, p99 {p99} ms, worst {worst} ms, over budget {over} of {n}"
                ));
                // and the gaps themselves, with what the app had just done: the
                // line that turns "984 ms and nothing in the log" into a cause
                let phase = if self.state.phase == Phase::Idle { "idle" } else { "up" };
                let (slow, actions) = v2rayrust::gaps::take_slow();
                if let Some(line) = v2rayrust::gaps::report(&slow, &actions, phase) {
                    self.log(line);
                }
                // and the frames that were slow in our own code, which is a
                // different question from a gap between frames
                let bodies = v2rayrust::gaps::take_bodies();
                if let Some(line) = v2rayrust::gaps::report_bodies(&bodies, phase) {
                    self.log(line);
                }
            }
            self.frames_drawn = 0;
            self.updates = 0;
            self.frames_since = Instant::now();
        }
        self.ctx = Some(ctx.clone());
        self.row_hit = false;
        self.traffic_visible
            .store(self.page == Page::Traffic && !hidden, Ordering::Relaxed);
        frame_span.part("the state machine and the timers");
        self.tick();
        frame_span.part("drawing the window");
        if self.autoconnect && self.launch_wait.is_none() {
            // The launch path waits for a network that is up before it dials,
            // because a window that starts with Windows can be running before
            // DHCP has finished. A warm start finds it ready at once and waits
            // for nothing; a cold boot waits exactly as long as it must, up to
            // the bound, and then connects anyway and says so.
            let addr = self
                .st
                .current()
                .map(|s| s.address.clone())
                .unwrap_or_default();
            if addr.is_empty() {
                self.autoconnect = false;
                self.connect_on_launch();
            } else {
                let (tx, rx) = std::sync::mpsc::channel();
                self.launch_wait = Some(rx);
                self.launch_wait_at = Some(Instant::now());
                std::thread::spawn(move || {
                    let _ = tx.send(v2rayrust::netwait::wait_until_ready(
                        &addr,
                        v2rayrust::netwait::BUDGET,
                    ));
                });
            }
        }
        if let Some(rx) = &self.launch_wait {
            match rx.try_recv() {
                Ok(res) => {
                    self.launch_wait = None;
                    let waited = self.launch_wait_at.take().map(|t| t.elapsed());
                    self.autoconnect = false;
                    match res {
                        Ok(took) if took.as_millis() >= 300 => self.log(format!(
                            "Waited {} ms for the network before connecting.",
                            took.as_millis()
                        )),
                        Ok(_) => {}
                        Err(e) => self.log(format!(
                            "The network was not ready: {e}. Connecting anyway."
                        )),
                    }
                    let _ = waited;
                    self.connect_on_launch();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    // while the wait is running the window stays alive and quiet
                    v2rayrust::wakes::want("mod:852", v2rayrust::wakes::Cadence::from_ms(200));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.launch_wait = None;
                    self.autoconnect = false;
                    self.connect_on_launch();
                }
            }
        }
        if self.dialog == Dialog::None {
            let (esc, sel_all) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::A) && i.modifiers.ctrl,
                )
            });
            if esc && !self.sel.is_empty() {
                self.ms_clear();
            }
            // with a tunnel up only the live row exists, so there is nothing
            // for Ctrl+A to add
            let tunnel_up = matches!(self.state.phase, Phase::Connected | Phase::Connecting);
            if sel_all && !self.st.servers.is_empty() && !tunnel_up {
                self.sel.all(self.st.selected, self.st.servers.len());
            }
        }
        if self.restore_max {
            self.restore_max = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if !self.dpi_logged {
            self.dpi_logged = true;
            let ppp = ctx.pixels_per_point();
            let inner = ctx
                .input(|i| i.viewport().inner_rect.map(|r| r.size()))
                .unwrap_or(egui::vec2(0.0, 0.0));
            let fb = inner * ppp;
            let mon = ctx
                .input(|i| i.viewport().monitor_size)
                .unwrap_or(egui::vec2(0.0, 0.0));
            self.log(format!(
                "Display: scale {ppp}x, window {:.0}x{:.0} points = {:.0}x{:.0} real pixels, monitor {:.0}x{:.0} points, DPI awareness: {}",
                inner.x, inner.y, fb.x, fb.y, mon.x, mon.y, self.dpi_awareness
            ));
        }
        self.note_window(ctx);
        self.write_deferred_save(ctx);
        if self.fit_screen {
            // 1040x720 is a fine default on a desktop and too big on a small
            // laptop at 150%, where the whole screen is only 900 points wide
            if let Some(ms) = ctx.input(|i| i.viewport().monitor_size) {
                self.fit_screen = false;
                let cur = ctx
                    .input(|i| i.viewport().outer_rect.map(|r| r.size()))
                    .unwrap_or(egui::vec2(1040.0, 720.0));
                let want = egui::vec2(cur.x.min(ms.x * 0.92), cur.y.min(ms.y * 0.92));
                if want.x < cur.x - 1.0 || want.y < cur.y - 1.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                }
            }
        }
        // ease the drawn totals toward the real counters, and ask for frames
        // only while they are still moving
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.10);
        let k = 1.0 - (-dt * 9.0).exp();
        let mut moving = false;
        for (shown, target) in [
            (&mut self.shown_in, self.usage_in as f32),
            (&mut self.shown_out, self.usage_out as f32),
        ] {
            let d = target - *shown;
            // a change nobody can see is not motion: with the threshold at half a
            // byte, any background trickle kept this easing alive on every frame
            // of the session
            let visible = (target.abs() * 0.01).max(2048.0);
            if d.abs() > visible {
                *shown += d * k;
                moving = true;
            } else {
                *shown = target;
            }
        }
        if moving {
            v2rayrust::wakes::want("mod:930", v2rayrust::wakes::Cadence::from_ms(50));
        }


        // tray clicks are queued by the tray thread, which also shows the OS
        // window itself, so this works whether or not a frame is being painted
        for act in tray::take_actions() {
            match act {
            tray::TrayAction::Toggle => match self.state.phase {
                Phase::Idle => self.connect(),
                _ => {
                    self.state.attempts = 0;
                    self.state.reconnect_at = None;
                    self.disconnect(true);
                }
            },
            tray::TrayAction::Show => {
                self.hidden = false;
                tray::show(ctx);
            }
            tray::TrayAction::Quit => self.hard_quit(ctx),
            }
        }
        let (conn, lbl) = match self.state.phase {
            Phase::Connected => (true, "connected"),
            Phase::Connecting => (false, "connecting"),
            Phase::Idle => (false, "not connected"),
        };
        if let Some(t) = &mut self.tray {
            t.set_state(conn, lbl);
        }
        // Closing the window: with the tunnel up it hides to the tray and the
        // tunnel keeps running. With nothing running there is nothing to keep
        // alive, so the app leaves for good - core stopped, network back, tray
        // icon taken out, process gone.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            let running = matches!(self.state.phase, Phase::Connected | Phase::Connecting);
            if running && self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                if !self.hidden {
                    self.hidden = true;
                    self.log("Window closed. The tunnel keeps running: open it again from the tray icon.");
                }
            } else {
                // nothing is running, so there is nothing to keep alive
                self.hard_quit(ctx);
            }
        }
        // What the other threads read: whether a frame is worth asking for. It is
        // written here, once per frame, because this is the only place that knows
        // - and the tick thread stops waking the loop while it is false.
        let was_shown = v2rayrust::wakes::shown();
        v2rayrust::wakes::set_shown(!hidden);
        // Back in the foreground: the subscriptions are looked at at once instead
        // of up to a minute later, because the machine may have been asleep for a
        // day and a subscription that is worth adding is one that keeps itself
        // current. Only the timer is reset; the decision to fetch is still the
        // interval's, and the switch still has the last word.
        if !was_shown && !hidden {
            self.next_sub_check = None;
        }

        // Nothing below this line can be seen. The state machine above has run,
        // the tray's queued clicks and a close request have been handled, and
        // what is left is building the pages, the cards and the animations for a
        // window nobody can look at. A hidden window that pays for all of that a
        // thousand times a second is how a tray app ends up costing a whole core,
        // so the frame ends here.
        if hidden {
            // the idle period, not the busy one: nothing is animating, and this
            // is the cadence the tick thread wakes the state machine at
            self.tick_ms.store(1000, Ordering::Relaxed);
            self.frame_build_ms += build_t0.elapsed().as_secs_f64() * 1000.0;
            v2rayrust::gaps::note_body(build_t0.elapsed().as_secs_f64() * 1000.0);
            self.last_frame_end = Some(std::time::Instant::now());
            // taken and dropped: nothing of ours is worth a frame nobody can see
            let _ = v2rayrust::wakes::arm(hidden);
            return;
        }

        // the palette: the saved theme, straight through
        self.pal = Pal::resolve(&self.st.theme, &self.st.theme_overrides);
        // segmented controls are free functions; hand them the live palette
        ctx.memory_mut(|m| m.data.insert_temp(egui::Id::new("pal"), self.pal));
        // rebuild egui's own visuals only when the palette actually moved: a
        // still frame must not pay for a style rebuild, and the animation only
        // pays for one per frame while it runs
        if self.styled != Some(self.pal) {
            self.styled = Some(self.pal);
            style(ctx, &self.pal);
        }
        if let Some(t) = self.to_copy.take() {
            ctx.copy_text(t);
        }

        let rail_panel = if App::lead_right() {
            egui::SidePanel::right("rail")
        } else {
            egui::SidePanel::left("rail")
        };
        let rail_t = Instant::now();
        rail_panel
            .resizable(false)
            .exact_width(60.0)
            .frame(egui::Frame {
                fill: self.pal.side,
                inner_margin: egui::Margin::same(0.0),
                ..Default::default()
            })
            .show(ctx, |ui| self.draw_rail(ui));
        v2rayrust::gaps::note_section("rail", rail_t.elapsed().as_secs_f64() * 1000.0);

        // a 1 px gradient rule under the top bar, instead of a flat border
        {
            // the rule runs under the top bar between the rail and the far edge,
            // so it starts where the rail ends whichever side the rail is on
            let screen = ctx.screen_rect();
            let (x0, x1) = if App::lead_right() {
                (screen.left(), screen.right() - 60.0)
            } else {
                (screen.left() + 60.0, screen.right())
            };
            let r = egui::Rect::from_min_max(egui::pos2(x0, 55.0), egui::pos2(x1, 56.0));
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("top-rule"));
            gradient_rule(
                &ctx.layer_painter(layer),
                r,
                &[self.pal.accent, self.pal.mauve, self.pal.accent],
                0.45,
            );
        }
        let top_t = Instant::now();
        egui::TopBottomPanel::top("top")
            .exact_height(56.0)
            .frame(egui::Frame {
                fill: self.pal.bg,
                inner_margin: egui::Margin::symmetric(20.0, 8.0),
                ..Default::default()
            })
            .show(ctx, |ui| self.draw_top(ui));
        v2rayrust::gaps::note_section("top bar", top_t.elapsed().as_secs_f64() * 1000.0);

        if self.mode == Mode::Vpn && !self.elevated {
            egui::TopBottomPanel::top("admin")
                .exact_height(38.0)
                .frame(egui::Frame {
                    fill: self.pal.card,
                    inner_margin: egui::Margin::symmetric(20.0, 5.0),
                    ..Default::default()
                })
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(
                            RichText::new(t("VPN mode needs administrator rights."))
                                .size(px(12.0))
                                .color(self.pal.alert_text()),
                        );
                        let b = egui::Button::new(
                            RichText::new(t("Run as administrator"))
                                .size(px(11.5))
                                .color(self.pal.on_warn)
                                .strong(),
                        )
                        .fill(self.pal.warn)
                        .rounding(Rounding::same(6.0));
                        if ui.add(b).clicked() {
                            match admin::relaunch_as_admin() {
                                Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                                Err(e) => {
                                    self.log(format!("error: {e}"));
                                    self.last_error = Some(e);
                                }
                            }
                        }
                        ui.label(
                            RichText::new(t("or use Proxy mode"))
                                .size(px(11.0))
                                .color(self.pal.muted),
                        );
                    });
                });
        }

        let page_t = match self.page_anim {
            Some(t0) => v2rayrust::anim::progress(t0, Instant::now(), v2rayrust::anim::NORMAL),
            None => 1.0,
        };
        if page_t < 1.0 {
            v2rayrust::wakes::want("mod:1084", v2rayrust::wakes::Cadence::from_ms(16));
        } else if self.page_anim.is_some() {
            // the page has arrived: clearing it here is what stops the flag from
            // keeping the tick at its fast rate for the rest of the session
            self.page_anim = None;
        }
        let page_t0 = Instant::now();
        egui::CentralPanel::default()
            .frame(egui::Frame {
                fill: self.pal.bg,
                inner_margin: egui::Margin::symmetric(20.0, 8.0),
                ..Default::default()
            })
            .show(ctx, |ui| {
                // a short fade and a 4 px settle when the page changes
                ui.set_opacity(0.35 + 0.65 * page_t);
                ui.add_space(4.0 * (1.0 - page_t));
                // Every page but Home scrolls. Home is the one that paints
                // against the window's own height - the connect disc and the
                // footer bar sit where the window ends - so it keeps its own
                // layout and its list is what scrolls there. The rest are
                // columns of cards and tables that can outgrow a small window,
                // and a card you cannot reach is a card that does not exist.
                match self.page {
                    Page::Home => self.draw_home(ui),
                    _ => {
                        // One scroll offset per page. Without this every page
                        // shares the panel's own id, so the offset left behind
                        // on one page carried over to the next - and a page
                        // opened part-way down, which cut the first row it
                        // draws (the Traffic period tabs) against the top edge.
                        let scroll_id = match self.page {
                            Page::Home => "scroll-home",
                            Page::Log => "scroll-log",
                            Page::Traffic => "scroll-traffic",
                            Page::Apps => "scroll-apps",
                            Page::Settings => "scroll-settings",
                        };
                        page_scroll(ui, scroll_id, false, None, |ui| match self.page {
                            Page::Log => self.draw_log_panel(ui),
                            Page::Traffic => self.draw_traffic(ui),
                            Page::Apps => self.draw_apps(ui),
                            Page::Settings => self.draw_settings(ui),
                            Page::Home => {}
                        });
                    }
                }
            });

        // Home times its own four pieces, so the page-level number would always
        // win the "slowest part" line and say nothing the pieces do not: the
        // 417.8 ms it reported named the page, which is what sent this change.
        if self.page != Page::Home {
            v2rayrust::gaps::note_section(
                match self.page {
                    Page::Home => "the Home page",
                    Page::Log => "the Log page",
                    Page::Traffic => "the Traffic page",
                    Page::Apps => "the Apps page",
                    Page::Settings => "the Settings page",
                },
                page_t0.elapsed().as_secs_f64() * 1000.0,
            );
        }

        self.dialogs(ctx);

        // a click that landed on nothing clears the multi-selection, the way a
        // click outside a list does everywhere else
        let clicked_empty = ctx.input(|i| i.pointer.any_click()) && !self.row_hit;
        if clicked_empty && self.dialog == Dialog::None && !self.sel.is_empty() {
            self.ms_clear();
        }

        // one frame a second for the session clock; the breath, the easing
        // numbers and the sampler each ask for their own frames. A hidden window
        // asks for none of them: the clock is not being read by anyone, and a
        // deadline armed while hidden is what the event loop spins on.
        v2rayrust::wakes::want("clock", v2rayrust::wakes::Cadence::Watch);
        // and the tick thread's own period: a quarter of a second while there
        // is something to watch, a full second when the app is idle, which is
        // where most of the app's life is spent
        // Only something that is actually moving earns the fast tick. Being
        // connected is not motion: a tunnel that is up and carrying nothing used
        // to tick four times a second, which is four whole frames a second drawn
        // to show the same numbers.
        let busy = self.dialog != Dialog::None
            || self.page_anim.is_some()
            || self.ip_due.is_some()
            || self.rx_ping.is_some()
            || self.state.phase == Phase::Connecting;
        self.tick_ms
            .store(if busy { 250 } else { 1000 }, Ordering::Relaxed);
        // and close the frame's accounting: a frame no site of ours asked for
        // was asked for by egui itself, which is a source worth counting
        // how long our own frame took: what is left of the frame's cost after
        // this is subtracted is the tessellation, the driver and the present,
        // which are not ours to fix with a faster draw
        self.frame_build_ms += build_t0.elapsed().as_secs_f64() * 1000.0;
        self.last_frame_end = Some(std::time::Instant::now());
        // The colour editor, in a window of its own: the same palette this frame
        // just drew with, so a colour picked there is on the main window in the
        // same frame rather than after a save.
        if self.colours_open {
            let p = self.pal;
            let id = egui::ViewportId::from_hash_of("colours-window");
            let builder = egui::ViewportBuilder::default()
                .with_title(v2rayrust::lang::tr("V2RayRust - Colours"))
                .with_inner_size([560.0, 760.0])
                .with_min_inner_size([420.0, 420.0])
                .with_resizable(true);
            let mut close = false;
            ctx.show_viewport_immediate(id, builder, |ctx, _class| {
                let frame = egui::Frame::none()
                    .fill(p.bg)
                    .inner_margin(egui::Margin::same(14.0));
                egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                    // The row that says which screen the preview shows stays at
                    // the top of the window and does not scroll with the page:
                    // he scrolled the preview out of sight and with it the only
                    // control that says what he is looking at.
                    self.colour_view_tabs(ui, &p);
                    // A name of its own, so the offset belongs to this window and
                    // to this page: a ScrollArea with no salt takes egui's default
                    // one on the parent's id, which is one name shared by every
                    // unnamed area under it, and a page that cannot hold its
                    // offset is a page that jumps back to the top under his hand.
                    egui::ScrollArea::vertical()
                        .id_salt("colours-page")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.colour_editor(ui, &p);
                        });
                });
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            });
            if close {
                self.colours_open = false;
            }
        }
        // what this frame cost us, for the next gap to be read against
        v2rayrust::gaps::note_body(build_t0.elapsed().as_secs_f64() * 1000.0);
        if let Some(line) = frame_span.finish() {
            self.log(line);
        }
        // one repaint per frame, at the shortest cadence any site asked for, and
        // none at all when nothing asked
        if let Some(ms) = v2rayrust::wakes::arm(hidden) {
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(w) = self.win_last {
            self.st.window = Some(w);
            self.save();
        }
        if self.torn_down {
            return;
        }
        // exit must be instant: kill the core and put the registry back now,
        // and let route cleanup finish in a detached process after we are gone
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
        }
        if let Some(b) = self.proxy_backup.take() {
            let _ = sysproxy::restore(&b);
        }
        self.cleanup_tunnel();
        let _ = std::fs::remove_file(store::data_dir().join("tunnel-active"));
        // last chance while the process still exists: the filters would die
        // with it anyway, this just makes the log say so
        self.disarm_kill_switch();
    }
}

pub(crate) fn icon_font(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Name("icons".into()))
}

pub(crate) fn nf_font(size: f32) -> FontId {
    FontId::new(px(size), FontFamily::Name("nf".into()))
}

/// A circle filled with a left-to-right gradient. Built as a triangle fan so
/// the edge stays round; every vertex on the same x gets the same colour, so
/// the fill is exactly the straight gradient.
/// Round a coordinate onto the device pixel grid, so a 1.7 px line lands on
/// whole pixels instead of being smeared across two by the anti-aliasing. This
/// is what keeps small vector marks sharp on a scaled display.
/// The Ctrl and Shift state that belongs to this click.
///
/// Read from the pointer event that completed it, not only from the live input
/// state: a key pressed or released in the same frame as the button can make the
/// live state disagree with the click, which is how Shift-extend stopped working.
pub(crate) fn click_mods(ui: &egui::Ui) -> (bool, bool) {
    let mut mods = ui.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
    ui.input(|i| {
        for e in &i.events {
            if let egui::Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers,
                ..
            } = e
            {
                mods = (modifiers.ctrl, modifiers.shift);
            }
        }
    });
    mods
}

pub(crate) fn snap(v: f32, ppp: f32) -> f32 {
    if ppp <= 0.0 {
        return v;
    }
    (v * ppp).round() / ppp
}

/// The three row marks, drawn as vectors on a 20-unit grid.
///
/// Everything is a line, a circle or a path built from the same grid and the
/// same 1.7 stroke, so the three read as one set, stay sharp at any size and
/// never come from a bitmap that gets scaled up.
pub(crate) fn draw_glyph(painter: &egui::Painter, tile: egui::Rect, which: u8, col: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let g = 20.0_f32;
    let k = tile.width().min(tile.height()) / g;
    let ox = tile.center().x - g * k * 0.5;
    let oy = tile.center().y - g * k * 0.5;
    let pt = |x: f32, y: f32| egui::pos2(snap(ox + x * k, ppp), snap(oy + y * k, ppp));
    let stroke = Stroke::new(1.7_f32, col);
    match which {
        // share: three nodes joined by two links
        0 => {
            let a = pt(6.0, 10.0);
            let b = pt(14.5, 4.5);
            let c = pt(14.5, 15.5);
            painter.line_segment([a, b], stroke);
            painter.line_segment([a, c], stroke);
            for q in [a, b, c] {
                painter.circle_filled(q, 2.3 * k, col);
            }
        }
        // edit: a pencil with a real tip, not a single diagonal line
        1 => {
            let dir = (FRAC_1_SQRT_2, -FRAC_1_SQRT_2);
            let perp = (FRAC_1_SQRT_2 * 1.45, FRAC_1_SQRT_2 * 1.45);
            let base = (6.6, 14.4);
            let tip_top = (14.2, 6.8);
            let t1 = pt(tip_top.0 + perp.0, tip_top.1 + perp.1);
            let t2 = pt(tip_top.0 - perp.0, tip_top.1 - perp.1);
            let b1 = pt(base.0 + perp.0, base.1 + perp.1);
            let b2 = pt(base.0 - perp.0, base.1 - perp.1);
            let tip = pt(base.0 - dir.0 * 2.6, base.1 - dir.1 * 2.6);
            painter.line_segment([t1, b1], stroke);
            painter.line_segment([t2, b2], stroke);
            painter.line_segment([t1, t2], stroke);
            painter.line_segment([b1, tip], stroke);
            painter.line_segment([b2, tip], stroke);
        }
        // delete: a bin with a lid, a handle and two ribs
        _ => {
            let top = 6.2;
            let bottom = 16.4;
            let left = 6.0;
            let right = 14.0;
            painter.line_segment([pt(4.2, top), pt(15.8, top)], stroke);
            painter.line_segment([pt(8.2, 4.0), pt(11.8, 4.0)], stroke);
            painter.line_segment([pt(8.2, 4.0), pt(8.2, top)], stroke);
            painter.line_segment([pt(11.8, 4.0), pt(11.8, top)], stroke);
            painter.line_segment([pt(left, top + 0.6), pt(left + 0.7, bottom)], stroke);
            painter.line_segment([pt(right, top + 0.6), pt(right - 0.7, bottom)], stroke);
            painter.line_segment([pt(left + 0.7, bottom), pt(right - 0.7, bottom)], stroke);
            painter.line_segment([pt(8.4, 8.8), pt(8.7, 14.0)], stroke);
            painter.line_segment([pt(11.6, 8.8), pt(11.3, 14.0)], stroke);
        }
    }
}

/// A one-pixel rule that runs through the given colours, used under the top bar.
pub(crate) fn gradient_rule(painter: &egui::Painter, rect: egui::Rect, stops: &[Color32], alpha: f32) {
    let mut mesh = egui::Mesh::default();
    let n = stops.len().saturating_sub(1).max(1);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let pos = t * (stops.len() - 1) as f32;
        let k = pos.floor() as usize;
        let f = pos - k as f32;
        let c = lerp(stops[k], stops[(k + 1).min(stops.len() - 1)], f).gamma_multiply(alpha);
        let x = rect.left() + rect.width() * t;
        mesh.colored_vertex(egui::pos2(x, rect.top()), c);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), c);
    }
    for i in 0..n as u32 {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 2, b + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Straight linear mix of two colours, for hover states that fade in.
/// Straight linear mix of two colours, for hover states that fade in.
pub(crate) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    lerp(a, b, t)
}

/// Trim a string with an ellipsis so a narrow window clips nothing.
pub(crate) fn fit(ui: &egui::Ui, text: &str, font: FontId, max_w: f32) -> String {
    // a content string: a name or a host out of a subscription can be Arabic,
    // and Arabic has to be joined and turned round before it is measured or
    // drawn. Anything without Arabic comes back exactly as it went in.
    let shaped = v2rayrust::arabic::shape(text);
    let text = shaped.as_ref();
    let w = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if w(text) <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    // an Arabic line starts at its right end, which is the front of the string
    // here, so the end that gives way is the far end of the line
    let rtl = v2rayrust::arabic::is_rtl_base(text);
    while !chars.is_empty() {
        let t: String = if rtl {
            chars.remove(0);
            "\u{2026}".to_string() + &chars.iter().collect::<String>()
        } else {
            chars.pop();
            chars.iter().collect::<String>() + "\u{2026}"
        };
        if w(&t) <= max_w {
            return t;
        }
    }
    "\u{2026}".to_string()
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The picture on the clipboard, as pixels. The QR reader is given pixels, so
/// this is the only part that needs the operating system.
pub(crate) fn clipboard_image() -> Result<(usize, usize, Vec<u8>), String> {
    let mut cb = arboard::Clipboard::new()
        .map_err(|e| format!("could not read the clipboard: {e}"))?;
    let img = cb
        .get_image()
        .map_err(|_| "the clipboard has no picture in it".to_string())?;
    // the clipboard is not ours: a picture in it can be any size, and the
    // reader must not be the thing that finds out how big it is
    if !v2rayrust::qr::image_ok(img.width, img.height) {
        return Err("the picture on the clipboard is too large to read as a QR code".to_string());
    }
    Ok((img.width, img.height, img.bytes.into_owned()))
}

/// The saved window rectangle, if it is usable. A damaged or impossible one is
/// ignored rather than trusted.
pub(crate) fn window_from_state(w: &Option<store::WinRect>) -> Option<store::WinRect> {
    let w = (*w)?;
    let ok = w.x.is_finite()
        && w.y.is_finite()
        && w.w.is_finite()
        && w.h.is_finite()
        && w.w >= 320.0
        && w.h >= 240.0
        && w.w < 20000.0
        && w.h < 20000.0
        && w.x.abs() < 32000.0
        && w.y.abs() < 32000.0;
    if ok {
        Some(w)
    } else {
        None
    }
}

pub(crate) fn app_icon() -> egui::IconData {
    // the same mark the exe carries: a dark tile with the app's green V, kept
    // as raw RGBA so the window icon and the file icon can never drift apart
    const S: u32 = 64;
    egui::IconData {
        rgba: include_bytes!("../../assets/icon64.rgba").to_vec(),
        width: S,
        height: S,
    }
}

pub(crate) fn style(ctx: &egui::Context, p: &Pal) {
    // the light theme needs egui's light chrome, not dark chrome repainted
    let mut visuals = if p.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.crust;
    visuals.override_text_color = Some(p.text);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.bg_fill = p.border;
    visuals.widgets.inactive.weak_bg_fill = p.border;
    visuals.widgets.hovered.bg_fill = p.card_hi;
    visuals.widgets.hovered.weak_bg_fill = p.card_hi;
    visuals.widgets.active.bg_fill = p.accent;

    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.popup_shadow.color = Color32::from_black_alpha(40);
    // everything egui draws for itself follows the same palette, so the
    // scrollbars, tooltips, separators and focus rings move with the crossfade
    visuals.faint_bg_color = tint(p.text, p.bg, 0.04);
    visuals.code_bg_color = p.crust;
    visuals.hyperlink_color = if p.light { p.mauve } else { p.sky };
    visuals.window_rounding = Rounding::same(10.0);
    visuals.menu_rounding = Rounding::same(8.0);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.muted);
    visuals.widgets.noninteractive.bg_fill = p.card;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.weak_bg_fill = p.card_hi;
    visuals.widgets.active.fg_stroke = Stroke::new(2.0_f32, p.lavender);
    visuals.widgets.active.bg_fill = tint(p.accent, p.bg, 0.30);
    visuals.widgets.active.weak_bg_fill = tint(p.accent, p.bg, 0.30);
    // the focus ring: lavender, 2 px
    visuals.selection.stroke = Stroke::new(2.0_f32, p.lavender);
    visuals.selection.bg_fill = p.sel_fill;
    ctx.set_visuals(visuals);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 6.0);
        // egui animates every widget's own hover and press for itself, and its
        // default is a tenth of a second: too quick to read as a transition on a
        // control this size. The app's FAST is the same number the hand-drawn
        // marks use, so a button warming under the pointer and a disc settling
        // are the same gesture at the same speed.
        s.animation_time = v2rayrust::anim::FAST;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(px(20.0), FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(px(13.5), FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(px(13.0), FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(px(11.0), FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(px(12.0), FontFamily::Monospace)),
        ]
        .into();
    });
}

pub(crate) fn clock() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tod = secs % 86400;
    format!("{:02}:{:02}:{:02}", tod / 3600, (tod % 3600) / 60, tod % 60)
}

/// One subscription fetch's answer: the servers it carried, what was skipped,
/// and what the server said about the subscription itself.
pub(crate) struct SubFetch {
    pub(crate) url: String,
    pub(crate) list: Vec<Server>,
    pub(crate) notes: Vec<String>,
    pub(crate) profile: v2rayrust::subprofile::Profile,
}

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Page {
    Home,
    Log,
    Traffic,
    Apps,
    /// the design build folds the lookup into Settings, so the tab goes with it
    Settings,
}

/// Which window the per-app panel is showing.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Period {
    Session,
    Day,
    Week,
    Month,
    All,
}

/// The strip the window's scrollbar is drawn in, in pixels. It is taken out of
/// the page's own width, so the bar never sits on top of a row and a row never
/// sits under the bar.
pub(crate) const BAR_STRIP: f32 = 10.0;

/// A vertical scroll area with the window's scrollbar on the window's side.
///
/// egui 0.29's `ScrollArea` has no option for the bar's side, so its own bar is
/// hidden and the thumb is drawn here, in a strip reserved beside the content.
/// The wheel stays the scroll area's, the drag is ours: a bar you can see but
/// not drag is worse than no bar at all. Both languages get the same strip and
/// the same behaviour; only the side changes, and it comes from
/// `App::scroll_bar_left`, which is the rail's rule mirrored.
pub(crate) fn page_scroll<R>(
    ui: &mut egui::Ui,
    id: &str,
    stick_bottom: bool,
    max_height: Option<f32>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p: Pal = ui
        .ctx()
        .memory(|m| m.data.get_temp::<Pal>(egui::Id::new("pal")))
        .unwrap_or_else(|| Pal::from_name("dark"));
    let full = ui.available_rect_before_wrap();
    let want = max_height.unwrap_or(full.height());
    let h = if want.is_finite() { want.min(full.height()) } else { full.height() };
    // A size that cannot be drawn in is drawn the plain way: the page above
    // decides how tall a nested area is, and a page that has not been laid out
    // yet answers with nothing. That case has no bar to place.
    if !h.is_finite() || h < 8.0 || !full.width().is_finite() || full.width() < BAR_STRIP + 8.0 {
        return egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .stick_to_bottom(stick_bottom)
            .show(ui, add)
            .inner;
    }
    let bar_left = App::scroll_bar_left();
    let strip = if bar_left {
        egui::Rect::from_min_size(full.min, egui::vec2(BAR_STRIP, h))
    } else {
        egui::Rect::from_min_size(
            egui::pos2(full.right() - BAR_STRIP, full.top()),
            egui::vec2(BAR_STRIP, h),
        )
    };
    let content = if bar_left {
        egui::Rect::from_min_max(
            egui::pos2(full.left() + BAR_STRIP, full.top()),
            egui::pos2(full.right(), full.top() + h),
        )
    } else {
        egui::Rect::from_min_max(
            full.min,
            egui::pos2(full.right() - BAR_STRIP, full.top() + h),
        )
    };
    let mut out: Option<egui::scroll_area::ScrollAreaOutput<R>> = None;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content), |ui| {
        let mut area = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height(h);
        if stick_bottom {
            area = area.stick_to_bottom(true);
        }
        out = Some(area.show(ui, add));
    });
    // the page still owns the whole height it asked for, strip included
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(
        full.min,
        egui::vec2(full.width(), h),
    ));
    let Some(mut out) = out else { unreachable!("the page is drawn once") };
    let view = out.inner_rect.height();
    let content_h = out.content_size.y;
    let mut offset = out.state.offset.y;
    let Some(mut thumb) = v2rayrust::scrollbar::thumb(strip.height(), view, content_h, offset) else {
        return out.inner;
    };
    let resp = ui.interact(strip, ui.id().with((id, "scrollbar")), egui::Sense::click_and_drag());
    let grab = ui.id().with((id, "scrollbar-grab"));
    if resp.drag_started() || resp.clicked() {
        // where inside the thumb the pointer landed, so grabbing the middle of
        // the thumb does not make it jump under the pointer
        if let Some(pos) = resp.interact_pointer_pos() {
            let g = (pos.y - (strip.top() + thumb.top)).clamp(0.0, thumb.height);
            ui.ctx().memory_mut(|m| m.data.insert_temp(grab, g));
        }
    }
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let g = ui
                .ctx()
                .memory(|m| m.data.get_temp::<f32>(grab))
                .unwrap_or(thumb.height * 0.5);
            let top = pos.y - g - strip.top();
            offset = v2rayrust::scrollbar::offset_for_thumb_top(strip.height(), view, content_h, top);
            out.state.offset.y = offset;
            out.state.clone().store(ui.ctx(), out.id);
            v2rayrust::wakes::want("scrollbar", v2rayrust::wakes::Cadence::F16);
            if let Some(t) = v2rayrust::scrollbar::thumb(strip.height(), view, content_h, offset) {
                thumb = t;
            }
        }
    }
    let ink = if resp.hovered() || resp.dragged() { p.muted } else { p.overlay0 };
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(strip.left() + 3.0, strip.top() + thumb.top),
            egui::pos2(strip.right() - 3.0, strip.top() + thumb.top + thumb.height),
        ),
        Rounding::same(3.0),
        ink,
    );
    out.inner
}
