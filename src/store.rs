//! Server list and settings, saved as JSON next to the app's data folder.

use crate::link::Server;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

fn def_socks() -> u16 {
    10808
}
fn def_http() -> u16 {
    10809
}
fn def_true() -> bool {
    true
}
/// A file from a build that recorded the certificate permission per server is
/// read as the one confirmation: a person who answered that dialog answered the
/// same question, and showing it again would be asking him to agree to something
/// he already agreed to.
pub fn confirm_from_legacy(st: &mut AppState) {
    if !st.insecure_ok.is_empty() {
        st.insecure_confirmed = true;
    }
}

fn def_dns() -> String {
    // the machine's own resolver: the default is not a DoH endpoint on a network
    // that blocks one
    "system".to_string()
}

fn def_theme() -> String {
    "dark".to_string()
}

fn def_mode() -> String {
    "vpn".to_string()
}

/// Where the window was last left, so a relaunch opens where the user expects.
/// Kept apart from the maximised flag: the rect is the last normal size, so
/// un-maximising after a relaunch gives the window its real size back.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WinRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

/// One subscription, as the server described it and as this app last found it.
/// Every number here came from the server's own headers or from a fetch this
/// app made; a field nobody sent stays at zero and is not shown.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Subscription {
    /// stable id of this subscription, made once when it is added
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub url: String,
    /// shown in the list: the profile title, else the host
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub support_url: Option<String>,
    #[serde(default)]
    pub announce: Option<String>,
    /// hours between refreshes, from profile-update-interval
    #[serde(default = "def_update_hours")]
    pub update_hours: u16,
    /// unix seconds of the last successful fetch
    #[serde(default)]
    pub last_update: Option<i64>,
    /// unix seconds before which a fetch must not be tried again: set when one
    /// fails, so a panel that is down is not asked once a minute for as long as
    /// the app runs
    #[serde(default)]
    pub next_try: Option<i64>,
    /// how many fetches have failed in a row, which is what widens the wait
    #[serde(default)]
    pub failures: u32,
    #[serde(default)]
    pub upload: u64,
    #[serde(default)]
    pub download: u64,
    /// 0 with a userinfo header means unlimited
    #[serde(default)]
    pub total: u64,
    /// unix seconds, 0 = never
    #[serde(default)]
    pub expire: i64,
    /// the last failure, kept so the row can show it instead of forgetting
    #[serde(default)]
    pub last_error: Option<String>,
    /// the last day (unix, /86400) a low-quota or expiring warning was shown,
    /// so it is said once a day instead of every time the app looks
    #[serde(default)]
    pub warned_day: i64,
    /// how many servers the last successful update had to leave out, and why.
    /// Zero means either "nothing was skipped" or "this file predates the
    /// count", so the card shows nothing rather than a number it cannot stand
    /// behind.
    #[serde(default)]
    pub skipped: u32,
    #[serde(default)]
    pub skip_reasons: Vec<String>,
}

impl Subscription {
    /// The same facts as the header parser's shape, for the one formatter that
    /// turns them into a sentence.
    pub fn profile(&self) -> crate::subprofile::Profile {
        crate::subprofile::Profile {
            title: self.title.clone(),
            update_hours: Some(self.update_hours),
            support_url: self.support_url.clone(),
            announce: self.announce.clone(),
            upload: self.upload,
            download: self.download,
            total: self.total,
            expire: self.expire,
            userinfo: self.total > 0 || self.expire > 0,
        }
    }
}

fn def_chart_height() -> f32 {
    240.0
}

fn def_dns_proto() -> String {
    "tcp".to_string()
}

fn def_update_hours() -> u16 {
    12
}

/// What a program's traffic does when split tunnelling names it. `Proxy` is the
/// default and means "in the tunnel", which is what happens when nothing names
/// the program at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitMode {
    /// the default, and the one the switch means: in the tunnel
    #[default]
    Proxy,
    Direct,
    Block,
}

impl SplitMode {
    pub fn label(self) -> &'static str {
        match self {
            SplitMode::Proxy => "Proxy",
            SplitMode::Direct => "Direct",
            SplitMode::Block => "Block",
        }
    }
    pub fn to_stored(self) -> &'static str {
        match self {
            SplitMode::Proxy => "proxy",
            SplitMode::Direct => "direct",
            SplitMode::Block => "block",
        }
    }
    pub fn from_stored(s: &str) -> SplitMode {
        match s.trim().to_ascii_lowercase().as_str() {
            "direct" => SplitMode::Direct,
            "block" => SplitMode::Block,
            _ => SplitMode::Proxy,
        }
    }
}

/// One program and what its traffic does. Only these three answers exist, so a
/// record can never widen what leaves the tunnel: `Proxy` is the tunnel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitRule {
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub mode: SplitMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    #[serde(default)]
    pub servers: Vec<Server>,
    #[serde(default)]
    pub selected: usize,
    /// The server profiles, in the order they were made. Empty on a file written
    /// before profiles existed, which is also a file where every server is in
    /// `Unfiled`: the two are the same state, so an old file needs no migration.
    #[serde(default)]
    pub profiles: Vec<String>,
    /// Which profile the list is showing: `None` is All. Stored, so the list he
    /// comes back to is the list he left.
    #[serde(default)]
    pub list_profile: Option<String>,
    /// The server list's order: name | latency | last_used | manual. `manual` is
    /// the order the rows were dragged into, and it is the order they are
    /// stored in, so a drag survives a restart.
    #[serde(default = "def_sort")]
    pub list_sort: String,
    /// Whether the list sorts itself by ping when a ping pass finishes. Off by
    /// default: a list that moves on its own is the kind of thing people
    /// either love or hate, and it is his list. When it is off the page says
    /// the pass finished and offers one press to sort by ping.
    #[serde(default)]
    pub auto_sort_ping: bool,
    /// When each server last carried a connection, by a hash of the server's own
    /// key, in seconds since the epoch. Kept beside the list rather than on the
    /// record: a subscription refresh replaces the record, and the date it was
    /// last used is a fact about the use, not about the link. A record imported
    /// from someone else therefore cannot carry his date with it.
    ///
    /// The id is a `u64` rather than its hex text: this map is read once per
    /// server per frame, and a number compares and copies without an allocation.
    /// In the file the ids are written as sixteen hex characters, and an entry
    /// whose id is not in that form is dropped on the way in - which is what
    /// removes what 1.136 wrote there, its raw server keys with the uuid and
    /// password in them.
    #[serde(default, skip_deserializing, serialize_with = "last_used_to_json")]
    pub last_used: std::collections::BTreeMap<u64, u64>,
    /// The same field as it came off the disk, before it is read: kept raw so
    /// the load can count what it drops instead of dropping it silently. Never
    /// written back.
    #[serde(default, rename = "last_used", skip_serializing)]
    raw_last_used: Option<serde_json::Value>,
    #[serde(default = "def_socks")]
    pub socks_port: u16,
    #[serde(default = "def_http")]
    pub http_port: u16,
    #[serde(default = "def_true")]
    pub set_system_proxy: bool,
    /// "proxy" or "vpn"
    #[serde(default = "def_mode")]
    pub mode: String,
    /// auto | google | cloudflare | custom:<value>
    #[serde(default = "def_dns")]
    pub dns: String,
    /// Two DNS addresses he typed, used for the server's own name before the
    /// tunnel exists. Empty means not set, and an empty pair leaves that lookup on
    /// the machine's resolver exactly as it was.
    #[serde(default)]
    pub dns_primary: String,
    /// He has answered the one confirmation the switch asks. The switch covers
    /// every server, so this is one flag and not a list: turning the check back
    /// on clears it, and turning it off again asks once more.
    #[serde(default)]
    pub insecure_confirmed: bool,
    /// The per-server record a build before this one wrote. Read only, and read
    /// as "he already confirmed": a person who answered a dialog once must not
    /// be shown it again for having answered a different one.
    #[serde(default)]
    pub insecure_ok: Vec<String>,
    /// What was learned about each server's certificate, as (server key, state).
    /// Written from a real handshake or a real refusal and never guessed, so the
    /// card and the list can say it before and during a connection.
    #[serde(default)]
    pub cert_states: Vec<(String, String)>,
    #[serde(default)]
    pub dns_secondary: String,
    /// dark | light | midnight
    #[serde(default = "def_theme")]
    pub theme: String,
    /// The colours the user set himself, as (role name, #rrggbb). Empty means
    /// the theme's own palette; the editor writes one entry per colour he
    /// changed, so a theme change still moves everything he did not touch.
    #[serde(default)]
    pub theme_overrides: Vec<(String, String)>,
    /// gvisor | mixed | system: which way the core carries packets through the
    /// tunnel adapter. Empty or unknown is gvisor, which is what every build
    /// before this one did.
    #[serde(default)]
    pub tun_stack: String,
    /// Set when the file held a tunnel stack that is no longer offered, so the
    /// session can say in the log that it moved to gvisor. Never saved: it
    /// describes this load, not the user's settings.
    #[serde(skip)]
    pub tun_stack_removed: bool,
    /// The per-stack measurement table that builds up to 1.147 kept. Read so an
    /// old file still loads, and never written: the comparison it belonged to is
    /// gone, and so is the switch that produced it.
    #[serde(default, skip_serializing)]
    pub stack_runs: serde_json::Value,
    #[serde(default)]
    pub allow_insecure: bool,
    #[serde(default)]
    pub allow_insecure_ciphers: bool,
    /// the core on this machine refused the per-app stats endpoint once, so it
    /// is never added again until the user clears it
    #[serde(default)]
    pub stats_off: bool,
    /// carry IPv6 through the tunnel too. Off by default: with it off, IPv6
    /// traffic is blocked outright, so nothing can leave this machine on a path
    /// the server does not carry.
    #[serde(default)]
    pub ipv6: bool,
    /// let QUIC (HTTPS over UDP 443) through the tunnel. Off by default: with
    /// it off a QUIC connection is refused with an immediate error and the
    /// browser retries over TCP, so nothing is lost but the UDP path.
    #[serde(default)]
    pub allow_quic: bool,
    /// let Cloudflare's WARP client reach its own edge while the tunnel is up.
    /// Off by default: the exception is Cloudflare's ranges only, and it is the
    /// user's call.
    #[serde(default)]
    pub allow_warp: bool,
    /// last window position, size and maximised state
    #[serde(default)]
    pub window: Option<WinRect>,
    /// how often the per-app panel is refreshed, in milliseconds
    #[serde(default = "def_traffic_period")]
    pub traffic_period_ms: u16,
    /// the subscriptions the user added. Nothing is fetched until one is here,
    /// because a URL he typed is the only thing this app ever asks for.
    #[serde(default)]
    pub subs: Vec<Subscription>,
    /// refresh the subscriptions on their own schedule. On by default, and a
    /// switch in Settings turns it off: off means the only fetch is the button.
    #[serde(default = "def_true")]
    pub auto_update_subs: bool,
    /// block everything except the tunnel while a VPN session is up. Off by
    /// default: with it on, a failed reconnect leaves the user offline until
    /// they press Disconnect.
    #[serde(default)]
    pub kill_switch: bool,
    /// start this app when the user signs in. Off until it is turned on.
    #[serde(default)]
    pub start_with_windows: bool,
    /// Wait 10 seconds for a server that does not answer, instead of the core's
    /// 5. Off by default, and marked for testing where it is offered: a longer
    /// wait turns some timeouts into slow successes, which is how a queue at
    /// the server is told apart from a hard limit there. It is not a fix.
    #[serde(default)]
    pub dial_timeout_10s: bool,
    /// connect to the selected server as soon as the app starts. Off until it
    /// is turned on.
    #[serde(default)]
    pub connect_on_launch: bool,
    /// servers this load could not read or could not build, by name. Not saved.
    #[serde(skip)]
    pub bad_servers: Vec<String>,
    /// split rules this load had to upgrade from the old shape, said once by
    /// the window and saved straight back so it happens once. Not saved.
    #[serde(skip)]
    pub rules_upgraded: usize,
    /// "last used" entries this load dropped: what 1.136 wrote with the uuid
    /// and the password in the key, and entries for servers that are gone. The
    /// scrub is in memory, so the file keeps them until something saves; the
    /// window saves once when this is not zero, so a machine that loads such a
    /// file and then never connects does not keep the plaintext on disk. Not
    /// saved.
    #[serde(skip)]
    pub last_used_scrubbed: usize,
    /// The part of that count that is the leak: entries that were stored with
    /// the server's raw key, uuid and password in them. Only this drives the
    /// sentence in the window. The other part - entries pruned because their
    /// server was deleted or edited - happens on ordinary launches and must
    /// never be announced as a leak, or the warning becomes noise on a machine
    /// that never leaked anything.
    #[serde(skip)]
    pub last_used_raw: usize,
    /// how tall the 7-day traffic chart is. The user drags its handle; the
    /// number is only ever set by that drag.
    #[serde(default = "def_chart_height")]
    pub chart_height: f32,
    /// program name to the executable it was seen running from. Kept across
    /// runs so a row from an older day still shows the program's own icon
    /// instead of a letter tile.
    #[serde(default)]
    pub exe_paths: std::collections::HashMap<String, String>,
    /// programs that do not go through the tunnel. Empty means everything
    /// does, which is what this app did before the list existed.
    #[serde(default)]
    pub split: Vec<SplitRule>,
    /// send the local network straight out instead of through the tunnel. On by
    /// default, because a printer or a NAS is not something to route abroad.
    #[serde(default = "def_true")]
    pub bypass_lan: bool,
    /// block the domains in a rule set the user chose. Off by default, and the
    /// app ships no list of its own.
    #[serde(default)]
    pub block_ads: bool,
    /// the rule set address the user typed. Shown and editable, never guessed.
    #[serde(default)]
    pub ads_url: String,
    /// The rule set's last seen version: the ETag or Last-Modified its address
    /// answered with, and when that was read. Only ever compared, never used to
    /// download anything.
    #[serde(default)]
    pub ruleset_seen: Option<(String, i64)>,
    /// plain DNS inside the tunnel: "tcp" (what this app has always done) or
    /// "udp"
    #[serde(default = "def_dns_proto")]
    pub dns_proto: String,
    /// DNS over HTTP/3 for an https resolver
    #[serde(default)]
    pub dns_h3: bool,
    /// answer names with a fake address so the tunnel carries the name, not
    /// just the connection. Off by default: it changes what a name resolves to.
    #[serde(default)]
    pub dns_fakeip: bool,
    /// ask the core for its per-connection log lines. Off by default: they are
    /// two lines per connection, which is hundreds a second while a browser is
    /// open, and everything that explains a failure is written anyway.
    #[serde(default)]
    pub detailed_log: bool,
    /// The last answer given in the Share dialog, so the next one opens on it.
    /// Cheap to keep and it is the answer he gave last time.
    #[serde(default)]
    pub share_locked: bool,
    /// Fail closed: when the core dies while a session was live, keep the kill
    /// switch's filters armed instead of releasing them, so traffic stays
    /// blocked until the user retries or disconnects. Off by default, because it
    /// turns a dead tunnel into a machine with no network until someone acts.
    #[serde(default)]
    pub fail_closed: bool,
    /// The language the window draws in: Arabic unless the setting says
    /// otherwise. A file written before the language existed has no key at all,
    /// and `def_lang` is what it loads as.
    #[serde(default = "def_lang")]
    pub lang: crate::lang::Lang,
    /// The size the window draws its text at: one of `fonts::SCALES`, applied to
    /// every size the window asks for. A file written before this existed has no
    /// key at all and loads at 1.0, which is the size it always drew at.
    #[serde(default = "def_font_scale")]
    pub font_scale: f32,
    /// The family the window draws its Latin in: the bundled face unless the
    /// setting says otherwise. Only a face that passed the Arabic gate on this
    /// machine is ever offered, so a stored id that is no longer installed
    /// draws in the bundled one rather than in nothing.
    #[serde(default = "def_font_family")]
    pub font_family: String,
}

fn def_font_scale() -> f32 {
    1.0
}

fn def_font_family() -> String {
    crate::fonts::BUNDLED.id.to_string()
}

fn def_traffic_period() -> u16 {
    1000
}

/// What a file with no `lang` key loads as. Named rather than left to
/// `Lang::default`, so the promise in the field's own doc is a function a test
/// can call by name.
/// The server list's order when the file does not say: the name order, which is
/// what the list did before the order was stored at all.
fn def_sort() -> String {
    "name".to_string()
}

/// The key a "last used" date is stored under: the server's own key, hashed.
///
/// `Server::key()` is a pipe-joined string whose fourth field is the uuid and
/// whose fifth is the password. The state file seals those two values on the
/// record, and a map keyed by the raw string wrote them out again in clear a
/// few lines further down - so a copy of the file handed back a working
/// credential, which is exactly what the sealing is for. 1.136 shipped that.
///
/// A hash rather than a sealed key: sealing would keep the secret out of the
/// file but the entry would still name the server and its address, and the file
/// has no business listing those either. Sixteen hex characters keep the
/// entries apart and say nothing.
///
/// FNV-1a rather than SHA-256: this runs once per server when the list is built
/// and again in the fingerprint that decides whether to rebuild it, so it is on
/// the frame path. A hundred servers at SHA-256 is a hundred microseconds a
/// frame for an identifier whose only job is to be stable inside this one file.
/// FNV-1a is a few nanoseconds, and it is defined here rather than taken from
/// the standard library's hasher, whose output is allowed to change between
/// Rust versions - which would quietly orphan every date in the file.
fn entry_key(key: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.trim().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Whether a stored id is one of this file's own: sixteen lowercase hex
/// characters. Anything else in the map was written by 1.136, which stored the
/// server's raw key - uuid and password included - and is dropped rather than
/// carried forward.
fn is_entry_key(k: &str) -> bool {
    k.len() == 16 && k.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}


/// Write the map the same way: an id is sixteen hex characters in the file, so
/// the file says nothing about the server and still reads back exactly.
fn last_used_to_json<S>(
    map: &std::collections::BTreeMap<u64, u64>,
    s: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::SerializeMap;
    let mut m = s.serialize_map(Some(map.len()))?;
    for (k, v) in map {
        m.serialize_entry(&format!("{k:016x}"), v)?;
    }
    m.end()
}

/// Now, in seconds since the epoch, as the "last used" order stores it. A clock
/// that is wrong gives a wrong order; a clock that goes backwards gives a date
/// in the future, which sorts first and is the honest answer to "when".
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn def_lang() -> crate::lang::Lang {
    crate::lang::Lang::Arabic
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            servers: Vec::new(),
            selected: 0,
            profiles: Vec::new(),
            list_profile: None,
            list_sort: def_sort(),
            auto_sort_ping: false,
            last_used: std::collections::BTreeMap::new(),
            raw_last_used: None,
            last_used_scrubbed: 0,
            last_used_raw: 0,
            tun_stack: String::new(),
            tun_stack_removed: false,
            stack_runs: serde_json::Value::Null,
            socks_port: def_socks(),
            http_port: def_http(),
            set_system_proxy: true,
            mode: def_mode(),
            dns: def_dns(),
            insecure_confirmed: false,
            insecure_ok: Vec::new(),
            cert_states: Vec::new(),
            dns_primary: String::new(),
            dns_secondary: String::new(),
            theme: def_theme(),
            theme_overrides: Vec::new(),
            allow_insecure: false,
            allow_insecure_ciphers: false,
            stats_off: false,
            ipv6: false,
            allow_quic: false,
            allow_warp: false,
            window: None,
            traffic_period_ms: def_traffic_period(),
            detailed_log: false,
            share_locked: false,
            fail_closed: false,
            lang: def_lang(),
            font_scale: def_font_scale(),
            font_family: def_font_family(),
            subs: Vec::new(),
            auto_update_subs: true,
            dial_timeout_10s: false,
            start_with_windows: false,
            connect_on_launch: false,
            bad_servers: Vec::new(),
            rules_upgraded: 0,
            chart_height: def_chart_height(),
            exe_paths: Default::default(),
            kill_switch: false,
            split: Vec::new(),
            bypass_lan: true,
            block_ads: false,
            ads_url: String::new(),
            ruleset_seen: None,
            dns_proto: def_dns_proto(),
            dns_h3: false,
            dns_fakeip: false,
        }
    }
}

/// FNV-1a over the state as it is written, so the check costs no allocation.
/// The same function, seed and multiplier as `cfgfile::Digest::of`: the bytes
/// hashed are the same bytes, which a test holds.
pub fn state_fingerprint(st: &AppState) -> u64 {
    struct Fnv(u64);
    impl Fnv {
        fn take(&self) -> u64 {
            self.0
        }
    }
    impl std::io::Write for Fnv {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            for b in buf {
                self.0 ^= *b as u64;
                self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    struct Hashing<'a>(&'a mut Fnv);
    impl std::io::Write for Hashing<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }
    let mut fnv = Fnv(0xcbf2_9ce4_8422_2325);
    match serde_json::to_writer(Hashing(&mut fnv), st) {
        Ok(()) => fnv.take(),
        // a state that cannot be serialised is not "unchanged"
        Err(_) => 0,
    }
}

impl AppState {
    pub fn current(&self) -> Option<&Server> {
        self.servers.get(self.selected)
    }

    /// Read the map off the disk: an id is sixteen hex characters, and anything
    /// else is an entry 1.136 wrote - the server's raw key, uuid and password
    /// included - which is counted and dropped here so the window can say so and
    /// save once, taking it off the disk.
    pub fn adopt_raw_last_used(&mut self) {
        let Some(raw) = self.raw_last_used.take() else {
            return;
        };
        let Some(obj) = raw.as_object() else { return };
        let mut kept = std::collections::BTreeMap::new();
        let mut dropped = 0usize;
        for (k, v) in obj {
            let at = v.as_u64().unwrap_or(0);
            match u64::from_str_radix(k, 16) {
                Ok(id) if is_entry_key(k) && at > 0 => {
                    kept.insert(id, at);
                }
                _ => dropped += 1,
            }
        }
        self.last_used = kept;
        self.last_used_scrubbed += dropped;
        self.last_used_raw += dropped;
    }

    /// Drop every "last used" entry that is not one of this file's own, and
    /// every entry that no longer names a stored server.
    ///
    /// Two jobs, both of them about a file that already exists on a machine:
    /// a 1.136 file holds the map keyed by the server's raw key, which carries
    /// the uuid and the password in clear, so those entries are dropped here and
    /// the next save writes the file without them; and nothing has ever pruned
    /// this map, so an entry for a server that was deleted stayed for the life
    /// of the install. The dates that survive are the ones for servers that are
    /// still in the list, keyed the way this build keys them.
    pub fn scrub_last_used(&mut self) -> usize {
        let live: std::collections::BTreeSet<u64> =
            self.servers.iter().map(|s| entry_key(&s.key())).collect();
        let before = self.last_used.len();
        self.last_used.retain(|k, _| live.contains(k));
        let dropped = before - self.last_used.len();
        self.last_used_scrubbed += dropped;
        dropped
    }

    /// Remember that this server carried a connection at `at`. One entry per
    /// server key, replaced on every connect, which is what makes "last used"
    /// an order rather than a history.
    pub fn note_connected(&mut self, key: &str, at: u64) {
        if key.trim().is_empty() || at == 0 {
            return;
        }
        self.last_used.insert(entry_key(key), at);
    }

    /// When this server last carried a connection, or `None` if it never has.
    /// A server that was never used is not "used at zero": the order puts it
    /// last instead of pretending it is older than everything.
    /// The same lookup, by the hash the server already computed: the list asks
    /// once per row per frame, and building the key string for it was 2,680
    /// allocations a frame.
    pub fn last_used_hash(&self, hash: u64) -> Option<u64> {
        self.last_used.get(&hash).copied().filter(|v| *v > 0)
    }

    pub fn last_used_at(&self, key: &str) -> Option<u64> {
        self.last_used.get(&entry_key(key)).copied().filter(|v| *v > 0)
    }

    pub fn clamp_selection(&mut self) {
        if self.servers.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.servers.len() {
            self.selected = self.servers.len() - 1;
        }
    }

    pub fn load(path: &Path) -> Self {
        // the copies beside the file are ours, and one of them was written to
        // hold credentials in clear: seal it here, before anything reads it
        let _ = seal_backups(path);
        match fs::read_to_string(path) {
            Ok(txt) => match serde_json::from_str::<AppState>(&txt) {
                Ok(mut st) => {
                    // system and mixed are gone: a value the window cannot show
                    // must not stay in the file, and the move is silent in the
                    // file and said once in the log
                    let had = st.tun_stack.trim().to_ascii_lowercase();
                    if had == "system" || had == "mixed" {
                        st.tun_stack = "gvisor".to_string();
                        st.tun_stack_removed = true;
                    }
                    // the table itself is dropped on the way in; the field
                    // above exists only so an old file still loads
                    AppState::repair_from_links(&mut st);
                    repair_split_rules(&mut st);
                    unseal_servers(&mut st);
                    st.adopt_raw_last_used();
                    st.scrub_last_used();
                    // A server whose profile is not in the list - a hand-edited
                    // file, or one from a build with more profiles - gets its
                    // profile back rather than disappearing behind a selector
                    // that has no name for it.
                    crate::profiles::adopt_orphans(&mut st.profiles, &st.servers);
                    // and a selected profile that no longer exists is All, so a
                    // deleted profile cannot leave the list empty on next launch
                    if let Some(p) = &st.list_profile {
                        if !st.profiles.iter().any(|x| x == p) {
                            st.list_profile = None;
                        }
                    }
                    st
                }
                Err(_) => {
                    // a damaged file may be the only copy of the server list,
                    // so it is kept next to the new one instead of overwritten
                    let _ = fs::copy(path, path.with_extension("json.bad"));
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// Two repairs for a server already in the list, so the user does not have
    /// to re-import anything.
    ///
    /// A record that still carries its original link was never edited by hand,
    /// so the link is the truth: an older import could not parse a port written
    /// as `host:8443/` and quietly fell back to 443, which sends the connection
    /// to the wrong place, and a path encoded twice was kept with its escape.
    /// Re-reading the link fixes both.
    ///
    /// Records without a link get the escape decoded again, which is a no-op
    /// for a value that has none left.
    fn repair_from_links(st: &mut AppState) {
        for s in &mut st.servers {
            // a name imported by an older build stops being able to forge a line
            // the next time the app starts
            s.clean_text();
            if !s.raw.trim().is_empty() {
                if let Ok(from_link) = crate::link::parse_link(&s.raw) {
                    if from_link.port != 0 && from_link.port != s.port {
                        s.port = from_link.port;
                    }
                    if !from_link.path.is_empty() && from_link.path != s.path {
                        s.path = from_link.path;
                    }
                    continue;
                }
            }
            if s.path.contains('%') {
                s.path = crate::link::pct_decode_deep(&s.path);
            }
            if s.alpn.contains('%') {
                s.alpn = crate::link::pct_decode_deep(&s.alpn);
            }
        }
    }

/// Said once per run: whether the window has already been told that this build
/// cannot seal a secret. The sentence is a fact about the build, not about the
/// save, so repeating it on every save would bury the log.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        // A save with nothing new in it costs nothing. The window drag and the
        // traffic page both save, and on most frames neither has anything to
        // say. Hashed as it is written, not written and then hashed: a list of
        // 2,680 servers is megabytes of JSON, and building that string on every
        // call was the whole cost of the check it exists for.
        let fingerprint = state_fingerprint(self);
        if last_saved_for(path) == Some(fingerprint) {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Before the first save that carries the skip count, keep the file as it
        // was: an older build reads the new file fine, but the copy is what the
        // user can go back to if anything about this release is wrong.
        let _ = backup_before_skips(path);
        // Before the first save that seals a secret, keep the file as it was.
        // His file is the risk here, not the cipher: if a sealed value ever
        // cannot be read back, the copy with the clear value is beside it.
        let _ = backup_before_sealing(path);
        let mut sealed = self.clone();
        seal_servers(&mut sealed);
        let txt = serde_json::to_string(&sealed).unwrap_or_else(|_| "{}".to_string());
        // write to a temp file then rename, so a crash never leaves a half file
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, txt)?;
        fs::rename(&tmp, path)?;
        // the pre-sealing copy is a plaintext copy of every credential: once
        // the file it protects holds nothing in clear, it goes
        let _ = drop_seal_backup_after_save(path);
        remember_last_saved(path, fingerprint);
        Ok(())
    }
}

/// What the last write to each path put there, as a fingerprint of the state in
/// clear. A save that would write the same file again does not write it.
///
/// Per path, and not one entry in total: a single entry was defeated by any
/// save to a different file in between, so a state that had not changed was
/// written again. The app has one state file, but the tests have several, and a
/// rule that only holds when nothing else saves is not a rule. The list is
/// short and pruned, because the paths that matter are the ones just written.
static LAST_SAVED: std::sync::Mutex<Vec<(std::path::PathBuf, u64)>> =
    std::sync::Mutex::new(Vec::new());

/// How many paths remember their last write.
const LAST_SAVED_KEEP: usize = 8;

/// The fingerprint remembered for `path`, if any.
fn last_saved_for(path: &std::path::Path) -> Option<u64> {
    let g = LAST_SAVED.lock().ok()?;
    g.iter().find(|(p, _)| p == path).map(|(_, h)| *h)
}

/// Remember `path`'s fingerprint, newest first, keeping the list short.
fn remember_last_saved(path: &std::path::Path, fingerprint: u64) {
    if let Ok(mut g) = LAST_SAVED.lock() {
        g.retain(|(p, _)| p != path);
        g.insert(0, (path.to_path_buf(), fingerprint));
        g.truncate(LAST_SAVED_KEEP);
    }
}

pub fn data_dir() -> PathBuf {
    // A test run must never touch the real folder: one environment variable,
    // checked before the OS answers, so a test on a developer's machine cannot
    // overwrite the crash log or the server list.
    if let Ok(dir) = std::env::var("V2RAYRUST_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join(crate::APP_NAME);
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".config").join(crate::APP_NAME);
        }
    }
    PathBuf::from(".").join(crate::APP_NAME)
}

/// Load, and say out loud when the file gave back less than it holds.
///
/// The count comes from the file's own `servers` array, before any of this
/// crate's types touch it, so a build that silently skips a record it cannot
/// read is caught here instead of at the next save, when the record is gone.
/// A server that parses but cannot be built is caught the same way.
pub fn load_checked(path: &Path) -> (AppState, Option<String>) {
    let raw = fs::read_to_string(path).ok();
    let st = AppState::load(path);
    let Some(raw) = raw else {
        return (st, None);
    };
    let want = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("servers").and_then(|s| s.as_array()).map(|a| a.len()))
        .unwrap_or(st.servers.len());
    let got = st.servers.len();
    let unbuildable: Vec<String> = st
        .servers
        .iter()
        .filter(|s| crate::vpn::outbound(s).is_err())
        .map(|s| s.name.clone())
        .collect();
    if got < want {
        // name what is missing, so the window can offer to remove it rather
        // than only saying that something is
        let mut st = st;
        if let Some(arr) = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v.get("servers").and_then(|s| s.as_array()).cloned())
        {
            st.bad_servers = arr
                .iter()
                .filter_map(|v| v.get("name").and_then(|n| n.as_str()))
                .filter(|n| !st.servers.iter().any(|s| s.name == *n))
                .map(|n| n.to_string())
                .collect();
        }
        return (
            st,
            Some(format!(
                "warning: only {got} of the {want} servers in {} could be read. The file has not been touched, and this run will not write over it. The copy from before this build is at {}.",
                path.display(),
                backup_path(path).display()
            )),
        );
    }
    if !unbuildable.is_empty() {
        let mut st = st;
        st.bad_servers = unbuildable.clone();
        return (
            st,
            Some(format!(
                "warning: {} server(s) in {} cannot be built by this build: {}. The file has not been touched, and this run will not write over it. The copy from before this build is at {}.",
                unbuildable.len(),
                path.display(),
                unbuildable.join(", "),
                backup_path(path).display()
            )),
        );
    }
    (st, None)
}

/// Split rules stored before 1.66 hold the Apps page's display name, which has
/// `.exe` stripped, so the config builder dropped every one of them.
///
/// The upgrade never drops a rule: a rule that no longer matches a process
/// leaves that process's traffic in the tunnel, which is the safe direction,
/// while a dropped rule could let traffic out around it. A value with a path is
/// cut to its file name, a value without `.exe` gets one, and a value that
/// still cannot be read as a program file is left exactly as it was.
pub fn repair_split_rules(st: &mut AppState) {
    let mut changed = 0usize;
    for r in st.split.iter_mut() {
        let original = r.exe.trim().to_string();
        let mut v = original.clone();
        if v.contains(['/', '\\']) {
            v = v.rsplit(['\\', '/']).next().unwrap_or(&v).to_string();
        }
        if !v.to_ascii_lowercase().ends_with(".exe") {
            v = format!("{v}.exe");
        }
        if crate::vpn::clean_process_name(&v).is_some() && v != original {
            r.exe = v;
            changed += 1;
        }
    }
    st.rules_upgraded = changed;
}

/// What the window says once, on the first launch after a file written by
/// 1.136 or 1.137 was found and cleaned. Two sentences, because they answer two
/// different questions: what happened to the file, and what to do if a copy of
/// it left the machine - which the scrub cannot reach and this app cannot fix.
pub fn last_used_scrub_notice(n: usize) -> Option<String> {
    // `n` is the raw-key count, never the prune count: see AppState.last_used_raw
    if n == 0 {
        return None;
    }
    Some(format!(
        "{} {}",
        crate::lang::tr("This file listed your server keys in clear; it has been cleaned, and the log from before is not affected."),
        crate::lang::tr("If that file was ever copied off this machine, change the uuid on the server.")
    ))
}

/// What to say when a load dropped "last used" entries that were written in
/// clear. `None` when nothing was dropped, which is every load after the first.
pub fn last_used_scrubbed_line(n: usize) -> Option<String> {
    if n == 0 {
        return None;
    }
    Some(format!(
        "warning: {n} entry(s) in the state file held a server's uuid and password in clear, written by an earlier build. They were removed and the file is being written again without them. If a copy of that file was ever shared or copied off this machine, rotate the server's uuid."
    ))
}

/// Save everything except the servers array, which is taken from the file on
/// disk exactly as it is. A run that could not read every server must not be
/// able to write over them, but that is no reason to stop a theme, a port, a
/// subscription or the window position from being kept.
pub fn save_keeping_servers(st: &AppState, path: &Path) -> std::io::Result<()> {
    let on_disk = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let mut mine = serde_json::to_value(st).unwrap_or_else(|_| serde_json::json!({}));
    if let (Some(old), Some(obj)) = (on_disk, mine.as_object_mut()) {
        if let Some(servers) = old.get("servers") {
            obj.insert("servers".to_string(), servers.clone());
        }
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let txt = serde_json::to_string_pretty(&mine).unwrap_or_else(|_| "{}".to_string());
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, txt)?;
    fs::rename(&tmp, path)
}

/// The one line the log gets when old split rules were upgraded, or nothing
/// when there was nothing to do.
pub fn rules_upgraded_line(n: usize) -> Option<String> {
    (n > 0).then(|| {
        format!(
            "Upgraded {n} split-tunnel rule(s) to the program file name the core matches on. They were stored as labels without .exe, so they had never been written into the config."
        )
    })
}

pub fn state_path() -> PathBuf {
    data_dir().join("servers.json")
}

/// The copy of the state file taken before a build that can reshape it writes
/// over it. One name, one copy: an existing backup is never replaced, because
/// the whole point is that it is the file an older build could read.
pub fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak-v1.62")
}

/// Seal a value that may be empty: an empty field stays empty rather than
/// becoming a sealed blob of nothing, so the file stays readable by a person
/// looking at it and an unset field cannot be mistaken for a set one.
fn seal_field(v: &str) -> String {
    if v.trim().is_empty() {
        String::new()
    } else {
        crate::secret::seal(v)
    }
}

/// Seal every secret a server or a subscription carries, in a state that is
/// about to be written.
///
/// The two credential fields were sealed and the original share link was not,
/// which left the same uuid and password sitting in clear one line above them:
/// `raw` is the whole link the server was imported from, credentials included.
/// A subscription's address is a credential too - it is the token that fetches
/// the server list - so it is sealed with them.
pub fn seal_servers(st: &mut AppState) {
    for s in &mut st.servers {
        s.uuid = seal_field(&s.uuid);
        s.password = seal_field(&s.password);
        // The plugin's options are sealed with the credentials, not with the
        // plain fields: they carry the server's path, its Host header and, for a
        // certificate-pinned plugin, the certificate itself - the same material
        // the original link holds, and the link is sealed.
        s.plugin_opts = seal_field(&s.plugin_opts);
        s.raw = seal_field(&s.raw);
    }
    for sub in &mut st.subs {
        sub.url = seal_field(&sub.url);
    }
}

/// Read them back. A value from a file written before sealing existed comes
/// through unchanged, which is what makes the migration safe.
pub fn unseal_servers(st: &mut AppState) {
    for s in &mut st.servers {
        s.uuid = crate::secret::unseal(&s.uuid);
        s.password = crate::secret::unseal(&s.password);
        s.plugin_opts = crate::secret::unseal(&s.plugin_opts);
        s.raw = crate::secret::unseal(&s.raw);
    }
    for sub in &mut st.subs {
        sub.url = crate::secret::unseal(&sub.url);
    }
}

/// Whether this written state still holds a secret in clear. Used to decide
/// whether the pre-sealing copy is still needed: once every secret in the file
/// is sealed, the copy beside it is the only thing left holding one.
pub fn has_clear_secret(txt: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(txt) else {
        // a file that cannot be read is not proof that it is clean
        return true;
    };
    clear_secret_in(&v)
}

/// The same question about a parsed state.
fn clear_secret_in(v: &serde_json::Value) -> bool {
    let clear_in = |obj: &serde_json::Value, keys: &[&str]| {
        keys.iter().any(|k| {
            obj.get(*k)
                .and_then(|x| x.as_str())
                .map(|x| !x.is_empty() && !crate::secret::is_sealed(x))
                .unwrap_or(false)
        })
    };
    if let Some(list) = v.get("servers").and_then(|s| s.as_array()) {
        if list
            .iter()
            .any(|s| clear_in(s, &["uuid", "password", "plugin_opts", "raw"]))
        {
            return true;
        }
    }
    if let Some(list) = v.get("subs").and_then(|s| s.as_array()) {
        if list.iter().any(|s| clear_in(s, &["url"])) {
            return true;
        }
    }
    false
}

/// Drop the pre-sealing copy once the file beside it holds nothing in clear.
/// The copy exists for one reason - a sealed value that cannot be read back -
/// and it is itself a plaintext copy of every credential, so it must not
/// outlive that need. Returns whether it was removed.
pub fn drop_seal_backup_after_save(path: &Path) -> bool {
    let bak = seal_backup_path(path);
    if !bak.exists() {
        return false;
    }
    let Ok(txt) = fs::read_to_string(path) else {
        return false;
    };
    if has_clear_secret(&txt) {
        return false;
    }
    fs::remove_file(&bak).is_ok()
}

/// A copy of the state file with every secret sealed, or `None` when the copy
/// cannot be kept without a clear secret.
///
/// A backup exists so a list can be recovered. It does not need a readable
/// password to do that: the same build that recovers from it can read a sealed
/// value. So a copy is never written, and never left behind, holding a secret
/// in clear - which is what `bak-v1.71` did, by design, for one save.
///
/// `seal` is passed in rather than called, so both branches can be held by a
/// test on a build with no DPAPI at all: the platform's sealer, or `None` when
/// this build cannot seal anything.
pub fn sealed_copy(txt: &str, seal: Option<&dyn Fn(&str) -> String>) -> Option<String> {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(txt) else {
        // a copy that cannot be read cannot be sealed either, and deleting a
        // file whose contents are unknown is worse than leaving it: the load
        // path already keeps a damaged file aside rather than losing it
        return Some(txt.to_string());
    };
    if !clear_secret_in(&v) {
        return Some(txt.to_string());
    }
    let Some(seal) = seal else {
        // no way to seal it here: a copy that has to hold a clear password is
        // not worth having
        return None;
    };
    let seal_fields = |obj: &mut serde_json::Value, keys: &[&str]| {
        for k in keys {
            if let Some(serde_json::Value::String(value)) = obj.get_mut(*k) {
                if !value.is_empty() && !crate::secret::is_sealed(value) {
                    *value = seal(value);
                }
            }
        }
    };
    if let Some(list) = v.get_mut("servers").and_then(|s| s.as_array_mut()) {
        for srv in list.iter_mut() {
            seal_fields(srv, &["uuid", "password", "plugin_opts", "raw"]);
        }
    }
    if let Some(list) = v.get_mut("subs").and_then(|s| s.as_array_mut()) {
        for sub in list.iter_mut() {
            seal_fields(sub, &["url"]);
        }
    }
    serde_json::to_string(&v).ok()
}

/// The three copies that sit beside the state file, oldest name first.
pub fn backup_paths(path: &Path) -> [PathBuf; 3] {
    [
        path.with_extension("json.bak-v1.62"),
        seal_backup_path(path),
        skips_backup_path(path),
    ]
}

/// What the startup pass found and did to the copies beside the state file, for
/// the log. Filled once, read once.
static BACKUP_NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Take the lines the startup pass produced, and forget them.
pub fn take_backup_notes() -> Vec<String> {
    BACKUP_NOTES
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

/// Seal what can be sealed in the copies beside the state file, and remove a
/// copy that cannot be kept without a clear secret.
///
/// This is the fix for a copy this app wrote itself: `bak-v1.71` was a
/// deliberate plaintext copy of every credential, kept until the first sealed
/// save, and a file that is never saved again keeps it forever. A copy that
/// still holds a clear secret is rewritten with the secret sealed; on a build
/// that cannot seal, it is removed, because the alternative is a password on
/// disk in clear next to the list it belongs to.
pub fn seal_backups(path: &Path) -> Vec<String> {
    let mut notes = Vec::new();
    let seal = crate::secret::can_seal();
    for bak in backup_paths(path) {
        if !bak.exists() {
            continue;
        }
        let Ok(txt) = fs::read_to_string(&bak) else {
            continue;
        };
        if !has_clear_secret(&txt) {
            continue;
        }
        match sealed_copy(&txt, seal.then_some(&crate::secret::seal as &dyn Fn(&str) -> String)) {
            Some(sealed) => {
                if sealed != txt && fs::write(&bak, sealed).is_ok() {
                    notes.push(format!(
                        "Sealed the credentials in the copy of the server list at {}: a backup does not need a readable password to recover a list.",
                        bak.display()
                    ));
                }
            }
            None => {
                if fs::remove_file(&bak).is_ok() {
                    notes.push(format!(
                        "Removed the copy of the server list at {}: it held credentials in clear and this build cannot seal them.",
                        bak.display()
                    ));
                }
            }
        }
    }
    if let Ok(mut g) = BACKUP_NOTES.lock() {
        g.extend(notes.iter().cloned());
    }
    notes
}

/// Write a copy of `txt` at `bak`, with the credentials sealed. A build that
/// cannot seal does not write the copy at all: a backup holding a clear
/// password is the defect this whole path exists to stop repeating.
fn write_sealed_copy(txt: &str, bak: &Path) -> std::io::Result<bool> {
    let seal = crate::secret::can_seal();
    match sealed_copy(txt, seal.then_some(&crate::secret::seal as &dyn Fn(&str) -> String)) {
        Some(sealed) => fs::write(bak, sealed).map(|_| true),
        // not written at all, and the caller says so rather than reporting a
        // copy that does not exist
        None => Ok(false),
    }
}

/// Where the pre-sealing copy goes.
pub fn seal_backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak-v1.71")
}

/// Copy the state file once, before the first save that seals anything, and
/// only when it still holds a secret in clear. Returns the path when it copied.
pub fn backup_before_sealing(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let bak = seal_backup_path(path);
    if bak.exists() {
        return Ok(None);
    }
    let Ok(txt) = fs::read_to_string(path) else {
        return Ok(None);
    };
    // every secret the file can hold, not just the two that were sealed first:
    // a share link or a subscription address still in clear is exactly what
    // this copy exists for
    if !has_clear_secret(&txt) {
        return Ok(None);
    }
    Ok(write_sealed_copy(&txt, &bak)?.then_some(bak))
}

/// Where the pre-skip-count copy goes.
pub fn skips_backup_path(path: &Path) -> PathBuf {
    path.with_extension("json.bak-v1.83")
}

/// Copy the state file once, before the first write that adds the skip count to
/// a subscription. Taken only when the file on disk does not have the field yet,
/// so it is a copy of the file as the release before this one left it.
pub fn backup_before_skips(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let bak = skips_backup_path(path);
    if bak.exists() {
        return Ok(None);
    }
    let Ok(txt) = fs::read_to_string(path) else {
        return Ok(None);
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return Ok(None);
    };
    let subs = v.get("subs").and_then(|s| s.as_array());
    let Some(subs) = subs else {
        return Ok(None);
    };
    if subs.is_empty() {
        return Ok(None);
    }
    // only when no subscription carries the field yet
    let has = subs
        .iter()
        .any(|s| s.get("skipped").is_some() || s.get("skip_reasons").is_some());
    if has {
        return Ok(None);
    }
    let txt = fs::read_to_string(path)?;
    Ok(write_sealed_copy(&txt, &bak)?.then_some(bak))
}

/// Take that copy, once. Returns the path when it copied, None when the backup
/// was already there or there was no file to copy.
pub fn backup_once(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let bak = backup_path(path);
    if bak.exists() || !path.exists() {
        return Ok(None);
    }
    let txt = fs::read_to_string(path)?;
    Ok(write_sealed_copy(&txt, &bak)?.then_some(bak))
}

#[cfg(test)]
mod tests {
    /// A real server key never reaches the state file. The key is a pipe-joined
    /// string carrying the uuid and the password, and the file seals those two
    /// values on the record; an entry keyed by the raw string would put them
    /// back in clear. The test is on the shape, not on a value: every stored key
    /// is 64 lowercase hex characters, and nothing that looks like a uuid, a
    /// password or a host appears anywhere in the file.
    #[test]
    fn no_state_file_key_carries_a_credential_or_a_name() {
        let mut st = AppState::default();
        let mut srv = Server {
            name: "Berlin-02".into(),
            protocol: "vless".into(),
            address: "de2.example.com".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            password: "hunter2-not-in-the-file".into(),
            network: "ws".into(),
            path: "/ray".into(),
            ..Default::default()
        };
        srv.security = "tls".into();
        let key = srv.key();
        st.servers.push(srv);
        st.note_connected(&key, 1_700_000_000);
        assert_eq!(st.last_used_at(&key), Some(1_700_000_000));
        // the file as it is actually written, which is where the sealing
        // happens: serializing the state directly would be a different thing
        let path = tmp("last-used-keys");
        st.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let map = v.get("last_used").and_then(|m| m.as_object()).expect("the map is there");
        assert_eq!(map.len(), 1);
        for k in map.keys() {
            assert_eq!(k.len(), 16, "a stored key is a hash, not a server: {k}");
            assert!(
                k.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "a stored key is lowercase hex: {k}"
            );
            // the shape, not the value: no field separator, no uuid, no host
            assert!(!k.contains('|'), "a stored key holds no field separator: {k}");
            assert!(!k.contains('.'), "a stored key names no host: {k}");
            assert!(!k.contains("1111"), "a stored key holds no uuid: {k}");
        }
        assert!(!text.contains("hunter2"), "the password is not in the file");
        assert!(!text.contains("1111-2222"), "the uuid is not in the file");
    }

    /// The hash is defined in this tree, so its output is part of the file's
    /// format: a later edit to the constants would pass every round-trip test and
    /// silently orphan every date on every machine. These are the published
    /// FNV-1a 64 values.
    #[test]
    fn the_hash_answers_the_published_values() {
        assert_eq!(entry_key(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(entry_key("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(entry_key("foobar"), 0x8594_4171_f739_67e8);
        // and the file's form of it is sixteen hex characters
        assert_eq!(format!("{:016x}", entry_key("foobar")), "85944171f73967e8");
    }

    /// A file written by 1.136 holds the map keyed by the server's raw key, and
    /// that key carries the uuid and the password. Loading such a file drops
    /// those entries, and the next save writes it without them - which is the
    /// scrub, not just a promise not to write them again.
    /// A file written by a build that had the stack comparison still loads: the
    /// table is read and dropped, the stored stack is read as gvisor and the
    /// session is told it was moved. The comparison is gone, so the only thing
    /// this has to do is not fail on the file that carries its remains.
    #[test]
    fn a_file_with_the_old_stack_table_still_loads() {
        let p = tmp("old-stack-table");
        std::fs::write(
            &p,
            r#"{"tun_stack":"mixed","stack_runs":{"unit":1,"runs":{"mixed":{"ping_ms":35.0,"mbps":15.0,"at":1700000000,"bytes":8388608,"server":"s"}}}}"#,
        )
        .expect("write");
        let st = AppState::load(&p);
        assert_eq!(st.tun_stack, "gvisor", "the removed stack reads as the one stack");
        assert!(st.tun_stack_removed, "and the session is told it moved");
        // written back without the table at all
        st.save(&p).expect("saved");
        let text = std::fs::read_to_string(&p).expect("read");
        assert!(
            !text.contains("stack_runs"),
            "the table is not written back: {text}"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_file_from_before_the_fix_is_scrubbed_on_load() {
        // first statement, as in lang.rs: this test changes the language global
        let _serial = crate::lang::test_lock();
        let path = tmp("scrubbed");
        let raw_key = "vless|de2.example.com|443|11111111-2222-3333-4444-555555555555|hunter2|ws|/ray";
        let mut st = AppState::default();
        st.servers.push(Server {
            name: "Berlin-02".into(),
            protocol: "vless".into(),
            address: "de2.example.com".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            password: "hunter2".into(),
            ..Default::default()
        });
        // as 1.136 wrote it: the raw server key, in clear, as the map's key
        let mut v = serde_json::to_value(&st).unwrap();
        v["last_used"] = serde_json::json!({ raw_key: 1_700_000_000u64 });
        let text = serde_json::to_string(&v).unwrap();
        assert!(text.contains("hunter2"), "the old file really did hold it");
        fs::write(&path, &text).unwrap();

        let loaded = AppState::load(&path);
        assert!(loaded.last_used.is_empty(), "the raw-key entry is dropped");
        assert_eq!(loaded.last_used_scrubbed, 1, "the window is told, so it saves once");
        assert!(last_used_scrubbed_line(1).unwrap().contains("rotate the server's uuid"));
        // and the sentence the window shows, in both halves: the first says what
        // was found and cleaned, the second what to do if a copy left the
        // machine. This test is what stops either from quietly disappearing.
        // the language is English here so the sentence can be read in the test;
        // in Arabic the same two strings come out shaped, which is the window's
        // job, not this function's
        let was = crate::lang::get();
        crate::lang::set(crate::lang::Lang::English);
        let notice = last_used_scrub_notice(1).expect("a file that was scrubbed is announced");
        assert!(
            notice.contains("listed your server keys in clear; it has been cleaned"),
            "{notice}"
        );
        assert!(notice.contains("change the uuid on the server"), "{notice}");
        assert!(last_used_scrub_notice(0).is_none(), "nothing is said when nothing happened");
        // and the Arabic the table carries is the same two sentences, not a
        // placeholder: a key that is missing translates to nothing
        crate::lang::set(crate::lang::Lang::Arabic);
        let arabic = last_used_scrub_notice(1).expect("announced in Arabic too");
        assert!(arabic.chars().count() > 40, "{arabic}");
        assert_ne!(arabic, notice, "the Arabic is a translation, not the English again");
        crate::lang::set(was);
        loaded.save(&path).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(!after.contains("hunter2"), "the saved file holds no password");
        assert!(!after.contains("1111-2222"), "and no uuid");
        // the shape rule itself: a key that parses as a server key never passes
        let v: serde_json::Value = serde_json::from_str(&after).unwrap();
        let map = v.get("last_used").and_then(|m| m.as_object()).unwrap();
        for k in map.keys() {
            assert!(!k.contains('|'), "a saved key is never a server key: {k}");
            assert!(is_entry_key(k), "a saved key is this build's own form: {k}");
        }
    }

    /// The map is pruned on load to the servers that are still there: nothing
    /// has ever removed an entry, so it grew for the life of the install.
    #[test]
    fn an_entry_for_a_server_that_is_gone_is_pruned() {
        let mut st = AppState::default();
        let mut keep = Server {
            name: "A".into(),
            protocol: "vless".into(),
            address: "a.example.com".into(),
            port: 443,
            uuid: "u-keep".into(),
            ..Default::default()
        };
        keep.uuid = "keep-uuid".into();
        st.servers.push(keep.clone());
        st.note_connected(&keep.key(), 100);
        st.note_connected("vless|gone.example.com|443|gone-uuid|pw||", 200);
        // the one for a server still in the list is stored the new way, so it
        // survives; the other was never a stored server's key
        assert_eq!(st.last_used.len(), 2);
        st.scrub_last_used();
        assert_eq!(st.last_used_at(&keep.key()), Some(100));
        assert_eq!(st.last_used.len(), 1, "only the live server's entry stays");
        // and a prune is not a leak: it counts towards the save, and never
        // towards the sentence the window shows
        assert!(st.last_used_scrubbed > 0, "the file still has to be written again");
        assert_eq!(st.last_used_raw, 0, "a pruned entry is not a raw key");
    }

    /// "Last used" is a date per server, replaced on each connect and kept
    /// beside the list so a subscription refresh cannot take it with it.
    #[test]
    fn a_connect_is_remembered_per_server_and_replaced_each_time() {
        let a = Server {
            name: "A".into(),
            protocol: "vless".into(),
            address: "a.example.com".into(),
            port: 443,
            uuid: "uuid-a".into(),
            ..Default::default()
        };
        let b = Server {
            name: "B".into(),
            protocol: "vmess".into(),
            address: "b.example.com".into(),
            port: 8443,
            uuid: "uuid-b".into(),
            ..Default::default()
        };
        let mut st = AppState::default();
        st.servers.push(a.clone());
        st.servers.push(b.clone());
        assert_eq!(st.last_used_at(&a.key()), None, "never used is not a date");
        st.note_connected(&a.key(), 100);
        st.note_connected(&b.key(), 200);
        assert_eq!(st.last_used_at(&a.key()), Some(100));
        st.note_connected(&a.key(), 300);
        assert_eq!(
            st.last_used_at(&a.key()),
            Some(300),
            "the latest use replaces the one before"
        );
        assert_eq!(st.last_used.len(), 2, "one entry per server, not a history");
        st.note_connected("", 400);
        st.note_connected("nothing", 0);
        assert_eq!(st.last_used.len(), 2, "a missing key or a missing clock records nothing");
        // and it survives the state file: written, then loaded the way the app
        // loads it (the map is read off the disk by the load, which is what
        // counts what it drops)
        let path = tmp("last-used-round-trip");
        st.save(&path).unwrap();
        let back = AppState::load(&path);
        assert_eq!(back.last_used_at(&a.key()), Some(300));
        assert_eq!(back.last_used_at(&b.key()), Some(200));
        assert_eq!(back.last_used_scrubbed, 0, "a file this build wrote drops nothing");
        // a file written before this existed reads as no dates at all
        let mut old: AppState = serde_json::from_str("{}").unwrap();
        old.adopt_raw_last_used();
        assert!(old.last_used.is_empty());
    }

    use super::*;

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("v2rayrust-test-{name}-{}.json", std::process::id()))
    }

    /// A state file written before these switches existed must load with both
    /// off: nothing may start with Windows because a new build read an old
    /// file.
    #[test]
    fn an_old_state_file_leaves_both_startup_switches_off() {
        let p = tmp("old-state");
        fs::write(
            &p,
            r#"{"servers":[],"selected":null,"mode":"vpn","socks_port":1080}"#,
        )
        .expect("written");
        let back = AppState::load(&p);
        assert!(!back.start_with_windows);
        assert!(!back.connect_on_launch);
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn the_startup_switches_survive_a_round_trip() {
        let p = tmp("startup-switches");
        let st = AppState { start_with_windows: true, connect_on_launch: true, ..Default::default() };
        st.save(&p).expect("saved");
        let back = AppState::load(&p);
        assert!(back.start_with_windows);
        assert!(back.connect_on_launch);
        let _ = fs::remove_file(&p);
    }

    /// The backup is the file an older build could read, so it is taken once
    /// and never replaced by a newer copy.
    #[test]
    fn the_backup_is_taken_once_and_never_overwritten() {
        let p = tmp("backup-live");
        let bak = backup_path(&p);
        let _ = fs::remove_file(&p);
        let _ = fs::remove_file(&bak);
        // nothing to copy is not an error
        assert_eq!(backup_once(&p).expect("ok"), None);
        fs::write(&p, "{\"servers\":[]}").expect("written");
        let made = backup_once(&p).expect("ok").expect("a copy was taken");
        assert_eq!(made, bak);
        assert_eq!(fs::read_to_string(&bak).expect("read"), "{\"servers\":[]}");
        // the file moves on, the backup does not
        fs::write(&p, "{\"servers\":[1,2,3]}").expect("written");
        assert_eq!(backup_once(&p).expect("ok"), None);
        assert_eq!(fs::read_to_string(&bak).expect("read"), "{\"servers\":[]}");
        let _ = fs::remove_file(&p);
        let _ = fs::remove_file(&bak);
    }

    /// A file that gives back fewer servers than it holds must say so, and the
    /// app must not write over it.
    #[test]
    fn a_file_that_gives_back_less_than_it_holds_is_reported() {
        let p = tmp("short-read");
        // two records, one of which no build can parse: the array still says 2
        fs::write(
            &p,
            r#"{"servers":[{"name":"good","address":"1.1.1.1","port":443,"protocol":"vless"},{"name":"broken","port":"not-a-number"}]}"#,
        )
        .expect("written");
        let (st, warning) = load_checked(&p);
        let w = warning.expect("a short read must be reported");
        assert!(w.starts_with("warning:"), "{w}");
        assert!(w.contains("could be read"), "{w}");
        assert!(w.contains("will not write over it"), "{w}");
        assert!(w.contains(&backup_path(&p).display().to_string()), "the backup is named: {w}");
        assert!(st.servers.len() < 2);
        let _ = fs::remove_file(&p);
    }

    /// A server that parses but cannot be built is the same kind of loss: it
    /// would be dropped at the next save, so it is reported instead.
    #[test]
    fn a_server_that_cannot_be_built_is_reported() {
        let p = tmp("unbuildable");
        fs::write(
            &p,
            r#"{"servers":[{"name":"odd","address":"1.1.1.1","port":443,"protocol":"carrier-pigeon"}]}"#,
        )
        .expect("written");
        let (_, warning) = load_checked(&p);
        let w = warning.expect("an unbuildable server must be reported");
        assert!(w.contains("cannot be built"), "{w}");
        assert!(w.contains("odd"), "the server is named: {w}");
        let _ = fs::remove_file(&p);
    }

    /// A healthy file says nothing at all: the guard must be silent when there
    /// is nothing wrong, or it becomes noise.
    #[test]
    fn a_healthy_file_is_read_without_a_word() {
        let p = tmp("healthy");
        fs::write(
            &p,
            r#"{"servers":[{"name":"good","address":"1.1.1.1","port":443,"protocol":"vless","uuid":"11111111-2222-3333-4444-555555555555","security":"tls"}]}"#,
        )
        .expect("written");
        let (st, warning) = load_checked(&p);
        assert_eq!(warning, None);
        assert_eq!(st.servers.len(), 1);
        let _ = fs::remove_file(&p);
    }

    /// The migration item 9 asks for: upgrade, never drop, and only once.
    #[test]
    fn a_rule_stored_before_the_fix_is_upgraded_and_never_dropped() {
        let p = tmp("old-rules");
        fs::write(
            &p,
            r#"{"servers":[],"selected":0,"split":[
                 {"exe":"chrome","mode":"direct"},
                 {"exe":"vlc.exe","mode":"block"},
                 {"exe":"C:\\apps\\steam.exe","mode":"direct"},
                 {"exe":"Other","mode":"direct"}]}"#,
        )
        .expect("written");
        let st = AppState::load(&p);
        let exes: Vec<&str> = st.split.iter().map(|r| r.exe.as_str()).collect();
        assert_eq!(exes, vec!["chrome.exe", "vlc.exe", "steam.exe", "Other.exe"]);
        assert_eq!(st.rules_upgraded, 3, "three of the four changed");
        // every one of them now reaches the config, including the residual row:
        // a rule that never matches is the safe direction
        for r in &st.split {
            assert_eq!(
                crate::vpn::split_route_rules(std::slice::from_ref(r)).len(),
                1,
                "{} was dropped",
                r.exe
            );
        }
        // and the upgraded file says so on the second read: nothing left to do
        st.save(&p).expect("saved");
        let back = AppState::load(&p);
        assert_eq!(back.rules_upgraded, 0, "the upgrade must happen once");
        let _ = fs::remove_file(&p);
    }

    /// Item 6: a short read must not freeze every setting, and it must not
    /// write over the servers it could not read either.
    #[test]
    fn a_short_read_keeps_the_servers_on_disk_but_saves_everything_else() {
        let p = tmp("narrowed");
        // the file cannot be parsed at all: the array still holds two records
        fs::write(
            &p,
            r#"{"servers":[{"name":"good","address":"1.1.1.1","port":443,"protocol":"vless"},{"name":"broken","port":"nope"}],"socks_port":1080}"#,
        )
        .expect("written");
        let (mut st, warning) = load_checked(&p);
        assert!(warning.is_some(), "the short read is still reported");
        assert!(
            st.bad_servers.contains(&"broken".to_string()),
            "{:?}",
            st.bad_servers
        );
        // a setting the user changes must persist
        st.socks_port = 2080;
        save_keeping_servers(&st, &p).expect("saved");
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&p).expect("read")).expect("json");
        assert_eq!(raw["socks_port"], 2080, "the setting was not kept");
        assert_eq!(
            raw["servers"].as_array().map(|a| a.len()),
            Some(2),
            "the servers on disk must be untouched"
        );
        let _ = fs::remove_file(&p);
    }

    /// The other half: a server that parses but cannot be built is named, and
    /// removing it lets the whole file save again.
    #[test]
    fn an_unbuildable_server_is_named_and_removing_it_releases_the_freeze() {
        let p = tmp("unbuildable-remove");
        fs::write(
            &p,
            r#"{"servers":[{"name":"good","address":"1.1.1.1","port":443,"protocol":"vless","uuid":"11111111-2222-3333-4444-555555555555","security":"tls"},{"name":"odd","address":"2.2.2.2","port":443,"protocol":"carrier-pigeon"}],"socks_port":1080}"#,
        )
        .expect("written");
        let (mut st, warning) = load_checked(&p);
        assert!(warning.is_some());
        assert_eq!(st.bad_servers, vec!["odd".to_string()]);
        assert_eq!(st.servers.len(), 2, "both records loaded");
        // the user removes the one that cannot be built, then everything saves
        st.servers.retain(|s| s.name != "odd");
        st.socks_port = 2080;
        st.save(&p).expect("saved");
        let back = AppState::load(&p);
        assert_eq!(back.servers.len(), 1);
        assert_eq!(back.servers[0].name, "good");
        assert_eq!(back.socks_port, 2080);
        assert_eq!(load_checked(&p).1, None, "nothing left to report");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn settings_and_window_position_survive_a_round_trip() {
        let p = tmp("state");
        let mut st = AppState { socks_port: 2080, mode: "proxy".into(), ..Default::default() };
        st.window = Some(WinRect {
            x: -1200.0,
            y: 40.0,
            w: 900.0,
            h: 600.0,
            maximized: true,
        });
        st.save(&p).expect("saved");
        let back = AppState::load(&p);
        assert_eq!(back.socks_port, 2080);
        assert_eq!(back.mode, "proxy");
        assert_eq!(back.window, st.window);
        // a negative x is a monitor to the left of the main one, not a mistake
        assert_eq!(back.window.map(|w| w.x), Some(-1200.0));
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn a_damaged_file_falls_back_and_is_kept() {
        let p = tmp("broken");
        fs::write(&p, b"{ not json at all").expect("written");
        let st = AppState::load(&p);
        assert_eq!(st.socks_port, 10808, "defaults are used");
        assert!(st.window.is_none());
        let kept = p.with_extension("json.bad");
        assert!(kept.is_file(), "the damaged file is kept for recovery");
        let _ = fs::remove_file(&p);
        let _ = fs::remove_file(&kept);
    }

    #[test]
    fn a_saved_double_encoded_path_is_repaired_on_load() {
        let p = tmp("pathfix");
        fs::write(
            &p,
            br#"{"servers":[{"protocol":"vless","address":"a.example","port":8443,"network":"ws","security":"tls","path":"%2fpanel"}],"selected":0}"#,
        )
        .expect("written");
        let st = AppState::load(&p);
        assert_eq!(st.servers[0].path, "/panel");
        // and a path that was already right is left alone
        fs::write(
            &p,
            br#"{"servers":[{"protocol":"vless","address":"a.example","port":443,"network":"ws","path":"/wsnode"}],"selected":0}"#,
        )
        .expect("written");
        assert_eq!(AppState::load(&p).servers[0].path, "/wsnode");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn a_saved_port_is_taken_back_from_the_link_it_came_from() {
        let p = tmp("portfix");
        // an older import read the port as "8443/" and fell back to 443
        fs::write(
            &p,
            br#"{"servers":[{"protocol":"vless","address":"a.example","port":443,"network":"ws","security":"tls","path":"%2fws","raw":"vless://id@a.example:8443/?security=tls&type=ws&path=%252fws"}],"selected":0}"#,
        )
        .expect("written");
        let st = AppState::load(&p);
        assert_eq!(st.servers[0].port, 8443);
        assert_eq!(st.servers[0].path, "/ws");
        // an edited record has no link left, so its port is never overridden
        fs::write(
            &p,
            br#"{"servers":[{"protocol":"vless","address":"a.example","port":443,"network":"ws","security":"tls","raw":""}],"selected":0}"#,
        )
        .expect("written");
        assert_eq!(AppState::load(&p).servers[0].port, 443);
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn an_older_file_without_the_new_fields_still_loads() {
        let p = tmp("old");
        fs::write(&p, br#"{"servers":[],"selected":0,"socks_port":1080,"http_port":1081}"#)
            .expect("written");
        let st = AppState::load(&p);
        assert_eq!(st.socks_port, 1080);
        assert!(st.window.is_none());
        let _ = fs::remove_file(&p);
    }
}

#[cfg(test)]
mod skip_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("v2rayrust-skip-{name}-{}.json", std::process::id()))
    }

    /// A file written before the skip count existed loads, and its subscriptions
    /// carry no count: the card must show nothing rather than a zero it cannot
    /// stand behind.
    #[test]
    fn an_old_file_loads_with_no_skip_count() {
        let p = tmp("old");
        std::fs::write(
            &p,
            r#"{"subs":[{"id":"a","url":"https://example.com/sub","name":"Warsaw-Panel"}],"servers":[]}"#,
        )
        .expect("write");
        let st = AppState::load(&p);
        assert_eq!(st.subs.len(), 1);
        assert_eq!(st.subs[0].skipped, 0);
        assert!(st.subs[0].skip_reasons.is_empty());
        let _ = std::fs::remove_file(&p);
    }

    /// The copy is taken once, before the first write that carries the field,
    /// and never overwritten afterwards.
    #[test]
    fn the_backup_is_taken_once_before_the_first_write_that_carries_the_count() {
        let p = tmp("backup");
        std::fs::write(
            &p,
            r#"{"subs":[{"id":"a","url":"https://example.com/sub","name":"Warsaw-Panel"}],"servers":[]}"#,
        )
        .expect("write");
        let bak = skips_backup_path(&p);
        let _ = std::fs::remove_file(&bak);
        let first = backup_before_skips(&p).expect("ok");
        // the file it would copy holds a subscription address in clear, so the
        // copy is written only on a build that can seal it; a build that cannot
        // keeps no copy rather than a readable address
        if crate::secret::can_seal() {
            assert!(first.is_some(), "the first write copies the file as it was");
            assert!(bak.exists());
        } else {
            assert!(first.is_none(), "a copy that cannot be sealed is not written");
            assert!(!bak.exists());
        }
        let second = backup_before_skips(&p).expect("ok");
        assert!(second.is_none(), "and only once");
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bak);
    }

    /// A file that already carries the count is not backed up: there is nothing
    /// older to go back to.
    #[test]
    fn a_file_that_already_has_the_count_is_not_copied_again() {
        let p = tmp("has");
        std::fs::write(
            &p,
            r#"{"subs":[{"id":"a","url":"u","name":"n","skipped":3,"skip_reasons":["3 skipped: unsupported"]}],"servers":[]}"#,
        )
        .expect("write");
        let bak = skips_backup_path(&p);
        let _ = std::fs::remove_file(&bak);
        assert!(backup_before_skips(&p).expect("ok").is_none());
        let _ = std::fs::remove_file(&p);
    }
}

#[cfg(test)]
mod seal_tests {
    use super::*;

    fn state_with_secrets() -> AppState {
        let mut st = AppState::default();
        let mut s = crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&security=tls#t",
        )
        .expect("a server");
        s.raw = "vless://11111111-2222-3333-4444-555555555555@example.com:443#t".to_string();
        st.servers.push(s);
        st.subs.push(Subscription {
            url: "https://example.com/sub?token=secret".to_string(),
            ..Default::default()
        });
        st
    }

    /// The finding this closes: the original share link and the subscription
    /// address were written in clear while the two fields above them were
    /// sealed. Every one of them now goes through the same sealing.
    #[test]
    fn the_share_link_and_the_subscription_address_are_sealed_too() {
        let mut st = state_with_secrets();
        let raw = st.servers[0].raw.clone();
        let url = st.subs[0].url.clone();
        seal_servers(&mut st);
        // A seal is not one string per value: DPAPI mixes fresh bytes into
        // every call, so two seals of the same secret differ and both unseal to
        // it. Comparing seal(v) with seal(v) passed here because this build's
        // seal is a plain encoding, and failed the first time the suite ran on
        // Windows. What the file must show is a marked value with the secret not
        // readable in it.
        for (what, stored, plain) in [
            ("the share link", &st.servers[0].raw, &raw),
            ("the subscription address", &st.subs[0].url, &url),
        ] {
            assert!(
                crate::secret::is_sealed(stored),
                "{what} is not marked as sealed: {stored}"
            );
            assert!(
                !stored.contains(plain.as_str()),
                "{what} is readable in the stored value: {stored}"
            );
        }
        // and back
        unseal_servers(&mut st);
        assert_eq!(st.servers[0].raw, raw);
        assert_eq!(st.subs[0].url, url);
    }

    #[test]
    fn an_empty_field_stays_empty() {
        let mut st = AppState::default();
        st.subs.push(Subscription::default());
        seal_servers(&mut st);
        assert!(st.subs[0].url.is_empty(), "an empty address does not become a blob");
    }

    #[test]
    fn a_file_holding_a_clear_secret_says_so() {
        assert!(has_clear_secret(r#"{"servers":[{"uuid":"x","raw":"vless://u@h:1"}]}"#));
        assert!(has_clear_secret(r#"{"subs":[{"url":"https://example.com/sub"}]}"#));
        // a file that cannot be read is not proof that it is clean
        assert!(has_clear_secret("not json"));
        assert!(!has_clear_secret(r#"{"servers":[{"uuid":"","raw":""}],"subs":[]}"#));
    }

    /// The pre-sealing copy is a plaintext copy of every credential, and it is
    /// only there for a sealed value that cannot be read back. While the file
    /// still holds something in clear, the copy stays.
    #[test]
    fn the_plaintext_copy_is_not_dropped_while_the_file_still_holds_a_secret() {
        let dir = std::env::temp_dir().join(format!("v2r-seal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("servers.json");
        fs::write(&path, r#"{"servers":[{"uuid":"clear-uuid"}]}"#).unwrap();
        let bak = seal_backup_path(&path);
        fs::write(&bak, r#"{"servers":[{"uuid":"clear-uuid"}]}"#).unwrap();
        assert!(!drop_seal_backup_after_save(&path), "it must not be dropped");
        assert!(bak.exists(), "the copy is still the only way back");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "v2r-save-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The window drag and the traffic page both save, and most of those saves
    /// have nothing to say. A save that would write the same file again must not
    /// write it - the marker below is what a write would destroy.
    #[test]
    fn a_save_with_nothing_new_does_not_write_again() {
        let dir = tmpdir("skip");
        let path = dir.join("state.json");
        let st = AppState::default();
        st.save(&path).unwrap();
        std::fs::write(&path, "{\"marker\":1}").unwrap();
        st.save(&path).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"marker\":1}",
            "an unchanged state overwrote the file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A save of the same state to a different file in between must not defeat
    /// the skip. One remembered entry in total did, which is how this failed on
    /// a runner - the lib tests run in parallel and one of them saves to its own
    /// temp file - while passing three times in a row here.
    #[test]
    fn a_save_to_another_file_does_not_defeat_the_skip() {
        let a = tmpdir("interleave-a");
        let b = tmpdir("interleave-b");
        let (pa, pb) = (a.join("state.json"), b.join("state.json"));
        let st = AppState::default();
        st.save(&pa).unwrap();
        std::fs::write(&pa, "{\"marker\":1}").unwrap();
        // the same state, to a different path, between the two saves of `pa`
        st.save(&pb).unwrap();
        st.save(&pa).unwrap();
        assert_eq!(
            std::fs::read_to_string(&pa).unwrap(),
            "{\"marker\":1}",
            "an unchanged state overwrote the file after another path was saved"
        );
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    /// And a change is still written, and written as JSON that reads back.
    #[test]
    fn a_changed_state_is_written_and_reads_back() {
        let dir = tmpdir("write");
        let path = dir.join("state.json");
        let st = AppState::default();
        st.save(&path).unwrap();
        let mut changed = st.clone();
        changed.theme = "light".to_string();
        changed.save(&path).unwrap();
        let txt = std::fs::read_to_string(&path).unwrap();
        assert!(txt.contains("light"), "the change is not in the file: {txt}");
        assert!(!txt.contains('\n'), "the file is written compact: {txt}");
        let back = AppState::load(&path);
        assert_eq!(back.theme, "light");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the two paths cost, with 100 servers: an unchanged save against a
    /// real one. Nothing here can fail on a slow machine; it prints the numbers.
    #[test]
    fn an_unchanged_save_costs_a_fraction_of_a_real_one() {
        use std::time::Instant;
        let dir = tmpdir("cost");
        let path = dir.join("state.json");
        let mut st = AppState::default();
        for i in 0..100 {
            let s = crate::link::Server { name: format!("Server-{i}"), address: format!("s{i}.example.com"), port: 443, uuid: format!("00000000-0000-0000-0000-{:012}", i), password: format!("secret-{i}"), ..Default::default() };
            st.servers.push(s);
        }
        st.save(&path).unwrap();
        let n = 200;
        let t = Instant::now();
        for _ in 0..n {
            st.save(&path).unwrap();
        }
        let unchanged = t.elapsed();
        let t = Instant::now();
        for i in 0..n {
            st.socks_port = 1080 + (i as u16 % 7);
            st.save(&path).unwrap();
        }
        let changed = t.elapsed();
        // what the indentation alone cost, on the same state
        let mut sealed = st.clone();
        seal_servers(&mut sealed);
        let t = Instant::now();
        for _ in 0..n {
            std::hint::black_box(serde_json::to_string(&sealed).unwrap());
        }
        let compact = t.elapsed();
        let t = Instant::now();
        for _ in 0..n {
            std::hint::black_box(serde_json::to_string_pretty(&sealed).unwrap());
        }
        let pretty = t.elapsed();
        println!(
            "100 servers, one save: unchanged {:.0} us, written {:.0} us; json compact {:.0} us, pretty {:.0} us, {} bytes against {}",
            unchanged.as_secs_f64() * 1e6 / n as f64,
            changed.as_secs_f64() * 1e6 / n as f64,
            compact.as_secs_f64() * 1e6 / n as f64,
            pretty.as_secs_f64() * 1e6 / n as f64,
            serde_json::to_string(&sealed).unwrap().len(),
            serde_json::to_string_pretty(&sealed).unwrap().len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The per-server record an older build wrote reads as the one confirmation,
    /// and a fresh file reads as unconfirmed.
    #[test]
    fn an_old_per_server_record_reads_as_confirmed() {
        let mut st = super::AppState::default();
        assert!(!st.insecure_confirmed, "a fresh file has not answered anything");
        st.insecure_ok = vec!["key-of-one-server".to_string()];
        super::confirm_from_legacy(&mut st);
        assert!(
            st.insecure_confirmed,
            "a person who answered the per-server dialog answered the same question"
        );
        let mut fresh = super::AppState::default();
        super::confirm_from_legacy(&mut fresh);
        assert!(!fresh.insecure_confirmed, "nothing recorded, nothing confirmed");
    }
    /// The fingerprint is the digest of the same bytes, computed as they stream
    /// past instead of after building the string. If the two ever disagreed the
    /// save would either never skip - writing megabytes on every drag - or skip
    /// a change, which is the one thing a save must not do.
    #[test]
    fn the_streamed_fingerprint_is_the_digest_of_the_same_bytes() {
        let mut st = AppState::default();
        st.servers.push(crate::link::Server {
            name: "A".into(),
            address: "a.example".into(),
            port: 443,
            protocol: "vless".into(),
            ..Default::default()
        });
        st.socks_port = 10808;
        let txt = serde_json::to_string(&st).expect("a state that serialises");
        assert_eq!(
            state_fingerprint(&st),
            crate::cfgfile::Digest::of(txt.as_bytes()).hash,
            "the streamed hash is not the hash of the JSON"
        );
        // a change anywhere is a change
        let before = state_fingerprint(&st);
        st.socks_port = 10809;
        assert_ne!(before, state_fingerprint(&st), "a changed setting kept the fingerprint");
        let same = st.clone();
        assert_eq!(state_fingerprint(&st), state_fingerprint(&same), "an unchanged state moved");
    }

    /// The last-used column is keyed by the hash of the server's key, and the
    /// list now hashes the fields instead of formatting them first. If the two
    /// ever disagreed the column would empty itself silently: every lookup
    /// would miss and nothing would look broken.
    #[test]
    fn the_server_hash_is_the_hash_of_the_key_it_replaces() {
        let mut srv = crate::link::Server {
            name: "A".into(),
            protocol: "vless".into(),
            address: "a.example".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            password: "pw".into(),
            network: "ws".into(),
            path: "/p".into(),
            security: "reality".into(),
            sni: "s.example".into(),
            host: "h.example".into(),
            pbk: "pbk".into(),
            sid: "sid".into(),
            flow: "xtls-rprx-vision".into(),
            alpn: "h2".into(),
            fingerprint: "chrome".into(),
            ed: 2048,
            mux: true,
            fragment: false,
            ..Default::default()
        };
        assert_eq!(
            srv.key_hash(),
            entry_key(&srv.key()),
            "the hashed fields are not the key's bytes"
        );
        // one field changed is a different server
        srv.port = 8443;
        assert_eq!(srv.key_hash(), entry_key(&srv.key()), "after a port change");
        srv.mux = false;
        assert_eq!(srv.key_hash(), entry_key(&srv.key()), "after a mux change");
        srv.fragment = true;
        assert_eq!(srv.key_hash(), entry_key(&srv.key()), "after a fragment change");
        srv.ed = 1024;
        assert_eq!(srv.key_hash(), entry_key(&srv.key()), "after an ed change");
    }

}


