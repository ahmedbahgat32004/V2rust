//! The Colours page, drawn on a machine that has no window.
//!
//! The page lived in the window until now, so it is the page he has never seen
//! before a release. It draws from the library over a host, and this file draws
//! it here with a host that carries a state worth looking at: two colours set by
//! hand, one colour picked, and the theme's own values everywhere else.
//!
//! The words are the page's own. The servers are the preview's fixture, not his.

#![cfg(not(windows))]

mod support;

use support::host::Fixture;
use v2rayrust::page::colours::colour_editor;
use v2rayrust::page::settings::SettingsHost;
use v2rayrust::theme::Pal;

#[test]
fn the_colours_page_draws_at_both_widths_and_both_languages() {
    for (lang, w) in [
        (v2rayrust::lang::Lang::Arabic, 980u32),
        (v2rayrust::lang::Lang::Arabic, 640),
        (v2rayrust::lang::Lang::English, 980),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let mut host = Fixture::new();
        let pal: Pal = host.pal();
        let name = format!(
            "colours-page-{}-{w}.png",
            if lang == v2rayrust::lang::Lang::Arabic { "ar" } else { "en" }
        );
        let path = support::picture(&name);
        let Some(lit) = support::frame_png(&ctx, w, 1400, &path, |ui| {
            egui::ScrollArea::vertical().id_salt("colours-page").show(ui, |ui| {
                colour_editor(&mut host, ui, &pal);
            });
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(
            lit > 20000,
            "{name} came back with {lit} lit pixels at {w} points, which is not a page of colour \
             rows: {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}
