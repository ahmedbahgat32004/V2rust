//! The Settings page, drawn on a machine that has no window.
//!
//! The page lived in the window until tonight, so it is the page nobody could
//! look at before a release. It draws from the library over a host now, and this
//! file draws it at his two widths in Arabic and in English over a host with a
//! state worth looking at.
//!
//! The words are the page's own. Where a value would come from his machine -
//! the data folder, the core version - the fixture passes a made-up one.

#![cfg(not(windows))]

mod support;

use support::host::Fixture;
use v2rayrust::page::settings::{draw_settings, SettingsHost};
use v2rayrust::theme::Pal;

/// The language is a process-global and the tests in a binary run in parallel,
/// so two of them setting it at once flip it under each other mid-draw.
fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn the_settings_page_draws_at_both_widths_and_both_languages() {
    let _lang = lang_lock();
    for (lang, w) in [
        (v2rayrust::lang::Lang::Arabic, 980u32),
        (v2rayrust::lang::Lang::Arabic, 640),
        (v2rayrust::lang::Lang::English, 980),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let mut host = Fixture::new();
        host.st.theme = "dark".to_string();
        host.st.servers = vec![v2rayrust::link::Server {
            name: "Amsterdam".into(),
            address: "ams1.example.net".into(),
            port: 443,
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            ..Default::default()
        }];
        let pal: Pal = host.pal();
        let name = format!(
            "settings-page-{}-{w}.png",
            if lang == v2rayrust::lang::Lang::Arabic { "ar" } else { "en" }
        );
        let path = support::picture(&name);
        let Some(lit) = support::frame_png(&ctx, w, 2200, &path, |ui| {
            egui::ScrollArea::vertical().id_salt("settings-page").show(ui, |ui| {
                draw_settings(&mut host, ui);
            });
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(
            lit > 20000,
            "{name} came back with {lit} lit pixels at {w} points, which is not the Settings page: \
             {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}
