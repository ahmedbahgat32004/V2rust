//! The Traffic page: the daily bars, the per-app table and the section notes.

use v2rayrust::page::home::fit;
use crate::apps;
use crate::*;
use super::*;
use eframe::egui;
use egui::{Align2, Color32, FontFamily, FontId, RichText, Rounding, Stroke};
use std::time::{Duration, Instant};
use v2rayrust::core_proc::{self};

impl App {

    /// Every connection counts from zero. The box on Home is this session, not
    /// the day and not the run, and the Traffic page opens on the same session
    /// so a day total cannot be left on screen from last time.
    pub(crate) fn reset_session_traffic(&mut self) {
        self.usage_in = 0;
        self.usage_out = 0;
        self.last_counters = None;
        self.shown_in = 0.0;
        self.shown_out = 0.0;
        // the page opens on the week: a session that has just started has no
        // week to show yet, and the week is what he wants to see by default
        self.period = Period::Week;
        self.rollup = None;
        if let Ok(mut g) = self.traffic.lock() {
            *g = std::sync::Arc::new(apps::Snapshot::default());
        }
    }

    /// Undo everything a failed or dropped connection may have changed.
    /// Everything a session can leave behind, in one place, so no failure path
    /// can forget a step. A failure that leaves the kill switch armed is a
    /// machine with no internet and a window that says Idle.

    /// Start the per-app sampler for this connection. One reading every 1.5 s,
    /// and it stops promptly when the tunnel does.
    /// One request to the core's own stats endpoint, and one line about it.
    ///
    /// The per-app panel either has numbers or it does not, and when it does not
    /// the reason belongs in the log once, with the port and the error, instead
    /// of a warning that repeats every second without saying which failure it
    /// was. "Nothing is listening" and "listening but not answering" point at
    /// different problems, and the line says which one it is.
    pub(crate) fn verify_stats(&mut self, port: u16, secret: String) {
        let logs = self.logs.clone();
        std::thread::spawn(move || {
            // The wait for the core's endpoint is paid here, once per session,
            // against the core's own line: "restful api listening". When that
            // line has arrived, one fetch is the whole story. When it has not -
            // a core that words it differently, or one that never got there -
            // the old retries are the fallback, and each attempt is its own line.
            let ready = v2rayrust::stats::wait_listening(std::time::Duration::from_secs(5));
            let (result, attempts) = if ready {
                (v2rayrust::stats::fetch(port, &secret), Vec::new())
            } else {
                v2rayrust::stats::fetch_with_retries(
                    port,
                    &secret,
                    4,
                    std::time::Duration::from_millis(350),
                )
            };
            for a in attempts {
                core_proc::push(&logs, format!("{} {}", clock(), a));
            }
            let line = match result {
                Ok(body) => match v2rayrust::stats::parse(&body) {
                    Ok(_) => format!("per-app stats: the core answered on 127.0.0.1:{port}."),
                    Err(e) => format!(
                        "per-app stats: the core answered on 127.0.0.1:{port} but the answer could not be read: {e}"
                    ),
                },
                Err(e) => format!(
                    "per-app stats: {e}. The per-app list stays empty until this is fixed."
                ),
            };
            core_proc::push(&logs, format!("{} {}", clock(), line));
        });
    }

    /// Per-app traffic: what is moving right now, what this session used, and
    /// the stored day/week/month totals with a small chart. Numbers come from
    /// the core's own connection counters; anything not measured is left out
    /// rather than shown as a zero.
    pub(crate) fn draw_traffic(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let period_idx = match self.period {
            Period::Session => 0,
            Period::Day => 1,
            Period::Week => 2,
            Period::Month => 3,
            Period::All => 4,
        };
        // the whole panel follows the window, like the server card on Home
        let width = ui.available_width();
        ui.label(RichText::new(t("PER APP")).size(px(11.0)).strong().color(p.muted));
        ui.add_space(8.0);
        if let Some(i) = Self::tabs(
            ui,
            &[t("Session"), t("Today"), t("Week"), t("Month"), t("All")],
            period_idx,
            22.0,
        ) {
            self.period = match i {
                0 => Period::Session,
                1 => Period::Day,
                2 => Period::Week,
                3 => Period::Month,
                _ => Period::All,
            };
            self.rollup = None;
        }
        // The design package leads with three numbers for the chosen period:
        // down, up and their total, from the same rows the table below draws.
        // Nothing is sampled twice: Session reads the app's own counters, the
        // other periods read the stored rollup.
        let picked_now = {
            // the chart leads the page, and the three numbers sit under it
            ui.add_space(12.0);
            let picked = self.traffic_chart(ui, width);
            ui.add_space(10.0);
            self.traffic_stats(ui, width);
            ui.add_space(4.0);
            picked
        };
        ui.add_space(10.0);
        // the number is checkable instead of trusted: one click pulls a file of
        // known size through the tunnel and prints what each layer counted
        if self.state.phase == Phase::Connected {
            let running = self.check_rx.is_some();
            ui.horizontal(|ui| {
                let label = if running {
                    t("Checking…")
                } else {
                    t("Check accounting")
                };
                if ui
                    .add_enabled(
                        !running,
                        egui::Button::new(RichText::new(label).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(Self::tip(
                        ui,
                        "Downloads 8 MB through the tunnel, then compares what arrived with what the app and the core counted.",
                    ))
                    .clicked()
                {
                    self.start_accounting_check();
                }
            });
            // the answer gets its own line and wraps: a verdict clipped at the
            // window edge is not an answer
            if let Some(a) = &self.accounting {
                ui.add_space(4.0);
                let good = a.ends_with("PASS");
                ui.add(
                    egui::Label::new(
                        RichText::new(a)
                            .size(px(11.0))
                            .color(if a.contains("FAIL") { p.err } else if good { p.ok } else { p.muted }),
                    )
                    .wrap_mode(egui::TextWrapMode::Wrap),
                );
            }
            if self.check_rx.is_some() && !self.hidden {
                v2rayrust::wakes::want("traffic", v2rayrust::wakes::Cadence::from_ms(250));
            }
            ui.add_space(10.0);
        }
        ui.add_space(2.0);

        let snap = self.traffic.lock().map(|g| g.clone()).unwrap_or_default();

        if let Some(day) = self.picked_day.clone() {
            // the picked day answers with its own numbers: the apps that used
            // that day's traffic, biggest first, each with its share
            ui.add_space(14.0);
            let title = trf(
                "{}  ·  THE APPS THAT USED IT",
                &[&v2rayrust::chart::day_short(&day).to_uppercase()],
            );
            let rows = self.picked_rows.clone();
            self.traffic_card_note(
                ui,
                width,
                &title,
                &rows,
                Some("No traffic was recorded that day."),
                false,
            );
        } else if self.period == Period::Session {
            // what is moving right now
            let now_rows: Vec<(String, u64, u64)> = snap
                .rows
                .iter()
                .map(|r| (r.name.clone(), r.down as u64, r.up as u64))
                .collect();
            // a probe that failed does not blank the list: the last reading is
            // still drawn, with a quiet marker when it is getting old
            let age = match snap.stale_secs {
                Some(s) if s >= 5 && snap.seen => trf("  ·  last reading {}s ago", &[&s]),
                _ => String::new(),
            };
            let now_title = if snap.down + snap.up > 0.0 {
                trf(
                    "RIGHT NOW  ·  {}/s total{}",
                    &[&v2rayrust::usage::fmt_bytes((snap.down + snap.up) as u64), &age],
                )
            } else {
                trf("RIGHT NOW{}", &[&age])
            };
            self.traffic_card_note(
                ui,
                width,
                &now_title,
                &now_rows,
                Some(if self.state.phase != Phase::Connected {
                    "Not connected."
                } else if !snap.seen {
                    "Waiting for the first reading."
                } else if snap.conns > 0 && snap.matched == 0 {
                    "The core has connections open, but none of them could be matched to a program, so the per-program split is unavailable right now."
                } else if snap.conns > 0 {
                    "Connected. Traffic is moving, but below 1 B/s on every program."
                } else {
                    "Connected. Nothing is moving at this moment."
                }),
                true,
            );
            // the rows draw a program's own icon, so the names need their
            // executables: the sampler already knows them for this session
            self.name_paths.clear();
            let mut learned = false;
            for (n, p, _, _) in snap.session.iter() {
                if let Some(p) = p {
                    self.name_paths.insert(n.clone(), p.clone());
                    // remembered for good: a row from an older day then shows
                    // the program's own icon, not a letter tile
                    if self.st.exe_paths.get(n) != Some(p) {
                        self.st.exe_paths.insert(n.clone(), p.clone());
                        learned = true;
                    }
                }
            }
            if learned {
                self.save();
            }
            ui.add_space(14.0);
            // and what this session has used so far
            // "waiting" belongs to the time before the first reading, and only
            // to that time: once a reading has landed the panel keeps drawing it
            let note = if !snap.seen {
                Some("Waiting for the first reading.")
            } else {
                snap.note.as_deref()
            };
            // The session's own bytes come from the tunnel's counters, which do
            // not depend on the per-app probe: a probe that times out must never
            // make the session read zero. The list under it explains the total;
            // the probe's own count is the fallback when the counters are not
            // readable.
            let sess_down = if self.usage_in > 0 {
                self.usage_in
            } else {
                snap.session_down
            };
            let sess_up = if self.usage_out > 0 {
                self.usage_out
            } else {
                snap.session_up
            };
            let sess_title = trf(
                "THIS SESSION  ·  {} down / {} up{}",
                &[
                    &v2rayrust::usage::fmt_bytes(sess_down),
                    &v2rayrust::usage::fmt_bytes(sess_up),
                    &age,
                ],
            );
            self.traffic_card_note(
                ui,
                width,
                &sess_title,
                &snap
                    .session
                    .iter()
                    .map(|(n, _p, d, u)| (n.clone(), *d, *u))
                    .collect::<Vec<_>>(),
                note,
                false,
            );
        } else {
            let fresh = self
                .rollup
                .as_ref()
                .map(|(t, per, _)| *per == self.period && t.elapsed() < Duration::from_secs(2))
                .unwrap_or(false);
            if !fresh {
                let (y, m, _, today_n) = apps::today();
                let first = match self.period {
                    Period::Day => today_n,
                    Period::Week => today_n - apps::weekday(today_n),
                    Period::Month => apps::day_number(y, m, 1),
                    // every day file ever written, with no cap and no reset
                    _ => 0,
                };
                let mut v: Vec<(String, u64, u64)> = if self.period == Period::All {
                    apps::all_time().into_iter().map(|(k, (d, u))| (k, d, u)).collect()
                } else {
                    apps::rollup(first)
                        .into_iter()
                        .map(|(k, (d, u))| (k, d, u))
                        .collect()
                };
                v.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)));
                self.rollup = Some((Instant::now(), self.period, v));
            }
            let rows = self
                .rollup
                .as_ref()
                .map(|(_, _, v)| v.clone())
                .unwrap_or_default();
            let title = match self.period {
                Period::Day => "TODAY",
                Period::Week => "THIS WEEK",
                Period::Month => "THIS MONTH",
                _ => "ALL TIME",
            };
            self.traffic_card_note(
                ui,
                width,
                title,
                &rows,
                Some("Nothing recorded in this period."),
                false,
            );
        }

        // A click that did not land on a column puts the session figures back:
        // the picked day is a look at one day, not a mode the page stays in.
        if self.picked_day.is_some() && !picked_now && ui.input(|i| i.pointer.any_click()) {
            self.picked_day = None;
            self.picked_rows.clear();
            v2rayrust::wakes::request_now_if(true, "traffic");
            ui.ctx().request_repaint();
        }
    }

    /// The stored days as bars, with the footprint line under it. With the
    /// new look on this is the top of the page; off, it sits under the tables
    /// exactly where it has always been.
    /// The width of one bar in a slot, in one place so the hairline under a
    /// picked column and the bar itself cannot disagree.
    fn bar_w_of(slot: f32) -> f32 {
        (slot * 0.44).clamp(5.0, 26.0)
    }

    /// The three numbers for whatever the page is showing, under the chart:
    /// the total, then up, then down, each in its own colour with a quiet
    /// caption. He asked for them below the chart rather than above it.
        fn traffic_stats(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.pal;
        // The three numbers answer for whatever the page is showing: the
        // picked day while one is picked, otherwise the period. His order:
        // the total first, then up, then down.
        let (down, up, of) = if let Some(day) = self.picked_day.as_deref() {
            let (d, u) = self.picked_rows.iter().fold((0u64, 0u64), |(d, u), r| {
                (d.saturating_add(r.1), u.saturating_add(r.2))
            });
            (d, u, v2rayrust::chart::day_short(day))
        } else {
            let (d, u) = match self.period {
                Period::Session => (self.usage_in, self.usage_out),
                _ => self
                .rollup
                .as_ref()
                .map(|(_, _, rows)| {
                    rows.iter().fold((0u64, 0u64), |(d, u), r| {
                        (d.saturating_add(r.1), u.saturating_add(r.2))
                    })
                })
                .unwrap_or((0, 0)),
            };
            let word = match self.period {
                Period::Session => t("session"),
                Period::Day => t("today"),
                Period::Week => t("this week"),
                Period::Month => t("this month"),
                Period::All => t("all time"),
            };
            (d, u, word.to_string())
        };
        ui.add_space(10.0);
        let cols = [
            (
                v2rayrust::usage::fmt_short(down.saturating_add(up)),
                t("total").to_string(),
            ),
            (v2rayrust::usage::fmt_short(up), trf("up · {}", &[&of])),
            (v2rayrust::usage::fmt_short(down), trf("down · {}", &[&of])),
        ];
        let gap = 8.0;
        let cw = ((width - gap * 2.0) / 3.0).max(60.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // three numbers, three of his own tokens, one meaning each: down
            // is his green, up is his mauve, and the sum is plain text
            // because it is the sum
            for ((value, label), ink) in cols.iter().zip([p.text, p.mauve, p.ok]) {
                let (rect, _) =
                ui.allocate_exact_size(egui::vec2(cw, 46.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, Rounding::same(9.0), p.card);
                ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 17.0),
                Align2::CENTER_CENTER,
                value,
                FontId::new(px(13.0), FontFamily::Monospace),
                ink,
                );
                ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 33.0),
                Align2::CENTER_CENTER,
                label.clone(),
                FontId::new(px(9.5), FontFamily::Proportional),
                p.muted,
                );
            }
        });
            }

    pub(crate) fn traffic_chart(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        let p = self.pal;
        // the stored days, as bars
        ui.add_space(16.0);
        // A finished day cannot change, so the cache keeps it: only today's file
        // is read again, and only when the chart's own interval has passed.
        let days: Vec<(String, u64, u64)> = self.day_cache.days(7).to_vec();
        // The height is the user's: a chart that cannot be read is worse than a
        // big one, and the only honest way to pick a height is to drag it.
        let stored = self
            .st
            .chart_height
            .clamp(v2rayrust::chart::MIN_H, 640.0);
        // never taller than what is left in the window, or the page would be
        // clipped with nothing to scroll: the footer line needs its room too
        let room = (ui.available_height() - 44.0).max(v2rayrust::chart::MIN_H);
        let want = stored.min(room);
        // the plot is clickable: a day's column answers with its own number
        let (chart, chart_resp) =
            ui.allocate_exact_size(egui::vec2(width, want), egui::Sense::click());
        ui.painter().rect_filled(chart, Rounding::same(9.0), p.card);
        // Where everything sits is one function's decision, shared with the
        // tests, so the strip that resizes the chart can never end up in the
        // row of dates. The side the axis sits on comes from the same helper
        // the rail and the scrollbar use.
        let g = v2rayrust::chart::geo_side(width, want, Self::lead_right());
        // the card's title starts at the leading edge, whichever edge that is
        let (title_x, title_anchor) = if g.lead_right {
            (chart.right() - 14.0, Align2::RIGHT_CENTER)
        } else {
            (chart.left() + 14.0, Align2::LEFT_CENTER)
        };
        ui.painter().text(
            egui::pos2(title_x, chart.top() + 14.0),
            title_anchor,
            tr("LAST 7 DAYS"),
            FontId::new(px(9.5), FontFamily::Proportional),
            p.muted,
        );
        let cw = chart.width();
        let at = |x: f32, y: f32| egui::pos2(chart.left() + x, chart.top() + y);
        // the strip: the card's whole bottom band, closed off from the plot by
        // a hairline, so it reads as a handle and not as another row of text
        ui.painter().line_segment(
            [at(10.0, g.divider_y), at(cw - 10.0, g.divider_y)],
            Stroke::new(1.0_f32, p.border),
        );
        let strip = egui::Rect::from_min_max(at(6.0, g.grip.1), at(cw - 6.0, g.grip.3 - 1.0));
        let gresp = ui
            .interact(strip, ui.id().with("chart_grip"), egui::Sense::drag())
            .on_hover_text(t("Drag to make the chart taller or shorter"));
        if gresp.dragged() {
            self.st.chart_height = (stored + gresp.drag_delta().y)
                .clamp(v2rayrust::chart::MIN_H, 640.0);
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if gresp.drag_stopped() {
            self.save();
        }
        let hovered = gresp.hovered() || gresp.dragged();
        let grip_col = if hovered { p.text } else { p.overlay0 };
        // three short ticks in the middle of the strip: a thing you grab, in
        // its own band, with the dates above it and a hairline between them
        let grip_mid = (g.grip.1 + g.grip.3) * 0.5;
        for dx in [-6.0_f32, 0.0, 6.0] {
            ui.painter().line_segment(
                [
                    at(cw * 0.5 + dx, grip_mid - 3.5),
                    at(cw * 0.5 + dx, grip_mid + 3.5),
                ],
                Stroke::new(1.8_f32, grip_col),
            );
        }
        // two series: download in his green, upload in his mauve, stacked
        let (down, up): (Vec<u64>, Vec<u64>) = days.iter().map(|(_, d, u)| (*d, *u)).unzip();
        // A day's total is what he wants to read off this chart, so a bar is
        // the whole day: download from the base up, upload stacked on top, and
        // the number above it. The axis on the left is in the same units the
        // rest of the app prints, with a round top so the lines mean something.
        let totals: Vec<u64> = down
            .iter()
            .zip(up.iter())
            .map(|(d, u)| d.saturating_add(*u))
            .collect();
        let peak = totals.iter().copied().max().unwrap_or(0);
        let top_value = v2rayrust::chart::nice_top(peak);
        let gutter = g.gutter;
        let base = chart.top() + g.base;
        let top = chart.top() + g.top;
        // the span the bars are scaled into, which keeps a label's air above the
        // tallest one: the 9.2 GB day used to reach the top of the plot and have
        // its own number drawn inside the bar
        let span = v2rayrust::chart::plot_span(&g);
        let plot_l = chart.left() + g.plot_l;
        let plot_r = chart.left() + g.plot_r;
        let n = days.len().max(1);
        // one column per day, and both the bar and the number under it ask for
        // its middle: the two cannot drift apart
        let slot = g.slot(n);
        let cx_of = |i: usize| chart.left() + g.column_x(i, n);
        // one scale for the bars, the gridlines and the labels, worked out in the
        // pure chart module so the extremes are tested without a window
        let y_of = |v: u64| chart.top() + v2rayrust::chart::value_y(&g, v, top_value);
        // the scale: four lines from zero to the top, each with its number
        // as many lines as the height can hold without the numbers colliding:
        // a 9px label needs about 30px of plot to breathe
        let lines = v2rayrust::chart::lines(span);
        let steps = v2rayrust::chart::axis_values(top_value, lines);
        for v in steps.iter() {
            let y = y_of(*v);
            ui.painter().line_segment(
                [egui::pos2(plot_l, y), egui::pos2(plot_r, y)],
                Stroke::new(1.0_f32, p.border),
            );
            // the numbers sit in the gutter, which is on the right in Arabic:
            // the same reading side as the rest of the window
            let (nx, na) = if g.lead_right {
                (chart.right() - gutter + 6.0, Align2::LEFT_CENTER)
            } else {
                (chart.left() + gutter - 6.0, Align2::RIGHT_CENTER)
            };
            ui.painter().text(
                egui::pos2(nx, y),
                na,
                if *v == 0 {
                    "0".to_string()
                } else {
                    v2rayrust::usage::fmt_bytes(*v)
                },
                FontId::new(px(9.0), FontFamily::Monospace),
                p.muted,
            );
        }
        // which column a point is over, and which day was last picked: the pick
        // lives in egui's own memory, the same way the log's filter does, so the
        // app struct does not grow a field for a view decision
        let column_at = |pos: egui::Pos2| -> Option<usize> {
            if pos.x < plot_l || pos.x > plot_r || pos.y < top || pos.y > base {
                return None;
            }
            let i = ((pos.x - plot_l) / slot).floor();
            if i < 0.0 || i as usize >= days.len() {
                return None;
            }
            Some(i as usize)
        };
        // The pick lives on the app rather than in egui's memory, because the
        // summary cards above the chart have to answer for it.
        let picked: Option<usize> = self
            .picked_day
            .as_deref()
            .and_then(|d| days.iter().position(|(day, _, _)| day == d));
        let mut picked_now = false;
        if chart_resp.clicked() {
            if let Some(i) = chart_resp.interact_pointer_pos().and_then(column_at) {
                if let Some((day, _, _)) = days.get(i) {
                    // that day's own rows, read from its file once, here
                    self.picked_day = Some(day.clone());
                    self.picked_rows = apps::day_apps(day);
                    picked_now = true;
                    // the cards above were drawn before the click landed
                    v2rayrust::wakes::request_now_if(true, "traffic");
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some(i) = picked {
            // the picked column keeps a hairline under it, so the number in the
            // header is attached to something on the chart
            let cx = cx_of(i);
            ui.painter().line_segment(
                [
                    egui::pos2(cx - Self::bar_w_of(slot) / 2.0 - 2.0, base + 2.0),
                    egui::pos2(cx + Self::bar_w_of(slot) / 2.0 + 2.0, base + 2.0),
                ],
                Stroke::new(1.5_f32, p.mauve),
            );
        }
        let bar_w = (slot * 0.44).clamp(5.0, 26.0);
        for (i, total) in totals.iter().enumerate() {
            if *total == 0 {
                // a day with nothing recorded is a gap, not a zero
                continue;
            }
            let today = i + 1 == days.len();
            let cx = cx_of(i);
            let x0 = cx - bar_w / 2.0;
            let h_total = (base - y_of(*total)).max(2.0);
            let h_down = (base - y_of(down[i])).clamp(0.0, h_total);
            // No dimming: a gamma-reduced green reads as olive, which is the
            // greyish bar he pointed at. Today is marked by its label and its
            // number being at full strength, not by a darker fill.
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(x0, base - h_total),
                    egui::pos2(x0 + bar_w, base),
                ),
                Rounding::same(2.0),
                p.mauve,
            );
            if h_down > 0.5 {
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x0, base - h_down),
                        egui::pos2(x0 + bar_w, base),
                    ),
                    Rounding::same(2.0),
                    p.ok,
                );
            }
            // The day's total, above its bar when there is room and inside the
            // bar when there is not: either way it stays below the plot's top,
            // which is below the title and the legend, so no number and no bar
            // can ever cover them.
            let above = y_of(*total) - 5.0;
            let (label_y, label_ink) = if v2rayrust::chart::label_has_room(&g, *total, top_value) {
                (above, if today { p.text } else { p.muted })
            } else {
                // a short bar has no room inside it either: the number then
                // sits just above the zero line rather than under it
                ((base - h_total + 12.0).min(base - 4.0), p.crust)
            };
            ui.painter().text(
                egui::pos2(cx, label_y),
                Align2::CENTER_BOTTOM,
                v2rayrust::usage::fmt_bytes(*total),
                FontId::new(px(9.0), FontFamily::Monospace),
                label_ink,
            );
        }
        for (i, (day, _, _)) in days.iter().enumerate() {
            let today = i + 1 == days.len();
            ui.painter().text(
                egui::pos2(cx_of(i), chart.top() + g.label_y),
                Align2::CENTER_BOTTOM,
                v2rayrust::chart::day_label(day),
                FontId::new(px(v2rayrust::chart::LABEL_H), FontFamily::Monospace),
                if today { p.text } else { p.muted },
            );
        }
        // The legend, in the same two colours as the bars. It grows from the
        // trailing edge in English and from the leading edge in Arabic, so the
        // word and its swatch stay in the same order the eye reads them.
        let rtl = g.lead_right;
        let mut lx = if rtl { chart.left() + 14.0 } else { chart.right() - 14.0 };
        for (label, col) in [("UP", p.mauve), ("DOWN", p.ok)] {
            ui.painter().text(
                egui::pos2(lx, chart.top() + 14.0),
                if rtl { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER },
                label,
                FontId::new(px(9.0), FontFamily::Proportional),
                p.muted,
            );
            lx += if rtl { 26.0 } else { -26.0 };
            ui.painter().rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(lx, chart.top() + 14.0),
                    egui::vec2(6.0, 6.0),
                ),
                Rounding::same(2.0),
                col,
            );
            lx += if rtl { 14.0 } else { -14.0 };
        }
        if peak == 0 {
            ui.painter().text(
                egui::pos2(chart.center().x, chart.top() + 36.0),
                Align2::CENTER_CENTER,
                tr("no stored traffic yet"),
                FontId::new(px(11.0), FontFamily::Proportional),
                p.muted,
            );
        }
        ui.add_space(10.0);
        let (bytes, days_n) = apps::footprint();
        ui.label(
            RichText::new(trf(
                "Stored in the app data folder, traffic subfolder: {} over {} day(s). Delete that folder to clear it.",
                &[&v2rayrust::usage::fmt_bytes(bytes), &days_n],
            ))
            .size(px(10.5))
            .color(p.muted),
        );
        picked_now
    }

    /// One row per program, the same row in every scope: the app's name at the
    /// leading edge with its own chip beside it, a share bar in the middle, and
    /// the consumption alone at the trailing edge. The bar is the row's share of
    /// the biggest row on the card, so the list reads as a shape before the
    /// numbers are read.
    pub(crate) fn traffic_card_note(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        title: &str,
        rows: &[(String, u64, u64)],
        note: Option<&str>,
        per_sec: bool,
    ) {
        let p = self.pal;
        let shown = rows.len().min(10);
        let height = 34.0 + shown as f32 * 27.0 + if rows.is_empty() { 26.0 } else { 6.0 };
        let (card, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        ui.painter().rect_filled(card, Rounding::same(10.0), p.card);
        ui.painter().text(
            egui::pos2(card.left() + 14.0, card.top() + 17.0),
            Align2::LEFT_CENTER,
            title,
            FontId::new(px(9.5), FontFamily::Proportional),
            p.muted,
        );
        if rows.is_empty() {
            ui.painter().text(
                egui::pos2(card.left() + 14.0, card.top() + 44.0),
                Align2::LEFT_CENTER,
                note.unwrap_or("Nothing recorded."),
                FontId::new(px(12.0), FontFamily::Proportional),
                p.muted,
            );
            return;
        }
        let peak = rows
            .iter()
            .take(shown)
            .map(|r| r.1.saturating_add(r.2))
            .max()
            .unwrap_or(0)
            .max(1);
        let unit = if per_sec { "/s" } else { "" };
        // The row reads: the program's own icon, its name, then the value and a
        // small share bar at the trailing end. Zebra stripes carry the eye
        // across a wide card to the number, which the bars alone cannot do.
        // The share bar is the same shape at a bigger size: 96 x 6.9 is the old
        // 56 x 4 scaled, so the track still reads as a bar and not as a line.
        let bar_w = 96.0;
        let bar_h = 6.9;
        let value_x = card.right() - 16.0;
        let bar_r = value_x - 74.0;
        let bar_l = bar_r - bar_w;
        for (i, (name, d, u)) in rows.iter().take(shown).enumerate() {
            let y = card.top() + 44.0 + i as f32 * 27.0;
            if i % 2 == 1 {
                let stripe = egui::Rect::from_min_max(
                    egui::pos2(card.left() + 6.0, y - 13.0),
                    egui::pos2(card.right() - 6.0, y + 13.0),
                );
                ui.painter()
                    .rect_filled(stripe, Rounding::same(5.0), tint(p.text, p.card, 0.045));
            }
            // the program's own icon; a program with no executable behind it
            // keeps the letter tile, which is the same mark the Apps page draws
            let icon = egui::Rect::from_center_size(
                egui::pos2(card.left() + 24.0, y),
                egui::vec2(16.0, 16.0),
            );
            let path = self
                .name_paths
                .get(name.as_str())
                .or_else(|| self.st.exe_paths.get(name.as_str()))
                .cloned();
            match self.row_icon(ui.ctx(), path.as_deref(), name.as_str()) {
                Some(tex) => {
                    ui.painter().image(
                        tex.id(),
                        icon,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => self.paint_letter_tile(ui, icon, name.as_str()),
            }
            let name_x = card.left() + 38.0;
            let label = fit(
                ui,
                name,
                FontId::new(px(12.0), FontFamily::Proportional),
                (bar_l - 12.0 - name_x).max(40.0),
            );
            ui.painter().text(
                egui::pos2(name_x, y),
                Align2::LEFT_CENTER,
                label,
                FontId::new(px(12.0), FontFamily::Proportional),
                p.text,
            );
            if bar_r > bar_l {
                let total = d.saturating_add(*u);
                let share = total as f32 / peak as f32;
                let w = (bar_w * share).clamp(2.0, bar_w);
                let track = egui::Rect::from_min_size(
                    egui::pos2(bar_l, y - bar_h / 2.0),
                    egui::vec2(bar_w, bar_h),
                );
                ui.painter()
                    .rect_filled(track, Rounding::same(bar_h / 2.0), tint(p.text, p.card, 0.10));
                // One run, two directions: download in the same green the
                // down arrow uses, upload in his neon, the seam between them
                // square and the two outer ends rounded, so the row still reads
                // as one quantity rather than two pills.
                let (run_down, run_up) = v2rayrust::design::bar::split(w, *d, *u);
                let r = bar_h / 2.0;
                let top_y = y - bar_h / 2.0;
                if run_down > 0.0 {
                    // the leading end keeps the bar's rounding; the seam does not
                    let round = if run_up > 0.0 {
                        Rounding {
                            nw: r,
                            sw: r,
                            ne: 0.0,
                            se: 0.0,
                        }
                    } else {
                        Rounding::same(r)
                    };
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(bar_l, top_y),
                            egui::vec2(run_down, bar_h),
                        ),
                        round,
                        p.ok,
                    );
                }
                if run_up > 0.0 {
                    let round = if run_down > 0.0 {
                        Rounding {
                            nw: 0.0,
                            sw: 0.0,
                            ne: r,
                            se: r,
                        }
                    } else {
                        Rounding::same(r)
                    };
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(bar_l + run_down, top_y),
                            egui::vec2(run_up, bar_h),
                        ),
                        round,
                        p.neon,
                    );
                }
            }
            ui.painter().text(
                egui::pos2(value_x, y),
                Align2::RIGHT_CENTER,
                format!(
                    "{}{unit}",
                    v2rayrust::usage::fmt_bytes(d.saturating_add(*u))
                ),
                FontId::new(px(11.5), FontFamily::Monospace),
                p.text,
            );
        }
        let _ = note;
    }

}
