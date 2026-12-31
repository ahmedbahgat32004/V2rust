//! The Settings page's rows, drawn on a machine that has no window.
//!
//! The page's body still lives in the window, so the page as a whole cannot be
//! drawn here yet. What can be drawn is what the complaints came from: the row
//! that holds the kill switch and its description, the DNS field row, and the
//! resolver choice - the furniture, with the words the page really passes it.
//!
//! This is a picture of the rows, not of the page: the column of cards, the
//! search box and the Save flow are the window's still. Every string below is
//! copied from `src/ui/settings.rs` where the page passes it, so the widths the
//! rows are asked to fit in are the real ones.

#![cfg(not(windows))]

mod support;

use v2rayrust::page::settings::{
    choice_row, dns_field, fact_row, field_row, group, save_button, settings_search, toggle_row,
    ChipTone,
};

/// The kill switch's own words, from the page.
const KS_HINT: &str = "Block traffic if the tunnel drops. A crash of this app drops the block with it, so a crash leaves the machine unprotected.";
const KS_TIP: &str = "Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded. What still gets out is only what the tunnel needs: its connection to your server, and name lookups to the DNS servers this PC is set to use - permitted by address, because Windows cannot tell the filter which program sent a packet. Local housekeeping stays allowed too, and none of it leaves the local network: loopback, the link-local ranges, DHCP on ports 67 and 68, and mDNS on 5353. The block belongs to this program: close the app and it is gone.";
/// The WARP row's own words, from the page.
const WARP_HINT: &str = "Off refuses Cloudflare's WARP client while the tunnel is up.";
const WARP_TIP: &str = "Cloudflare's WARP client in Local proxy mode reaches its edge only over MASQUE over HTTP/3, which is QUIC on UDP 443, and that mode has no other transport. With this off, the tunnel refuses UDP 443 and WARP reports that it cannot reach its destination. With it on, UDP to Cloudflare's WARP ranges only, on Cloudflare's own ports, leaves outside the tunnel instead - the same path WARP takes when this app is not running - and everything else still goes through the server. The kill switch stays absolute: armed, it blocks WARP too. It takes effect on the next connection.";

const RESOLVER_TIP: &str = "System asks this machine's resolver. Google and Cloudflare send the same lookups over HTTPS inside the tunnel.";

/// One frame of the rows, drawn the way the page draws them: a card, a heading
/// with its state, and the rows inside it.
fn draw_rows(ui: &mut egui::Ui, p: &v2rayrust::theme::Pal) {
    let mut q = String::new();
    settings_search(ui, p, &mut q);
    ui.add_space(14.0);
    let mut kill = false;
    let mut primary = String::from("1.1.1.1");
    let mut secondary = String::from("1.0.0.1");

    group(ui, p, "Connection", &[("kill switch off", ChipTone::Neutral)], |ui| {
        toggle_row(ui, p, "Kill switch", Some(KS_HINT), KS_TIP, &mut kill);
    });

    ui.add_space(14.0);

    // the row the WARP exception put on the page
    let mut warp = false;
    group(ui, p, "Network", &[("WARP refused", ChipTone::Neutral)], |ui| {
        toggle_row(ui, p, "Allow Cloudflare WARP", Some(WARP_HINT), WARP_TIP, &mut warp);
    });

    ui.add_space(14.0);

    group(ui, p, "DNS", &[("Custom", ChipTone::Neutral)], |ui| {
        let _ = choice_row(
            ui,
            p,
            "Resolver",
            RESOLVER_TIP,
            "seg:dns",
            &["System", "Google", "Cloudflare", "Custom"],
            3,
            380.0,
        );
        ui.add_space(6.0);
        let narrow = v2rayrust::layout::row_shape(ui.available_width(), 420.0)
            == v2rayrust::layout::Shape::Stacked;
        if narrow {
            field_row(ui, 96.0, |ui, _| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        dns_field(ui, p, "Primary DNS", &mut primary, "1.1.1.1", narrow);
                    });
                    ui.horizontal(|ui| {
                        dns_field(ui, p, "Secondary DNS", &mut secondary, "1.0.0.1", narrow);
                        save_button(ui, p);
                    });
                });
            });
        } else {
            field_row(ui, 44.0, |ui, _| {
                ui.horizontal(|ui| {
                    dns_field(ui, p, "Primary DNS", &mut primary, "1.1.1.1", narrow);
                    dns_field(ui, p, "Secondary DNS", &mut secondary, "1.0.0.1", narrow);
                    save_button(ui, p);
                });
            });
        }
        // the About facts, as the page passes them: a translated label and a
        // value that is data, so it stays in its own script
        fact_row(ui, p, "Data folder", "C:\\Users\\ahmed\\AppData\\Roaming\\V2RayRust");
        fact_row(ui, p, "Self-test", "V2RayRust.exe --selftest");
    });
}

#[test]
fn the_settings_rows_draw_at_both_widths_and_both_languages() {
    for (lang, w, name) in [
        (v2rayrust::lang::Lang::Arabic, 980, "settings-rows-ar-980.png"),
        (v2rayrust::lang::Lang::Arabic, 640, "settings-rows-ar-640.png"),
        (v2rayrust::lang::Lang::English, 980, "settings-rows-en-980.png"),
        (v2rayrust::lang::Lang::English, 640, "settings-rows-en-640.png"),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        let path = support::picture(name);
        let Some(lit) = support::frame_png(&ctx, w, 720, &path, |ui| {
            draw_rows(ui, &pal);
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(
            lit > 4000,
            "{name} came back with {lit} lit pixels at {w} points, which is not a page of rows: {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}
