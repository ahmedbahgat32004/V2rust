//! The Colours page's preview, drawn on a machine that has no window.
//!
//! The preview lived in the window until now, so the one page whose whole job
//! is to show him where a colour lands was the one page nobody could look at
//! before a release. It draws from the library now, over the values it edits as
//! arguments, and this file draws all four of its views at his two widths, in
//! Arabic and in English, with one colour picked so the marks are in the
//! picture.
//!
//! Every string in these pictures is the preview's own - the page passes the
//! same words, and the preview's fixture data is a made-up server, not his.

#![cfg(not(windows))]

mod support;

use v2rayrust::page::preview::colour_preview;
use v2rayrust::preview::{role, PreviewLayout};
use v2rayrust::theme::Pal;

#[test]
fn the_colour_preview_draws_every_view_at_both_widths() {
    for (lang, w) in [
        (v2rayrust::lang::Lang::Arabic, 980u32),
        (v2rayrust::lang::Lang::Arabic, 640),
        (v2rayrust::lang::Lang::English, 980),
    ] {
        for (i, view) in PreviewLayout::VIEWS.iter().enumerate() {
            v2rayrust::lang::set(lang);
            let ctx = support::context("Inter", "dark");
            let pal = support::pal(&ctx);
            let name = format!("colour-preview-{}-{w}-{}.png", if lang == v2rayrust::lang::Lang::Arabic { "ar" } else { "en" }, view.to_lowercase());
            let path = support::picture(&name);
            let mut shown = i;
            // one colour picked, so the marks that say where it lands are in
            // the picture rather than described
            let mut pick: Option<String> = Some(role::ACCENT.to_string());
            let mut group = 0usize;
            let Some(lit) = support::frame_png(&ctx, w, 260, &path, |ui| {
                let p: &Pal = &pal;
                colour_preview(ui, p, &mut shown, &mut pick, &mut group);
            }) else {
                eprintln!("no wgpu adapter on this machine, so no picture was made");
                return;
            };
            assert!(
                lit > 4000,
                "{name} came back with {lit} lit pixels at {w} points, which is not a preview of a \
                 page: {}",
                path.display()
            );
            eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
        }
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}
