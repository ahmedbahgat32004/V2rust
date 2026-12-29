//! The Resolver page: DNS answers for a name, and the public address lookups.

use crate::*;
use crate::ui::{tr, trf};
use v2rayrust::lang::tr_any;
use eframe::egui;
use egui::{FontId, RichText, TextStyle};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use v2rayrust::vpn::Mode;
use v2rayrust::ipread::{country_for, country_url, parse_ip_body, parse_ip_json};

impl App {

    pub(crate) fn start_ip_lookup(&mut self) {
        self.pub_ip = None;
        self.ip_note = None;
        self.ip_tries = 0;
        self.ip_retry_logged = false;
        self.ip_due = Some(Instant::now() + Duration::from_secs(3));
    }

    /// Learn the address this machine has with no tunnel up, so a reading that
    /// comes back unchanged can be recognised as one that never left.
    pub(crate) fn start_real_ip_lookup(&mut self) {
        if self.rx_real.is_some() || self.real_ip.is_some() {
            return;
        }
        if let Some(t) = self.real_next {
            if Instant::now() < t {
                return;
            }
        }
        self.real_next = Some(Instant::now() + Duration::from_secs(30));
        let (tx, rx) = channel();
        self.rx_real = Some(rx);
        std::thread::spawn(move || {
            let ask = |url: &str| -> Result<String, String> {
                let body = v2rayrust::net::fetch_text_direct(url)?;
                parse_ip_json(&body)
                    .map(|(ip, _, _)| ip)
                    .ok_or_else(|| trf("unexpected answer from {}", &[&url]))
            };
            let r = ask("https://api.country.is/").or_else(|_| ask("https://ipwho.is/"));
            let _ = tx.send(r);
        });
    }

    /// Ask an outside service what address the world sees. The request goes
    /// through the tunnel: over the TUN in VPN mode, through the core's HTTP
    /// port in proxy mode. It is never the address of the config hostname,
    /// which for this setup is a CDN edge and not the server.
    pub(crate) fn ip_fetch(&mut self) {
        if self.rx_ip.is_some() {
            return;
        }
        let proxy = if self.mode == Mode::Proxy {
            Some(format!("127.0.0.1:{}", self.st.http_port))
        } else {
            None
        };
        let (tx, rx) = channel();
        self.rx_ip = Some(rx);
        let ipv6 = self.st.ipv6;
        std::thread::spawn(move || {
            let get = |url: &str| -> Result<String, String> {
                match &proxy {
                    Some(p) => v2rayrust::net::fetch_text_via(url, p),
                    None => v2rayrust::net::fetch_text_direct(url),
                }
            };
            let ask = |url: &str| -> Result<(String, String, String), String> {
                let body = get(url)?;
                parse_ip_body(&body).ok_or_else(|| trf("unexpected answer from {}", &[&url]))
            };
            // With IPv6 off, every endpoint asked has to be one with no IPv6
            // address at all, so the answer cannot come back as an IPv6 even
            // from a fallback. The first choice already is one; the fallbacks
            // used to be dual-stack, which is how a reading could still say
            // IPv6 on a build whose setting said off.
            let v4_only = !ipv6;
            let read = ask("https://ipinfo.io/json")
                .or_else(|_| {
                    if v4_only {
                        ask("https://api.ipify.org")
                    } else {
                        ask("https://ipwho.is/")
                    }
                })
                .or_else(|_| {
                    if v4_only {
                        ask("https://ipv4.icanhazip.com")
                    } else {
                        ask("https://api.country.is/")
                    }
                });
            // The address is the reading. The country is asked for by that
            // address, never by a second "where am I" question, so the name
            // beside the number is always about the number on screen. When the
            // country cannot be read, nothing is shown and the reason goes to
            // the log: a guess beside an address is worse than a blank.
            let out = read.map(|(ip, name, cc)| {
                if !name.is_empty() {
                    return (ip, name, cc, None);
                }
                match get(&country_url(&ip)).and_then(|body| country_for(&ip, &cc, &body)) {
                    Ok((name, cc2)) => {
                        let cc = if cc.is_empty() { cc2 } else { cc };
                        (ip, name, cc, None)
                    }
                    Err(reason) => (ip, String::new(), cc, Some(reason)),
                }
            });
            let _ = tx.send(out);
        });
    }

    /// Start the per-app sampler for this connection. One reading every 1.5 s,
    /// and it stops promptly when the tunnel does.
    /// One request to the core's own stats endpoint, and one line about it.
    ///
    /// The per-app panel either has numbers or it does not, and when it does not
    /// the reason belongs in the log once, with the port and the error, instead
    /// of a warning that repeats every second without saying which failure it
    /// was. "Nothing is listening" and "listening but not answering" point at
    /// different problems, and the line says which one it is.

    /// Start one lookup of the typed name, on a thread of its own: a name whose
    /// resolver does not answer must not freeze the window.
    pub(crate) fn start_resolver_lookup(&mut self) {
        if self.resolver_rx.is_some() {
            return;
        }
        let host = self.resolver_input.trim().to_string();
        if host.is_empty() {
            self.resolver_answers = Some(Err(
                t("Type a hostname first, for example www.example.com.").to_string(),
            ));
            return;
        }
        self.resolver_answers = None;
        let (tx, rx) = channel();
        self.resolver_rx = Some(rx);
        std::thread::spawn(move || {
            use std::net::ToSocketAddrs;
            let r = match (host.as_str(), 443u16).to_socket_addrs() {
                Ok(it) => {
                    let all: Vec<std::net::IpAddr> = it.map(|sa| sa.ip()).collect();
                    Ok(v2rayrust::probe::order_answers(all))
                }
                Err(e) => Err(trf(
                    "Could not look up {}: {}. Check the spelling of the name, and check that this PC is online.",
                    &[&host.to_string(), &e.to_string()],
                )),
            };
            let _ = tx.send(r);
        });
    }

    /// Hostname to address, answered by this machine's own resolver. That is the
    /// point: what this PC answers is what the tunnel will dial, and a wrong
    /// answer is a wrong address no client can fix.

    /// Hostname to address, answered by this machine's own resolver. That is the
    /// point: what this PC answers is what the tunnel will dial, and a wrong
    /// answer is a wrong address no client can fix.
    /// The Resolver page, unchanged, for the build that still has one.
    /// The hostname lookup. It used to be a page of its own; the design build
    /// puts it inside Settings, because a lookup is a thing you do to a setting
    /// you are unsure about, not a place you visit. The body is here so both
    /// callers can use it without nesting one scroll area inside another.
    pub(crate) fn draw_lookup(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        // The name, under the row that names it. Enter does what the row's
        // button does, because a field that only answers a mouse is a field
        // that gets typed into twice.
        v2rayrust::page::settings::field_row(ui, 40.0, |ui, _| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.resolver_input)
                    .desired_width(320.0)
                    .hint_text(t("www.example.com"))
                    .font(TextStyle::Monospace),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.start_resolver_lookup();
            }
        });
        // saying which resolver answered matters: with a tunnel up the system
        // resolver is the tunnel's, and the answer comes from there, not from
        // the connection this PC would use otherwise
        let who = if self.state.phase == Phase::Connected {
            "Answered by this PC's resolver, which is the tunnel's resolver right now."
        } else {
            "Answered by this PC's own resolver, with no tunnel up."
        };
        Self::lead_row(ui, 16.0, |ui| {
            ui.label(RichText::new(tr_any(who)).size(px(10.5)).color(p.muted));
        });
        ui.add_space(4.0);
        match &self.resolver_answers {
            None => {
                Self::lead_row(ui, 16.0, |ui| {
                    ui.label(
                        RichText::new(
                            tr("Type a name and press Resolve. Every address it answers with is listed, IPv4 and IPv6 apart."),
                        )
                        .size(px(10.5))
                        .color(p.muted),
                    );
                });
            }
            Some(Err(e)) => {
                Self::lead_row(ui, 16.0, |ui| {
                    ui.label(RichText::new(e).size(px(11.0)).color(p.err));
                });
            }
            Some(Ok(list)) if list.is_empty() => {
                Self::lead_row(ui, 16.0, |ui| {
                    ui.label(
                        RichText::new(t("The name came back with no addresses at all."))
                            .size(px(11.0))
                            .color(p.warn),
                    );
                });
            }
            Some(Ok(list)) => {
                let v4 = list.iter().filter(|a| a.is_ipv4()).count();
                let v6 = list.len() - v4;
                let line = if list.len() == 1 {
                    trf("1 address: {} IPv4, {} IPv6", &[&v4, &v6])
                } else {
                    trf("{} addresses: {} IPv4, {} IPv6", &[&list.len(), &v4, &v6])
                };
                Self::lead_row(ui, 16.0, |ui| {
                    ui.label(RichText::new(line).size(px(11.0)).color(p.muted));
                });
                for ip in list {
                    let fam = if ip.is_ipv4() { "IPv4" } else { "IPv6" };
                    let addr = ip.to_string();
                    Self::lead_row(ui, 20.0, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(RichText::new(addr).font(FontId::monospace(px(12.5))).color(p.text));
                        ui.label(RichText::new(fam).size(px(10.0)).color(p.muted));
                    });
                }
            }
        }
    }

}
