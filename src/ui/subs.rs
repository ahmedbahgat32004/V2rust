//! Subscriptions: adding one, fetching it, applying it, and the status a server row shows.

use crate::*;
use super::*;
use eframe::egui;
use egui::Color32;
use std::sync::mpsc::channel;
use v2rayrust::net;
use v2rayrust::store::{self};
use v2rayrust::sub;
use v2rayrust::vpn::{self};

impl App {

    pub(crate) fn add_from_text(&mut self, text: &str) {
        // A locked link is unwrapped here, before anything else looks at it: it
        // is an ordinary share link with the address hidden, and the record it
        // becomes has to remember that the address is not to be shown.
        let mut locked_links: Vec<String> = Vec::new();
        let mut cleaned = String::new();
        for line in text.lines() {
            let t = line.trim();
            if v2rayrust::locked::is_locked(t) {
                match v2rayrust::locked::unwrap(t) {
                    Ok(inner) => {
                        locked_links.push(inner.clone());
                        cleaned.push_str(&inner);
                        cleaned.push('\n');
                    }
                    Err(e) => {
                        self.dialog_error = Some(e);
                        return;
                    }
                }
            } else {
                cleaned.push_str(line);
                cleaned.push('\n');
            }
        }
        let text = cleaned.as_str();
        // a whole client config carries routing, inbounds and settings this app
        // does not keep: it takes the server out of it and nothing else, and the
        // log says so rather than letting the user believe the rest came along
        let was_config_file = text.trim_start().starts_with('{');
        // Every link is parsed on its own, and what could not be read comes back
        // with the line it was on: one bad line in a block of twenty used to cost
        // him the other nineteen, and a wrapped link used to cost him everything.
        let (mut list, mut skipped) = sub::parse_candidates(text);
        if list.is_empty() && skipped.is_empty() {
            match sub::decode_subscription(text) {
                Ok(l) => list = l,
                Err(e) => {
                    self.dialog_error = Some(e);
                    return;
                }
            }
        }
        if list.is_empty() {
            self.dialog_error = Some("Nothing usable was found in that text.".into());
            return;
        }
        // the ones that came in locked are marked before anything can show them
        if !locked_links.is_empty() {
            for s in &mut list {
                if locked_links.iter().any(|l| l.trim() == s.raw.trim()) {
                    s.locked = true;
                }
            }
        }
        // A server this core cannot carry would fail at the next connection
        // attempt, when the user can no longer do anything about it. It is kept
        // out here, and the log names the reason instead of letting it into the
        // list to fail later.
        let mode = self.mode;
        // the secret is asked for here as well as the transport: a config file
        // carries a trojan outbound with no password as easily as one with it
        let (kept, refused) = vpn::usable(list, mode);
        list = kept;
        if !refused.is_empty() {
            skipped.push((0, refused.join(" ")));
        }
        if list.is_empty() {
            self.dialog_error = Some(sub::batch_summary(0, &skipped));
            return;
        }
        let n = list.len();
        // A server added while a profile is on screen belongs to that profile.
        // Unfiled is for what arrives without him looking at it - a subscription
        // refresh - and for the All view.
        v2rayrust::profiles::stamp_new(
            &mut list,
            &self.st.profiles,
            self.st.list_profile.as_deref(),
            store::now_secs(),
        );
        self.st.servers.extend(list);
        self.st.selected = self.st.servers.len() - n;
        self.save();
        self.log(format!("Added {n} server(s)."));
        if was_config_file {
            self.log(
                "imported the server from that config; its routing and other settings are not carried over.",
            );
        }
        if !refused.is_empty() {
            self.log(format!(
                "left out {} server(s) that cannot connect as they are: {}",
                refused.len(),
                refused.join(" ")
            ));
        }
        self.dialog = Dialog::None;
        self.dialog_error = None;
        self.add_text.clear();
        // What came in and what did not, on the page he is looking at: a batch
        // that half worked says so instead of looking like a batch that did
        // nothing, and the line numbers are the ones in what he pasted.
        self.notice = Some(sub::batch_summary(n, &skipped));
    }

    pub(crate) fn start_subscription(&mut self) {
        let url = self.sub_url.trim().to_string();
        self.start_sub_fetch(url);
    }

    /// Download one subscription in the background: the body, the headers that
    /// describe it, and the servers it carries. Nothing is fetched unless the
    /// user added this address or asked for it now.

    pub(crate) fn start_sub_fetch(&mut self, url: String) {
        let url = url.trim().to_string();
        if let Err(e) = v2rayrust::sub::check_subscription_url(&url) {
            self.dialog_error = Some(e);
            return;
        }
        if self.rx_sub.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.rx_sub = Some(rx);
        self.sub_pending = Some(url.clone());
        self.busy = Some(t("Downloading the subscription"));
        self.dialog_error = None;
        std::thread::spawn(move || {
            // The panel answers by the client that asks, so a thin answer is
            // asked again as another client and the richer one wins. One extra
            // request, only when the first came back with almost nothing: a
            // panel that answers three servers or more is answering properly.
            let ask = |agent: &str| -> Result<SubFetch, String> {
                let f = net::fetch_subscription_as(&url, agent)?;
                let profile = v2rayrust::subprofile::parse_profile(&f.headers);
                let (list, notes) = sub::decode_subscription_report(&f.text)?;
                Ok(SubFetch {
                    url: url.clone(),
                    list,
                    notes,
                    profile,
                })
            };
            let first = ask(sub::AGENTS[0]);
            let res = match first {
                Ok(f) if !sub::want_a_second_try(f.list.len()) => Ok(f),
                Ok(f) => match ask(sub::AGENTS[1]) {
                    Ok(second) if sub::keep_the_richer(f.list.len(), second.list.len()) => Ok(second),
                    Ok(_) => Ok(f),
                    // the first answer is still an answer: a retry that fails
                    // must not lose the servers the first one brought
                    Err(_) => Ok(f),
                },
                // a first answer that failed outright is worth the second
                // client before the address is called wrong
                Err(e) => ask(sub::AGENTS[1]).map_err(|_| e),
            };
            let _ = tx.send(res);
        });
    }

    /// What a successful fetch changes: the subscription's own record, then the
    /// servers, merged so a hand edit is never undone.

    pub(crate) fn apply_sub_fetch(&mut self, f: SubFetch) {
        let now = unix_now();
        let host = v2rayrust::subprofile::host_of(&f.url);
        let name = f
            .profile
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| if host.is_empty() { "subscription".to_string() } else { host });
        let hours = f.profile.update_hours.unwrap_or(12);
        let id = match self.st.subs.iter().find(|s| s.url == f.url) {
            Some(s) => s.id.clone(),
            None => {
                let id = v2rayrust::subprofile::new_id();
                self.st.subs.push(store::Subscription {
                    id: id.clone(),
                    url: f.url.clone(),
                    name: name.clone(),
                    ..Default::default()
                });
                id
            }
        };
        if let Some(s) = self.st.subs.iter_mut().find(|s| s.id == id) {
            s.name = name.clone();
            s.title = f.profile.title.clone();
            s.support_url = f.profile.support_url.clone();
            s.announce = f.profile.announce.clone();
            s.update_hours = hours;
            s.last_update = Some(now);
            // a fetch that worked clears the waiting period a failure set
            s.next_try = None;
            s.failures = 0;
            s.upload = f.profile.upload;
            s.download = f.profile.download;
            s.total = f.profile.total;
            s.expire = f.profile.expire;
            s.last_error = None;
            // the count the provider's own report carried: the leading number
            // of each note, summed. Absent notes mean nothing was skipped, and
            // the card shows nothing at all rather than a zero it cannot vouch
            // for on a file written before this field existed.
            let mut n: u32 = 0;
            for note in &f.notes {
                let lead: String = note.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(k) = lead.parse::<u32>() {
                    n = n.saturating_add(k);
                }
            }
            s.skipped = n;
            s.skip_reasons = f.notes.clone();
        }
        // A subscription body is written by someone else: it carries a trojan
        // outbound with no password as easily as one with it, and a server that
        // cannot connect is not a server worth keeping in the list. The same
        // gate a pasted link goes through, so a subscription cannot do what a
        // paste cannot.
        let (list, refused) = v2rayrust::vpn::usable(f.list, self.mode);
        let rep = v2rayrust::subprofile::merge_subscription(&mut self.st.servers, &id, list);
        self.st.clamp_selection();
        self.save();
        let mut line = format!("{name}: {} added, {} updated", rep.added, rep.updated);
        if rep.kept_edits > 0 {
            line.push_str(&format!(", {} kept as you edited them", rep.kept_edits));
        }
        if rep.gone > 0 {
            line.push_str(&format!(", {} no longer in it and kept", rep.gone));
        }
        self.log(line);
        for n in f.notes {
            self.log(format!("{name}: {n}"));
        }
        if !refused.is_empty() {
            self.log(format!(
                "{name}: left out {} server(s) that cannot connect as they are: {}",
                refused.len(),
                refused.join(" ")
            ));
        }
        self.dialog_error = None;
    }

    pub(crate) fn status_color(&self) -> Color32 {
        // green live, yellow while connecting, red after a failure, and the
        // quiet grey when the app is simply not connected
        match self.state.phase {
            Phase::Connected => self.pal.green,
            Phase::Connecting => self.pal.yellow,
            Phase::Idle => {
                if self.last_error.is_some() {
                    self.pal.red
                } else {
                    self.pal.overlay0
                }
            }
        }
    }

    pub(crate) fn status_text(&self) -> String {
        match self.state.phase {
            Phase::Idle => {
                if self.last_error.is_some() {
                    "Error".to_string()
                } else {
                    "Not connected".to_string()
                }
            }
            Phase::Connecting => "Connecting…".to_string(),
            Phase::Connected => "Connected".to_string(),
        }
    }

    /// The picture for a program row: its own icon when the executable is
    /// known, and the letter tile otherwise. Read once per path and kept.

    /// Drop a subscription and the servers it brought. Servers the user edited
    /// by hand stay: they no longer belong to anything, but they are his.
    pub(crate) fn remove_subscription(&mut self, id: &str) {
        let name = self
            .st
            .subs
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "subscription".to_string());
        let before = self.st.servers.len();
        self.st
            .servers
            .retain(|s| s.sub_id.as_deref() != Some(id) || s.raw.trim().is_empty());
        let gone = before - self.st.servers.len();
        self.st.subs.retain(|s| s.id != id);
        self.st.clamp_selection();
        self.save();
        self.log(format!("{name}: removed, with {gone} server(s) it brought."));
    }

    /// The share link of the server being edited, as a QR code on screen. The
    /// pixels are made here and never written to a file.

    pub(crate) fn open_qr(&mut self, ctx: &egui::Context) {
        let Some(srv) = self.st.servers.get(self.edit_idx) else {
            return;
        };
        if srv.locked {
            // a QR code of the link is the link, which is the address
            self.dialog_error = Some(trf(
                "{} was shared with its address hidden, so it cannot be shown as a QR code.",
                &[&srv.name],
            ));
            return;
        }
        let link = srv.raw.trim().to_string();
        if link.is_empty() {
            return;
        }
        let (dark, light) = if self.pal.light {
            ([26, 26, 26], [255, 255, 255])
        } else {
            ([0, 0, 0], [255, 255, 255])
        };
        if let Some((w, h, px)) = v2rayrust::qr::encode_rgba(&link, 6, dark, light) {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            self.qr_tex = Some(ctx.load_texture("qr", img, egui::TextureOptions::NEAREST));
            self.qr_open = true;
        }
    }

}
