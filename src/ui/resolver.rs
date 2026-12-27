//! The Resolver page: DNS answers for a name, and the public address lookups.

use crate::*;
use crate::ui::{tr, trf};
use v2rayrust::lang::tr_any;
use eframe::egui;
use egui::{FontId, RichText, TextStyle};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use v2rayrust::vpn::Mode;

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
            let ask = |url: &str| -> Result<(String, String, String), String> {
                let body = match &proxy {
                    Some(p) => v2rayrust::net::fetch_text_via(url, p),
                    None => v2rayrust::net::fetch_text_direct(url),
                }?;
                parse_ip_body(&body).ok_or_else(|| trf("unexpected answer from {}", &[&url]))
            };
            // One answer carries the address and the country together, so the
            // two can never disagree about which machine this is. ipinfo.io
            // publishes no IPv6 address at all, which also means the reading is
            // the server's IPv4 rather than an IPv6 address that looks like the
            // IPv6 switch failed. Measured against 146.59.32.32 (OVH Warsaw) it
            // says PL, where api.country.is said FR.
            // With IPv6 off, every endpoint asked has to be one with no IPv6
            // address at all, so the answer cannot come back as an IPv6 even
            // from a fallback. The first choice already is one; the fallbacks
            // used to be dual-stack, which is how a reading could still say
            // IPv6 on a build whose setting said off.
            let v4_only = !ipv6;
            let r = ask("https://ipinfo.io/json")
                .map(|(ip, _, cc)| {
                    // the country's *name* is the only gap left, and it is
                    // filled from a second answer about the same address, and
                    // only when that answer agrees with the code: a name can
                    // never override what the first answer said
                    let name = ask(&format!("https://ipwho.is/{ip}"))
                        .ok()
                        .filter(|(_, _, cc2)| !cc2.is_empty() && cc2.eq_ignore_ascii_case(&cc))
                        .map(|(_, name, _)| name)
                        .unwrap_or_default();
                    (ip, name, cc)
                })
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
            let _ = tx.send(r);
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
        Self::field_row(ui, 40.0, |ui, _| {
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

/// Pull the address, country and country code out of the little JSON these
/// services answer with, without pulling a JSON parser into the binary.
/// A body that is nothing but an address, which is how the IPv4-only services
/// answer: no JSON, no country, and the address is the whole reply.
pub(crate) fn parse_ip_body(body: &str) -> Option<(String, String, String)> {
    let t = body.trim();
    let word = t.split_whitespace().next().unwrap_or("");
    if word.parse::<std::net::IpAddr>().is_ok() {
        return Some((word.to_string(), String::new(), String::new()));
    }
    parse_ip_json(body)
}

pub(crate) fn parse_ip_json(body: &str) -> Option<(String, String, String)> {
    let get = |key: &str| -> Option<String> {
        let k = format!("\"{key}\"");
        let i = body.find(&k)? + k.len();
        let rest = &body[i..];
        let c = rest.find(':')? + 1;
        let rest = rest[c..].trim_start();
        let rest = rest.strip_prefix('"')?;
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    };
    let ip = get("ip")?;
    if ip.is_empty() || (!ip.contains('.') && !ip.contains(':')) {
        return None;
    }
    // services disagree on the keys, and some put the two letter code in
    // "country" instead of a name
    let mut cc = get("cc")
        .or_else(|| get("country_code"))
        .unwrap_or_default();
    let mut country = get("country").unwrap_or_default();
    if cc.is_empty() && country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase()) {
        cc = country.clone();
        country.clear();
    }
    Some((ip, country, cc))
}

#[cfg(test)]
mod tests {
    use super::*;


    /// A body that is only an address is the whole answer of the IPv4-only
    /// services, and they are what the read falls back to when IPv6 is off:
    /// no endpoint it asks has an IPv6 address, so the answer cannot be one.
    #[test]
    pub(crate) fn a_bare_address_is_an_answer() {
        let (ip, country, cc) = parse_ip_body("  146.59.32.32\n").expect("parsed");
        assert_eq!(ip, "146.59.32.32");
        assert!(country.is_empty() && cc.is_empty());
        // and a v6 body is read as one, so the caller can see the family
        let (ip6, _, _) = parse_ip_body("2a05:d018:1234::1\n").expect("parsed");
        assert!(ip6.contains(':'));
        // JSON still goes through the JSON reader
        let (ip3, _, cc3) = parse_ip_body(r#"{"ip":"146.59.32.32","country":"PL"}"#).expect("parsed");
        assert_eq!(ip3, "146.59.32.32");
        assert_eq!(cc3, "PL");
        assert!(parse_ip_body("not an address").is_none());
    }

    #[test]
    pub(crate) fn reads_the_public_address_answer() {
        // ipwho.is: full country name plus a code
        let (ip, country, cc) = parse_ip_json(
            r#"{"ip":"146.59.32.32","success":true,"country":"Germany","country_code":"DE"}"#,
        )
        .expect("parsed");
        assert_eq!(ip, "146.59.32.32");
        assert_eq!(country, "Germany");
        assert_eq!(cc, "DE");
        // api.country.is: the code sits in "country"
        let (ip2, c2, cc2) = parse_ip_json(r#"{"ip":"146.59.32.32","country":"DE"}"#).expect("parsed");
        assert_eq!(ip2, "146.59.32.32");
        assert!(c2.is_empty());
        assert_eq!(cc2, "DE");
        // ipify: address only
        let (ip3, c3, cc3) = parse_ip_json(r#"{"ip":"1.2.3.4"}"#).expect("parsed");
        assert_eq!(ip3, "1.2.3.4");
        assert!(c3.is_empty() && cc3.is_empty());
        // ipinfo.io: the code sits in "country", with a city and a region beside
        // it, and no country name at all
        let (ip4, c4, cc4) = parse_ip_json(
            r#"{"ip":"146.59.32.32","city":"Warsaw","region":"Mazovia","country":"PL"}"#,
        )
        .expect("parsed");
        assert_eq!(ip4, "146.59.32.32");
        assert!(c4.is_empty());
        assert_eq!(cc4, "PL");
        assert!(parse_ip_json(r#"{"error":"nope"}"#).is_none());
    }

}
