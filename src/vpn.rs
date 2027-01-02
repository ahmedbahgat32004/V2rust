//! Full-tunnel ("VPN") mode.
//!
//! Xray cannot take over a Windows network by itself: it has no TUN inbound.
//! So in VPN mode the app runs a second, bundled core (sing-box) whose only job
//! is the tunnel adapter and the routes, with the v2ray server translated into
//! one of its outbounds. sing-box is used here rather than hand-written route
//! code because it creates the adapter, installs the routes, excludes its own
//! server address and restores everything on a clean exit, which is exactly the
//! part that is dangerous to get wrong.

use crate::link::Server;
use serde_json::{json, Value};
use std::net::ToSocketAddrs;

/// Which of the two ways this app can carry traffic. It lives here because the
/// config builder and the support check are the two places that decide what a
/// mode can do, and they must decide it the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Proxy,
    Vpn,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Vpn => "VPN",
            Mode::Proxy => "Proxy",
        }
    }
}

/// The transports the bundled core can carry in either mode.
const SUPPORTED_TRANSPORTS: [&str; 6] = ["tcp", "ws", "grpc", "h2", "http", "httpupgrade"];

/// The sentence a person reads, in the language the window is in.
///
/// Every failure this module reports is one he sees when a connection does not
/// work - a server this core cannot carry, an address in the link that is not a
/// name, a name that does not answer - so each one goes through the table rather
/// than reaching him in English at the moment something is wrong.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

/// Can this server actually be connected in this mode?
///
/// One authority for the answer, used by the editor, by the import path and by
/// `connect()`, so a server the editor accepted is never refused later with a
/// different sentence. `Server::validate` stays what it was: the fields this
/// protocol needs, and nothing about the core.
/// The servers out of an import that can actually connect, and why the rest
/// could not.
///
/// A share link is checked where it is parsed, but a config file and a Clash
/// list are not: both read `password` with an empty default, so a trojan
/// outbound written without one became a server with no secret. It sat in the
/// list looking finished and failed at the next connection attempt, which is
/// the moment the user can no longer fix it. Every entry path - pasted links,
/// subscriptions, config files, Clash lists - comes through here, so the
/// question "does this server have what its protocol needs" is asked once, in
/// one place, before anything is kept.
///
/// The order matters: the secret first, because "trojan needs a password" is
/// more use to a reader than a sentence about its transport.
pub fn usable(list: Vec<Server>, mode: Mode) -> (Vec<Server>, Vec<String>) {
    let mut kept = Vec::with_capacity(list.len());
    let mut refused: Vec<String> = Vec::new();
    for srv in list {
        let reason = srv
            .validate()
            .err()
            .or_else(|| check_supported(&srv, mode).err());
        match reason {
            Some(e) => {
                if !refused.contains(&e) {
                    refused.push(e);
                }
            }
            None => kept.push(srv),
        }
    }
    (kept, refused)
}

pub fn check_supported(srv: &Server, mode: Mode) -> Result<(), String> {
    let net = srv.network.trim();
    let net = if net.is_empty() { "tcp" } else { net };
    if !SUPPORTED_TRANSPORTS.contains(&net) {
        // One sentence per mode rather than one sentence with a clause dropped
        // into its hole: a hole is filled before the line is shaped, so an
        // Arabic clause inside an Arabic sentence would be shaped twice and
        // read in the wrong order.
        let template = match mode {
            Mode::Vpn => "this server uses {}, which the bundled sing-box core does not implement. VPN mode cannot carry it either. Use another server, or one of the transports it does carry: tcp, ws, grpc, h2.",
            Mode::Proxy => "this server uses {}, which the bundled sing-box core does not implement. Proxy mode cannot carry it either. Use another server, or one of the transports it does carry: tcp, ws, grpc, h2.",
        };
        return Err(sayf(template, &[&net]));
    }
    // A shadowsocks outbound in sing-box has no TLS settings and no transport
    // of its own: neither field is part of the outbound, so a config that
    // carries one is refused outright ("outbounds[0].tls: json: unknown field
    // \"tls\""). A shadowsocks server gets both from a SIP003 plugin, which the
    // core implements itself - v2ray-plugin puts the stream inside a WebSocket
    // and carries TLS, host and path in its own options string.
    //
    // So a TLS field with no plugin is refused here, before a config is built,
    // and the sentence names the plugin route instead of saying the combination
    // does not exist, because it does.
    let security = srv.security.trim().to_ascii_lowercase();
    if srv.protocol == "shadowsocks" {
        let plugin = srv.plugin.trim();
        if plugin.is_empty() {
            if security == "tls" || security == "reality" {
                return Err(sayf(
                    "a shadowsocks server cannot carry {} by itself: the bundled core's shadowsocks outbound has no TLS settings, so the TLS layer has to come from a plugin. A server that asks for TLS is carried by v2ray-plugin - add plugin=v2ray-plugin;tls;host=NAME;path=/PATH to the link - or use a vless, vmess or trojan server.",
                    &[&security],
                ));
            }
        } else {
            // The two plugins the core has are built in, so a name it does not
            // know is a config it refuses at startup with "plugin not found",
            // which names neither of them. Asked here instead, where the answer
            // can be acted on.
            let name = plugin.to_ascii_lowercase();
            if !matches!(name.as_str(), "v2ray-plugin" | "obfs-local") {
                return Err(sayf(
                    "this server asks for the plugin \"{}\", and the bundled core carries two: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. Change the plugin in the link, or use a server that needs neither.",
                    &[&plugin],
                ));
            }
            // QUIC is the one plugin mode this build cannot carry: the v2ray
            // QUIC transport is registered only in the core's QUIC part, and
            // this build leaves that part out to keep the download small.
            let quic = crate::link::plugin_option(&srv.plugin_opts, "mode")
                .map(|m| m.eq_ignore_ascii_case("quic"))
                .unwrap_or(false);
            if name == "v2ray-plugin" && quic {
                return Err(say(
                    "this server's v2ray-plugin asks for mode=quic, which needs the QUIC part of the core, and this build leaves it out. Use mode=websocket - it is what the plugin does when no mode is named.",
                ));
            }
        }
    }
    // Trojan is TLS by definition, and a trojan outbound without a TLS block is
    // one the server can only drop: sing-box would dial plaintext trojan at the
    // server's TLS port. Refused here, with the fix in the sentence, rather than
    // written and run.
    // tls and reality both put a TLS session on the wire; "none" and an empty
    // field put plaintext trojan there, which no server accepts.
    if crate::link::tls_implied(&srv.protocol) && (security.is_empty() || security == "none") {
        return Err(say(
            "a trojan server needs TLS: the connection is a TLS session with the password hashed inside it, so a trojan server saved without TLS cannot be accepted by any server. Open the server and set TLS to tls.",
        ));
    }
    if srv.mux && !matches!(srv.protocol.as_str(), "vless" | "vmess" | "trojan" | "shadowsocks") {
        return Err(sayf(
            "multiplexing is not available for {} servers. Turn it off for this server.",
            &[&srv.protocol],
        ));
    }
    Ok(())
}

/// The key the "this config already passed the core's check" cache is filed
/// under. Every input that changes the config the core is given is in it, and
/// the server's own fields come from `Server::key`, so an edit to any field
/// that changes the connection is a cache miss and the new config is checked.
// One argument per input that changes the config, deliberately: a struct here
// would be one more place to forget to add a field when a new option is added,
// and a forgotten field means a stale "this config already passed" answer.
#[allow(clippy::too_many_arguments)]
pub fn config_check_key(
    srv: &Server,
    ipv6: bool,
    allow_quic: bool,
    allow_insecure: bool,
    detailed_log: bool,
    socks_port: u16,
    http_port: u16,
    dns: &str,
    vpn_mode: bool,
) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        srv.key(),
        ipv6,
        allow_quic,
        allow_insecure,
        detailed_log,
        socks_port,
        http_port,
        dns,
        vpn_mode
    )
}

/// What the user chose about routing, handed to the config builder. The default
/// is exactly the config this app built before any of these existed: the local
/// network direct, no split list, no rule set.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteOpts {
    pub split: Vec<crate::store::SplitRule>,
    pub bypass_lan: bool,
    /// the rule-set address, already accepted by `valid_ads_url`
    pub ads: Option<String>,
    /// which way the core carries packets through the tunnel adapter
    pub stack: TunStack,
    /// seconds the core waits for a server that does not answer. 0 is the
    /// core's own 5, and writes nothing into the config.
    pub dial_timeout_secs: u8,
    /// the adapter the outbound dial is bound to, by the name Windows gives it.
    /// Empty writes no key, which is the safe answer: a name the core cannot
    /// resolve fails every dial, and no name fails the way today does.
    pub bind_interface: String,
    /// Let Cloudflare's WARP client reach its own edge while the tunnel is up.
    /// Off by default, and it only ever names Cloudflare's WARP ranges.
    pub allow_warp: bool,
}

/// How sing-box moves packets between the tunnel adapter and its own network
/// stack. There is one answer now: gvisor, the userspace stack.
///
/// `system` and `mixed` were offered in 1.142 and 1.143 and are gone. On the
/// user's machine both of them accepted the tunnel, resolved DNS and carried
/// UDP, and never carried a single TCP connection: under the system stack the
/// core forwards each TCP packet to Windows' own stack and the OS then connects
/// to a listener the core holds on the tun address, and in his sessions no
/// connection ever reached that listener - the core's log has no inbound TCP
/// line at all for those runs, while the same log for a gvisor session has one
/// per connection. A choice that silently kills the connection is worse than no
/// choice, so the switch is not there any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunStack {
    Gvisor,
}

impl TunStack {
    /// The word the core's config takes.
    pub fn key(self) -> &'static str {
        "gvisor"
    }

    /// The stored word back. Every stored value is gvisor: the two that are no
    /// longer offered map to it rather than leaving a value the window cannot
    /// show, and anything unknown is the default for the same reason. Kept
    /// because the state file still holds a word and something has to say what
    /// it means; the config writer does not need to ask any more.
    pub fn from_stored(_s: &str) -> TunStack {
        TunStack::Gvisor
    }
}

impl Default for RouteOpts {
    fn default() -> Self {
        Self::current()
    }
}

impl RouteOpts {
    /// Today's behaviour, spelled out: the local network goes direct.
    pub fn current() -> RouteOpts {
        RouteOpts {
            split: Vec::new(),
            bypass_lan: true,
            ads: None,
            stack: TunStack::Gvisor,
            dial_timeout_secs: 0,
            bind_interface: String::new(),
            allow_warp: false,
        }
    }
}

/// A program name as the core may be given it. Anything that is not a plain
/// `name.exe` is refused, so a stray path, wildcard or empty line can never
/// become a rule: a rule that is not there leaves the traffic in the tunnel,
/// which is the safe direction.
pub fn clean_process_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty() || name.len() > 100 {
        return None;
    }
    if name.contains('/') || name.contains('\\') || name.contains('*') || name.contains('?') {
        return None;
    }
    if !name.to_ascii_lowercase().ends_with(".exe") || name.len() <= 4 || name.starts_with('.') {
        return None;
    }
    if name.chars().any(|c| c.is_control() || c == '"' || c == '\'') {
        return None;
    }
    Some(name.to_string())
}

/// The executable a split rule has to carry, from a row of the Apps page: the
/// display name and the image path the page already holds for the row's icon.
///
/// The display name is not that value. `apps::name_of_pid` strips `.exe` for
/// the label, and a row with no image behind it (`Other`, `Unknown program
/// (pid N)`) has no program at all. Storing the label is what made every rule
/// a user made silently produce nothing: `clean_process_name` drops a name
/// without `.exe`, and the config came out with no rule in it while the log
/// said the rule took effect.
pub fn split_exe_for(display: &str, path: Option<&str>) -> Option<String> {
    let path = path?;
    let file = path.rsplit(['\\', '/']).next()?.trim();
    if file.is_empty() {
        return None;
    }
    // the same gate the config builder applies, so a row that cannot become a
    // rule is never offered as one
    let exe = clean_process_name(file)?;
    // a display name that says nothing is still a program if the file says so,
    // but a label that contradicts the file is not worth guessing about
    let _ = display;
    Some(exe)
}

/// One route rule per program the user named, in the order he named them.
/// `Proxy` is written out rather than left out: it says the same thing as the
/// final outbound, and seeing it in the config makes the intent readable.
pub fn split_route_rules(split: &[crate::store::SplitRule]) -> Vec<Value> {
    use crate::store::SplitMode;
    let mut out = Vec::new();
    for r in split {
        let Some(exe) = clean_process_name(&r.exe) else {
            continue;
        };
        out.push(match r.mode {
            SplitMode::Proxy => json!({ "process_name": [exe], "outbound": "proxy" }),
            SplitMode::Direct => json!({ "process_name": [exe], "outbound": "direct" }),
            SplitMode::Block => json!({
                "process_name": [exe],
                "action": "reject",
                "method": "default",
                "no_drop": true
            }),
        });
    }
    out
}

/// Whether a rule the user just made will really be in the config. The log line
/// that said "takes effect on the next connection" while nothing was written is
/// the one that lied for nine releases, so it is asked here instead of assumed.
/// The number of split rules that will really be in the config, which is what
/// the Apps header must show. It is not the length of the vector: a stored rule
/// whose name the core would refuse is dropped by `split_route_rules`, and a
/// header that counted the vector would promise a rule the config never
/// carries. Where the two differ, that difference is a defect the user should
/// see, so both numbers stay available to the page.
pub fn split_rules_in_config(rules: &[crate::store::SplitRule]) -> usize {
    split_route_rules(rules).len()
}

pub fn rule_would_emit(rules: &[crate::store::SplitRule], exe: &str, mode: crate::store::SplitMode) -> bool {
    rules
        .iter()
        .filter(|r| split_route_rules(std::slice::from_ref(r)).len() == 1)
        .any(|r| r.exe.eq_ignore_ascii_case(exe) && r.mode == mode)
}

/// The stored rules the config drops, by name.
///
/// The header counts the rules that reach the config; this says which ones do
/// not, so the page can name them instead of only showing a smaller number.
/// A rule whose file name the builder refuses is not a rule the core can match,
/// so it is silently nothing - and a stored nothing is a defect the user has to
/// be able to see and remove. Pure, so the page's list is testable off Windows.
pub fn ignored_rules(rules: &[crate::store::SplitRule]) -> Vec<String> {
    rules
        .iter()
        .filter(|r| split_route_rules(std::slice::from_ref(r)).is_empty())
        .map(|r| r.exe.clone())
        .collect()
}

/// What the Apps page should show for one row. `None` means the row has no
/// executable behind it, so there is no rule to show and none can be written.
/// `Some(Proxy)` is what an absent rule already means: the tunnel.
///
/// The row and the config have to read the rule the same way. They did not:
/// the row compared the stored rule (`chrome.exe`) with the display name
/// (`chrome`), so a Direct or Block rule that 1.66 wrote was invisible on the
/// page and could not be undone from it. This function compares on the value
/// the rule holds, and it is pure so the row's state is testable off Windows.
pub fn split_row_state(
    rules: &[crate::store::SplitRule],
    exe: Option<&str>,
) -> Option<crate::store::SplitMode> {
    let exe = exe?;
    Some(
        rules
            .iter()
            .find(|r| r.exe.eq_ignore_ascii_case(exe))
            .map(|r| r.mode)
            .unwrap_or(crate::store::SplitMode::Proxy),
    )
}

/// Write one row's choice. Proxy is what an absent rule already means, so a
/// row set back to Proxy removes its record instead of storing noise the
/// config then has to carry.
pub fn set_split_rule(
    rules: &mut Vec<crate::store::SplitRule>,
    exe: &str,
    mode: crate::store::SplitMode,
) {
    match rules.iter_mut().find(|r| r.exe.eq_ignore_ascii_case(exe)) {
        Some(r) => r.mode = mode,
        None => rules.push(crate::store::SplitRule {
            exe: exe.to_string(),
            mode,
        }),
    }
    if mode == crate::store::SplitMode::Proxy {
        rules.retain(|r| !(r.exe.eq_ignore_ascii_case(exe) && r.mode == crate::store::SplitMode::Proxy));
    }
}

/// Did a press actually take effect?
///
/// Proxy is the case that made this necessary. Setting a row back to Proxy
/// removes its record, because Proxy is what an absent rule already means - so
/// asking `rule_would_emit` after a Proxy press asks whether a Proxy rule is in
/// the list, which it never is, and the page told the owner his press "was not
/// written as a rule" and that "nothing changed" when the rule had just been
/// removed. The question a Proxy press has to answer is the one the row shows:
/// is this program back to Proxy, with no record left behind.
pub fn press_took(
    rules: &[crate::store::SplitRule],
    exe: &str,
    mode: crate::store::SplitMode,
) -> bool {
    match mode {
        crate::store::SplitMode::Proxy => {
            split_row_state(rules, Some(exe)) == Some(crate::store::SplitMode::Proxy)
        }
        _ => rule_would_emit(rules, exe, mode),
    }
}

/// What a press on the Proxy/Direct/Block column means, written to the program
/// the press was on.
///
/// The column is one control per program, so a press carries two facts: which
/// segment (this) and which program (the caller's row). The page used to work
/// the mode out at the call site and write it to whichever row the loop was on,
/// which is only correct while the press is landing on the row it was aimed at.
/// This takes both facts together, so the write cannot drift from the press.
pub fn apply_rule_segment(
    rules: &mut Vec<crate::store::SplitRule>,
    exe: &str,
    segment: usize,
) -> crate::store::SplitMode {
    let mode = match segment {
        1 => crate::store::SplitMode::Direct,
        2 => crate::store::SplitMode::Block,
        _ => crate::store::SplitMode::Proxy,
    };
    set_split_rule(rules, exe, mode);
    mode
}

/// Only an https address is accepted: a rule set is downloaded and parsed by the
/// core, so it never comes over plain http.
pub fn valid_ads_url(url: &str) -> bool {
    let u = url.trim();
    if !u.starts_with("https://") || u.len() > 400 || u.contains('"') {
        return false;
    }
    let host = u
        .trim_start_matches("https://")
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    host.contains('.') && !host.contains(' ')
}

/// The remote rule set, as the core wants it: fetched through the tunnel and
/// refreshed on its own, with no data file in the binary.
pub fn ads_rule_set(url: &str) -> Option<Value> {
    if !valid_ads_url(url) {
        return None;
    }
    Some(json!({
        "type": "remote",
        "tag": "ads",
        "format": "binary",
        "url": url.trim(),
        "download_detour": "proxy",
        "update_interval": "3d"
    }))
}

pub fn ads_rule() -> Value {
    json!({ "rule_set": "ads", "action": "reject" })
}

/// A core that does not know `rule_set` refuses the whole config with a line
/// naming it. The connection must still come up without the ads list, so this
/// is the question the connect path asks before it drops the section.
pub fn ads_refused(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("rule_set") || e.contains("rule-set") || e.contains("rule set")
}

/// A short, stable fingerprint of the routing and DNS choices, so the "this
/// config already passed the core's check" cache is a miss when one of them
/// changes.
pub fn route_opts_key(opts: &RouteOpts, dns: &crate::dns::DnsOpts) -> String {
    let split = opts
        .split
        .iter()
        .map(|r| format!("{}:{}", r.exe.trim().to_ascii_lowercase(), r.mode.to_stored()))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        split,
        opts.bypass_lan,
        opts.ads.is_some(),
        opts.allow_warp,
        dns.udp,
        dns.h3,
        dns.fakeip,
        dns.server_dns.primary.trim(),
        dns.server_dns.secondary.trim()
    )
}

/// Cloudflare's WARP edge, and nothing else: the two IPv4 ranges its client
/// dials, from Cloudflare's own firewall page. MASQUE ingress for Zero Trust
/// devices is 162.159.197.0/24 on UDP 443; the consumer WARP client (1.1.1.1
/// with WARP) may use 162.159.192.0/24 before login. The client overrides
/// whatever DNS resolved with these addresses, so they arrive as literals and a
/// route rule can match them without asking a resolver anything.
pub const WARP_MASQUE_V4: &str = "162.159.197.0/24";
pub const WARP_CONSUMER_V4: &str = "162.159.192.0/24";

pub const TUN_NAME: &str = "V2RayRust";
pub const TUN_ADDRESS: &str = "172.19.0.1/30";
/// The tunnel's IPv6 address. It exists even when IPv6 is off, because it is
/// what pulls the IPv6 default routes into the tunnel: with the routes in
/// place, IPv6 traffic arrives at the core and can be refused there, instead of
/// leaving over the physical adapter where nothing can stop it.
pub const TUN6_ADDRESS: &str = "fdfe:dcba:9876::1/126";

fn tls_block(srv: &Server) -> Option<Value> {
    match srv.security.as_str() {
        "tls" => {
            let mut tls = json!({
                "enabled": true,
                "server_name": if srv.sni.is_empty() { srv.address.clone() } else { srv.sni.clone() },
                "insecure": false
            });
            // The ClientHello is written in pieces instead of one record. Only
            // when the user turned it on for this server: it is a way around a
            // middlebox, and on a path that does not need it, it is extra work
            // on every handshake.
            if srv.fragment {
                tls["fragment"] = json!(true);
                tls["fragment_fallback_delay"] = json!("500ms");
            }
            if !srv.fingerprint.is_empty() {
                tls["utls"] = json!({ "enabled": true, "fingerprint": srv.fingerprint });
            }
            // ALPN: a WebSocket or httpupgrade request is an HTTP/1.1 upgrade,
            // and there is no such thing over HTTP/2. A server that offers both
            // picks h2 from our list and then answers the upgrade with 400,
            // which reaches the window as every proxied connection closing with
            // an empty reply - his 1.212 bundle, 37 of them, with the dial
            // counters healthy. So an upgrading transport offers http/1.1 and
            // nothing else, whether the link named a list or not. Every other
            // transport passes its list through exactly as the link gives it.
            // A transport that cannot speak HTTP/2 must not offer it either. The
            // uTLS fingerprints carry their own list, so a link that names no
            // alpn still reached the wire as ["h2","http/1.1"] - measured on a
            // trojan+tls outbound, whose config carries no alpn key at all. A
            // grpc or h2 transport genuinely speaks h2 and keeps what it has.
            // The upgrade predicate is the one `is_upgrade_transport` uses, so
            // the list and the rest of the code cannot drift apart.
            let speaks_h2 = matches!(srv.network.as_str(), "grpc" | "http" | "h2");
            let upgrade = is_upgrade_transport(&srv.network);
            let named: Vec<String> = srv
                .alpn
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let alpn: Vec<String> = if upgrade {
                // an h2 offer can only break the upgrade, so it is not offered
                let only_http1: Vec<String> = named
                    .iter()
                    .filter(|s| s.as_str() == "http/1.1")
                    .cloned()
                    .collect();
                if only_http1.is_empty() {
                    vec!["http/1.1".to_string()]
                } else {
                    only_http1
                }
            } else if !speaks_h2 && named.is_empty() {
                // no list and no transport that speaks h2: name http/1.1, so the
                // fingerprint cannot put h2 on the wire in our name
                vec!["http/1.1".to_string()]
            } else {
                // a link that named a list keeps it, h2 included: it asked
                named
            };
            if !alpn.is_empty() {
                tls["alpn"] = json!(alpn);
            }
            Some(tls)
        }
        "reality" => Some(json!({
            "enabled": true,
            "server_name": if srv.sni.is_empty() { srv.address.clone() } else { srv.sni.clone() },
            "utls": { "enabled": true, "fingerprint": if srv.fingerprint.is_empty() { "chrome".to_string() } else { srv.fingerprint.clone() } },
            "reality": reality_block(srv)
        })),
        _ => None,
    }
}

/// The reality settings, with an empty short id left out instead of sent as "".
fn reality_block(srv: &Server) -> Value {
    let mut r = json!({ "enabled": true, "public_key": srv.pbk });
    let sid = srv.sid.trim();
    if !sid.is_empty() {
        r["short_id"] = json!(sid);
    }
    r
}

/// The path as it must go on the wire: an origin-form request target, which
/// always starts with a slash. The import already decodes the link fully (see
/// `link::pct_decode_deep`), so this only has to cover a path typed or stored
/// without the leading slash; whatever is left is sent verbatim, because the
/// server decodes the escapes it was configured with.
fn ws_path(path: &str) -> String {
    let p = path.trim();
    if p.is_empty() {
        return "/".to_string();
    }
    if p.starts_with('/') {
        p.to_string()
    } else {
        format!("/{p}")
    }
}

/// The browser request Xray puts on a WebSocket when a fingerprint is set.
///
/// Captured from Xray-core 26.11.9 against a local logging server, header for
/// header, because the point is to send what v2rayN sends for the same config:
/// a Chrome TLS fingerprint carrying a bare Go HTTP request is a mismatch that
/// bot management scores, and that is the one thing our request lacked. Xray
/// sends this same block whatever the fingerprint is, so we do too.
const BROWSER_HEADERS: &[(&str, &str)] = &[
    (
        "User-Agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Safari/537.36",
    ),
    ("Accept", "*/*"),
    ("Accept-Language", "en-US,en;q=0.9"),
    ("Cache-Control", "no-cache"),
    ("DNT", "1"),
    ("Pragma", "no-cache"),
    (
        "Sec-CH-UA",
        "\"Chromium\";v=\"152\", \"Not?A_Brand\";v=\"24\", \"Google Chrome\";v=\"152\"",
    ),
    ("Sec-CH-UA-Mobile", "?0"),
    ("Sec-CH-UA-Platform", "\"Windows\""),
    ("Sec-Fetch-Dest", "empty"),
    ("Sec-Fetch-Mode", "websocket"),
    ("Sec-Fetch-Site", "same-origin"),
];

/// A transport whose request is an HTTP/1.1 upgrade: ws and httpupgrade.
///
/// One authority for it, because the ALPN list, the browser headers and the
/// connect line all depend on the same fact: there is no HTTP/2 upgrade.
fn is_upgrade_transport(network: &str) -> bool {
    matches!(network, "ws" | "httpupgrade")
}

/// Whether this server imitates a browser at all. Without a fingerprint there
/// is no browser being imitated, so a browser's headers would be a lie of their
/// own and the core's plain request is the honest one.
fn imitates_browser(srv: &Server) -> bool {
    is_upgrade_transport(&srv.network)
        && srv.security != "none"
        && !srv.fingerprint.trim().is_empty()
}

fn transport_block(srv: &Server) -> Result<Option<Value>, String> {
    match srv.network.as_str() {
        "ws" => {
            // early data: the first frame rides in the handshake header, which
            // saves a whole round trip on every connection. The length comes
            // from `?ed=N` in the link, which `Server::normalize` strips from
            // the path; a path that still carries it (an old stored server) is
            // split here as well, so the server always sees the bare path.
            let (path, ed_in_path) = crate::link::split_early_data(&ws_path(&srv.path));
            let mut ws = json!({
                "type": "ws",
                "path": path
            });
            let ed = srv.ed.max(ed_in_path);
            if ed > 0 {
                ws["max_early_data"] = json!(ed);
                ws["early_data_header_name"] = json!("Sec-WebSocket-Protocol");
            }
            let mut headers = serde_json::Map::new();
            if !srv.host.is_empty() {
                headers.insert("Host".into(), json!(srv.host));
            }
            if imitates_browser(srv) {
                for (k, v) in BROWSER_HEADERS {
                    headers.insert((*k).to_string(), json!(v));
                }
            }
            if !headers.is_empty() {
                ws["headers"] = Value::Object(headers);
            }
            Ok(Some(ws))
        }
        "grpc" => {
            // an empty service name is not written: the key is optional and a
            // blank value is a placeholder the core may refuse
            let mut g = json!({ "type": "grpc" });
            if !srv.service_name.trim().is_empty() {
                g["service_name"] = json!(srv.service_name.trim());
            }
            Ok(Some(g))
        }
        "h2" | "http" => {
            let mut h = json!({ "type": "http", "path": if srv.path.is_empty() { "/".to_string() } else { srv.path.clone() } });
            if !srv.host.is_empty() {
                h["host"] = json!([srv.host]);
            }
            Ok(Some(h))
        }
        // HTTPUpgrade is a WebSocket-shaped upgrade over plain HTTP: the core
        // takes host, path and headers, and nothing else. It is written only
        // for a server that asks for it, so a connection that does not use it
        // carries no extra work at all.
        "httpupgrade" => {
            let mut u = json!({
                "type": "httpupgrade",
                "path": if srv.path.is_empty() { "/".to_string() } else { srv.path.clone() }
            });
            if !srv.host.is_empty() {
                u["host"] = json!(srv.host);
            }
            if imitates_browser(srv) {
                let mut headers = serde_json::Map::new();
                for (k, v) in BROWSER_HEADERS {
                    headers.insert((*k).to_string(), json!(v));
                }
                u["headers"] = Value::Object(headers);
            }
            Ok(Some(u))
        }
        "tcp" | "" => Ok(None),
        other => {
            // check_supported has already refused this server before a config
            // is built, so this arm is only reachable if that call is ever
            // skipped. It answers with the same sentence rather than a second
            // one that says something different: one place decides what this
            // core can carry.
            let _ = other;
            Err(check_supported(srv, Mode::Vpn)
                .err()
                .unwrap_or_else(|| sayf("the {} transport is not implemented", &[&other])))
        }
    }
}

/// The exact request a WebSocket server will see, for the log: when a CDN
/// answers 400, this line is what says why. The ALPN part says what the core
/// will really advertise, which is not always what the config asks for: an
/// upgrading transport is given `http/1.1` and nothing else, a transport that
/// cannot speak h2 is given `http/1.1` when the link names nothing, and only a
/// grpc or h2 transport falls back to a uTLS fingerprint's own list. Measured
/// against our own core, not assumed.
pub fn describe(srv: &Server) -> String {
    // the path is a secret in the setups this app is used with: the panel's own
    // address, often with a token in it. The log keeps the shape of the request
    // and not the address it was sent to.
    let raw = ws_path(&srv.path);
    let path = if raw.len() > 1 {
        format!("/<path: {} chars>", raw.trim_start_matches('/').chars().count())
    } else {
        "/".to_string()
    };
    let host = if srv.host.is_empty() { srv.address.clone() } else { srv.host.clone() };
    let sni = if srv.sni.is_empty() { srv.address.clone() } else { srv.sni.clone() };
    let alpn = if is_upgrade_transport(&srv.network) {
        "http/1.1 (an upgrade request is HTTP/1.1; h2 is never offered)".into()
    } else if !srv.alpn.trim().is_empty() {
        srv.alpn.clone()
    } else if matches!(srv.network.as_str(), "grpc" | "http" | "h2") {
        if srv.fingerprint.trim().is_empty() {
            "none".into()
        } else {
            format!("the {} fingerprint's own list", srv.fingerprint)
        }
    } else {
        "http/1.1 (named here, so no fingerprint list is used)".into()
    };
    format!(
        "WebSocket request: GET {path} HTTP/1.1, Host: {host}, to {}:{}, TLS {}{}{}",
        srv.address,
        srv.port,
        if srv.security == "none" { "off" } else { "on" },
        if srv.security == "none" {
            String::new()
        } else {
            format!(" (SNI {sni}, ALPN {alpn})")
        },
        if imitates_browser(srv) {
            ", browser headers as Chrome"
        } else {
            ""
        }
    )
}

/// The path the core puts on the wire for this server's upgrade.
pub fn upgrade_path(srv: &Server) -> String {
    ws_path(&srv.path)
}

/// The headers the core puts on the upgrade, in the order it sets them, so a
/// probe sends the same request the tunnel sends rather than a lookalike.
pub fn upgrade_headers(srv: &Server) -> Vec<(String, String)> {
    let host = if srv.host.is_empty() {
        srv.address.clone()
    } else {
        srv.host.clone()
    };
    let mut v = vec![("Host".to_string(), host)];
    if imitates_browser(srv) {
        for (k, val) in BROWSER_HEADERS {
            v.push(((*k).to_string(), (*val).to_string()));
        }
    }
    v
}

/// The core's own log level. `warn` keeps every failure and drops the two INFO
/// lines every connection writes, which is what the user asked for: only the
/// important things. `info` is the troubleshooting level and is a switch in
/// Settings, because a log that says everything is also the log that tells us
/// what went wrong.
pub fn set_log_level(cfg: &mut Value, detailed: bool) {
    if let Some(log) = cfg.get_mut("log").and_then(|l| l.as_object_mut()) {
        log.insert(
            "level".to_string(),
            json!(if detailed { "info" } else { "warn" }),
        );
    }
}

/// Translate one server into a sing-box outbound.
pub fn outbound(srv: &Server) -> Result<Value, String> {
    let mut ob = match srv.protocol.as_str() {
        "vless" => {
            let mut o = json!({
                "type": "vless",
                "tag": "proxy",
                "server": srv.address,
                "server_port": srv.port,
                "uuid": srv.uuid
            });
            // sing-box refuses the whole config over a placeholder: with
            // "flow": "none" it answers "initialize outbound[0]: unsupported
            // flow: none" and never starts. An empty flow or "none" means there
            // is no flow, so the key is left out instead of written.
            let flow = srv.flow.trim();
            if !flow.is_empty() && !flow.eq_ignore_ascii_case("none") {
                o["flow"] = json!(flow);
            }
            o
        }
        "vmess" => json!({
            "type": "vmess",
            "tag": "proxy",
            "server": srv.address,
            "server_port": srv.port,
            "uuid": srv.uuid,
            "security": "auto",
            "alter_id": srv.alter_id
        }),
        "trojan" => json!({
            "type": "trojan",
            "tag": "proxy",
            "server": srv.address,
            "server_port": srv.port,
            "password": srv.password
        }),
        "shadowsocks" => {
            let mut o = json!({
                "type": "shadowsocks",
                "tag": "proxy",
                "server": srv.address,
                "server_port": srv.port,
                "method": srv.method,
                "password": srv.password
            });
            // The plugin, and its options as the one string the link carried.
            // This is where a shadowsocks server's WebSocket, Host header, path
            // and TLS live: the core builds them itself from these two keys.
            let plugin = srv.plugin.trim();
            if !plugin.is_empty() {
                o["plugin"] = json!(plugin);
                let opts = srv.plugin_opts.trim();
                if !opts.is_empty() {
                    o["plugin_opts"] = json!(opts);
                }
                // A plugin is a TCP tunnel - v2ray-plugin is a WebSocket - so
                // this outbound carries no UDP. Saying so is a refusal the core
                // reports when a program asks for UDP through it, instead of an
                // association that leaves and never comes back. The core has the
                // field: `ShadowsocksOutboundOptions.Network` in the pinned
                // 1.14.9, and the router reads it when it picks an outbound for a
                // UDP flow.
                o["network"] = json!("tcp");
            }
            o
        }
        other => return Err(sayf("VPN mode does not support {} yet", &[&other])),
    };
    // A shadowsocks outbound takes neither a `tls` block nor a `transport`
    // block: both are fields it does not have, and the core refuses the whole
    // config over either one. The plugin carries them instead, so nothing is
    // lost by not writing them.
    if srv.protocol != "shadowsocks" {
        if let Some(tls) = tls_block(srv) {
            ob["tls"] = tls;
        }
        if let Some(t) = transport_block(srv)? {
            ob["transport"] = t;
        }
    }
    // Several streams over one tunnel connection. Off unless the user turned it
    // on for this server: a server that does not carry mux accepts the
    // connection and then kills every stream inside it.
    if srv.mux {
        ob["multiplex"] = json!({
            "enabled": true,
            "protocol": "smux",
            "max_streams": 8,
            "padding": true
        });
    }
    Ok(ob)
}

/// Every server except the connected one, added to the config that is about to
/// run as an extra outbound, so a delay test can be asked of the core that is
/// already up.
///
/// Why this exists: with a tunnel up, a second test core's dials would be
/// captured by the tunnel, so its numbers would be the tunnel's and mean
/// nothing. The running core dials each server itself, the same way it dials the
/// connected one, so each row is that server's own round trip.
///
/// Nothing about the connection changes. The connected outbound keeps its tag
/// and `final` keeps pointing at it; these outbounds are reachable only by tag
/// through the stats API, and a server that cannot be built into an outbound is
/// left out rather than sent, because one entry the core refuses would stop it
/// starting at all and a working tunnel is worth more than a row of numbers.
/// The indices that were added come back.
pub fn with_test_outbounds(cfg: &mut Value, servers: &[Server], connected: usize) -> Vec<usize> {
    let mut extra = Vec::new();
    let mut included = Vec::new();
    for (i, srv) in servers.iter().enumerate() {
        if i == connected || srv.validate().is_err() {
            continue;
        }
        let Ok(mut ob) = outbound(srv) else {
            continue;
        };
        ob["tag"] = json!(crate::delay::tag(i));
        // the name this one dials has to resolve outside the tunnel, the same
        // rule the connected outbound follows
        ob["domain_resolver"] = json!("local");
        extra.push(ob);
        included.push(i);
    }
    if !extra.is_empty() {
        if let Some(list) = cfg.get_mut("outbounds").and_then(Value::as_array_mut) {
            list.extend(extra);
        }
    }
    included
}

/// Look the server's name up once, before the core starts, and hand the core an
/// address instead of a name.
///
/// The core resolves the name of the server it dials itself, with the system
/// resolver and outside the tunnel, and we never see the answer. When that
/// answer is wrong - a hijacked or filtered lookup, a stale cache, a resolver
/// that answers with a different machine - the core dials something we did not
/// pick, and the only thing the user sees is whatever that machine says back.
/// Doing the lookup here keeps the name in the log, keeps it as the TLS name and
/// as the Host header, and makes the address the core actually dials a line a
/// person can read.
///
/// `pin_dial`, with a ceiling on how long the caller can be kept waiting.
///
/// A resolver that never answers must not freeze the window: the lookup runs on
/// its own thread and the caller gives up after `cap`. When it gives up, the
/// name goes to the core exactly as it did before 1.46, and the log says so.
/// What came of resolving the server's name before the tunnel came up.
pub struct Pinned {
    pub srv: Server,
    /// the line for the log, success or warning
    pub note: String,
    /// why it failed, and which kind of failure: the two are not the same thing
    /// and the caller treats them differently
    pub why: Option<Why>,
}

/// The two ways a pre-connect lookup fails, which used to be one string and one
/// behaviour.
///
/// A resolver that did not answer in time is not a name that does not exist. The
/// first is the machine's resolver being slow, unreachable or blocked, and the
/// core can still get an answer from the resolver in the settings; the second is
/// a fact about the name, and no resolver will change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// no answer inside the cap: the core gets the name, with a resolver that is
    /// not the system one
    Timeout { ms: u128 },
    /// the resolver answered that the name does not exist
    NoSuchHost(String),
    /// the address in the link is not a name any resolver could be asked about.
    /// It is not a dead name and it is not a slow resolver: the server's address
    /// is wrong, and only editing it can fix it.
    BadAddress(String),
}

/// Why an address in the link cannot be looked up at all, or `None` when it is a
/// name a resolver can be asked about.
///
/// This is about the shape of the address, not about whether it exists: an empty
/// address, a label longer than 63 characters, an empty label (`gr6..com`), a
/// leading or trailing hyphen, a character no host name may carry, or a whole
/// name over 253 characters. An address that fails here would reach the resolver
/// as a malformed query and come back as an error nobody can act on, and the
/// sentence he reads has to be about his link, not about the network.
pub fn name_problem(host: &str) -> Option<String> {
    let h = host.trim();
    if h.is_empty() {
        return Some(say(
            "This server has no address. Edit it and put the server's name or IP back.",
        ));
    }
    let body = h.trim_end_matches('.');
    if body.len() > 253 {
        return Some(sayf(
            "The address in this link is {} characters long, and a host name can be at most 253. Edit the server and put its real name or IP back.",
            &[&body.len()],
        ));
    }
    for label in body.split('.') {
        if label.is_empty() {
            return Some(sayf(
                "The address in this link, {}, has an empty part (two dots in a row). Edit the server and put its real name or IP back.",
                &[&h],
            ));
        }
        if label.len() > 63 {
            return Some(sayf(
                "The address in this link, {}, has a part longer than 63 characters. Edit the server and put its real name or IP back.",
                &[&h],
            ));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Some(sayf(
                "The address in this link, {}, has a part that starts or ends with a hyphen. Edit the server and put its real name or IP back.",
                &[&h],
            ));
        }
        if !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Some(sayf(
                "The address in this link, {}, has a character a host name cannot have. Edit the server and put its real name or IP back.",
                &[&h],
            ));
        }
    }
    None
}

pub fn pin_dial_within(srv: &Server, cap: std::time::Duration) -> Pinned {
    // an address that is not a name is not a lookup: nothing is asked, and the
    // sentence is about the link
    if srv.address.trim().parse::<std::net::IpAddr>().is_err() {
        if let Some(p) = name_problem(&srv.address) {
            return Pinned {
                srv: srv.clone(),
                note: format!("warning: {p}"),
                why: Some(Why::BadAddress(p)),
            };
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let s = srv.clone();
    std::thread::spawn(move || {
        let _ = tx.send(pin_dial(&s));
    });
    match rx.recv_timeout(cap) {
        Ok(Ok((srv, note))) => Pinned { srv, note, why: None },
        Ok(Err(e)) => Pinned {
            srv: srv.clone(),
            note: format!("warning: {e}"),
            why: Some(Why::NoSuchHost(e)),
        },
        Err(_) => {
            // the cap in the unit it was given in: 1500 ms printed as "1 s" told
            // him the app gave up sooner than it did
            let ms = cap.as_millis();
            Pinned {
                srv: srv.clone(),
                note: format!(
                    "warning: looking up {} took longer than {ms} ms, so the core will resolve it itself.",
                    srv.address
                ),
                why: Some(Why::Timeout { ms }),
            }
        }
    }
}

/// The same lookup, through the two DNS addresses he typed in Settings instead
/// of the machine's resolver.
///
/// The machine's resolver is the thing that does not answer on a filtered
/// network, and it is also the thing the app has no say over. These two are his,
/// they are asked in his order, and the line says which one answered.
pub fn pin_dial_dns(
    srv: &Server,
    dns: &crate::dns::ServerDns,
    cap: std::time::Duration,
) -> Result<(Server, String), (Why, String)> {
    let host = srv.address.trim().to_string();
    if host.parse::<std::net::IpAddr>().is_err() {
        if let Some(p) = name_problem(&host) {
            return Err((Why::BadAddress(p.clone()), p));
        }
    }
    let mut pinned = srv.clone();
    if pinned.sni.trim().is_empty() {
        pinned.sni = host.clone();
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok((
            pinned,
            format!("server: the link gives an address, {host}, so nothing is looked up"),
        ));
    }
    match crate::dns::resolve_name(&host, dns, cap) {
        Ok((ip, line)) => {
            pinned.address = ip.to_string();
            Ok((pinned, line))
        }
        Err(crate::dns::ServerDnsError::NoSuchName(s)) => Err((Why::NoSuchHost(s.clone()), s)),
        Err(crate::dns::ServerDnsError::NoAnswer(s)) => {
            Err((Why::Timeout { ms: cap.as_millis() }, s))
        }
    }
}

/// `pin_dial_dns` with the same ceiling on the caller's wait as `pin_dial_within`.
pub fn pin_dial_via(
    srv: &Server,
    dns: &crate::dns::ServerDns,
    cap: std::time::Duration,
) -> Pinned {
    let (tx, rx) = std::sync::mpsc::channel();
    let s = srv.clone();
    let d = dns.clone();
    std::thread::spawn(move || {
        let _ = tx.send(pin_dial_dns(&s, &d, cap));
    });
    match rx.recv_timeout(cap + std::time::Duration::from_millis(100)) {
        Ok(Ok((srv, note))) => Pinned { srv, note, why: None },
        Ok(Err((why, note))) => Pinned {
            srv: srv.clone(),
            note: format!("warning: {note}"),
            why: Some(why),
        },
        Err(_) => Pinned {
            srv: srv.clone(),
            note: format!(
                "warning: looking up {} took longer than {} ms, so the core will resolve it itself.",
                srv.address,
                cap.as_millis()
            ),
            why: Some(Why::Timeout { ms: cap.as_millis() }),
        },
    }
}

/// Returns the server with its address replaced, and the line to log.
pub fn pin_dial(srv: &Server) -> Result<(Server, String), String> {
    let host = srv.address.trim().to_string();
    if host.parse::<std::net::IpAddr>().is_err() {
        if let Some(p) = name_problem(&host) {
            return Err(p);
        }
    }
    let mut pinned = srv.clone();
    // The TLS name has to stay a name: the address below becomes an IP, and an
    // IP in `server_name` is a certificate the server does not have.
    if pinned.sni.trim().is_empty() {
        pinned.sni = host.clone();
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok((
            pinned,
            format!("server: the link gives an address, {host}, so nothing is looked up"),
        ));
    }
    let port = if srv.port == 0 { 443 } else { srv.port };
    let addrs: Vec<std::net::SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| {
            sayf(
                "Could not look up {}: {}. Check the name in the link, and check that this computer is online.",
                &[&host, &e],
            )
        })?
        .collect();
    // IPv4 first. A dual-stack answer that puts IPv6 first would send the dial
    // down the family the tunnel refuses for everything else.
    let pick = addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| addrs.first())
        .ok_or_else(|| {
            sayf(
                "{} answered with no address at all. Check the name in the link.",
                &[&host],
            )
        })?;
    let ip = pick.ip().to_string();
    pinned.address = ip.clone();
    Ok((
        pinned,
        format!(
            "server: {host} is {ip} (looked up before connecting; the tunnel dials that address)"
        ),
    ))
}

/// The full sing-box config for a full-tunnel connection.
///
/// Two things here are about not letting traffic take a path the server does
/// not carry. `strict_route` stops Windows' own multihomed name resolution from
/// answering around the tunnel. And IPv6: the tunnel always has an IPv6
/// address, so the IPv6 default routes point into it, and with `ipv6` off every
/// IPv6 destination is rejected there instead of being allowed to leave over
/// the physical adapter. Private ranges still go direct, so the local network
/// and a printer on it keep working.
///
/// With `allow_quic` off, QUIC (HTTPS over UDP 443) is refused in the same
/// place and for the same reason: a refusal before the sniff action is an ICMP
/// port unreachable, which a browser acts on at once by retrying over TCP,
/// while a quiet close leaves it waiting. It is a separate switch because UDP
/// 443 is not only browsers: some games and voice apps carry real traffic
/// there, and they need it back.
///
/// With `ipv6` off the core also answers AAAA queries itself with an empty
/// answer, and that is what keeps the block from being felt. Measured on the
/// bundled core: without it, a client asking for `i.ytimg.com` AAAA is handed
/// six real IPv6 addresses, tries them first, and every one of those
/// connections is refused by the reject rule above. That is a broken IPv6
/// network from the client's point of view, and browsers spend a fallback wait
/// on every connection to a dual-stack host before they use IPv4. Answering
/// AAAA with nothing means no client ever sees an IPv6 path to try, while the
/// reject rule stays as the backstop for anything that asks for an IPv6 address
/// by hand.
pub fn build_config(
    srv: &Server,
    dns: &crate::dns::Resolver,
    ipv6: bool,
    allow_quic: bool,
) -> Result<Value, String> {
    build_config_opts(srv, dns, ipv6, allow_quic, &RouteOpts::current(), &crate::dns::DnsOpts::default())
}

/// The same config with the routing and DNS choices the user made. The wrapper
/// above is the shape everything used before those existed, so a caller that
/// does not care cannot change what a connection does.
/// The `dns` section, exactly as the core receives it.
///
/// It is a function of its own so the CI probe can hand the core this block and
/// nothing else that changed: 1.168 shipped a DoH entry that passed
/// `sing-box check`, started the core, and failed every lookup, because nothing
/// in the pipeline ever asked the core to resolve a name.
pub fn dns_block(dns: &crate::dns::Resolver, dns_opts: &crate::dns::DnsOpts, ipv6: bool) -> Value {
    dns_block_with(dns, dns_opts, ipv6, false)
}

/// The same block, plus the one entry that answers a question nothing else can:
/// the name of the server itself, when this machine could not resolve it.
///
/// `direct_for_server_name` is set only when the app's own lookup failed and the
/// name is still a name in the config. The entry is the settings' resolver,
/// reached directly rather than through the tunnel, with the address that was
/// already resolved for it - so the core asks the resolver the user chose, not
/// the system resolver that just failed.
pub fn dns_block_with(
    dns: &crate::dns::Resolver,
    dns_opts: &crate::dns::DnsOpts,
    ipv6: bool,
    direct_for_server_name: bool,
) -> Value {
    // `local` is the system resolver. It stays as it is: `detour: direct` on it
    // was tried and the core refused to resolve through it on the runner, and
    // the circular lookup it was meant to break is broken where it actually
    // happens - the DoH host is resolved before the core starts and handed over
    // as an address, so nothing asks `local` for the resolver's own name.
    let mut dns_servers = if dns_opts.doh_failed {
        // The DoH endpoint did not answer on this machine. This attempt asks the
        // machine's own resolver instead of giving up: a less private tunnel is
        // still a tunnel, and the one line saying so is written where the
        // failure was found.
        vec![json!({ "type": "local", "tag": "remote" }), json!({ "type": "local", "tag": "local" })]
    } else {
        vec![dns.server_json_opts(dns_opts), json!({ "type": "local", "tag": "local" })]
    };
    // The server's own name, when the core has to resolve it: the addresses he
    // typed in Settings take the entry, and the DoH one is not written at all.
    // Two plain resolvers, reached directly: a query that has to happen before
    // the tunnel exists cannot go through it, and the settings pair is the answer
    // to a network that filters the machine's own resolver.
    if direct_for_server_name && dns_opts.server_dns.is_set() {
        for (i, addr) in dns_opts.server_dns.addrs().iter().enumerate() {
            dns_servers.push(json!({
                "type": if dns_opts.udp { "udp" } else { "tcp" },
                "tag": if i == 0 { "server_name" } else { "server_name_secondary" },
                "server": addr
            }));
        }
    } else if direct_for_server_name {
        if let (Some(url), Some(ip)) = (crate::dns::doh_url_of(dns), dns_opts.doh_ip.as_deref()) {
            dns_servers.push(crate::dns::direct_doh_for_server_name(url, ip));
        }
    }
    if dns_opts.fakeip {
        dns_servers.insert(0, crate::dns::fakeip_server());
    }
    let mut dns_block = json!({
        "servers": dns_servers,
        "final": "remote",
        "strategy": "prefer_ipv4"
    });
    if dns_opts.fakeip {
        dns_block["rules"] = json!([crate::dns::fakeip_rule()]);
    }
    if !ipv6 {
        // An empty NOERROR, not a refusal: the client is told there is no IPv6
        // address for the name, which is a normal answer it acts on at once,
        // rather than an error it retries. It is appended to whatever is
        // already there, so the fake-IP rule keeps working.
        let mut list = dns_block["rules"].as_array().cloned().unwrap_or_default();
        list.push(json!({
            "query_type": ["AAAA"],
            "action": "predefined",
            "rcode": "NOERROR"
        }));
        dns_block["rules"] = Value::Array(list);
    }
    dns_block
}

pub fn build_config_opts(
    srv: &Server,
    dns: &crate::dns::Resolver,
    ipv6: bool,
    allow_quic: bool,
    opts: &RouteOpts,
    dns_opts: &crate::dns::DnsOpts,
) -> Result<Value, String> {
    // a server with no port is refused here rather than sent to port 0
    srv.validate()?;
    let mut proxy = outbound(srv)?;
    // The name this outbound dials has to resolve without going through the
    // tunnel it is about to build, so its resolver is pinned to the system one
    // here, the same way proxy mode pins it. With `pin_dial` the address is
    // already an IP, and this line is what keeps that true for a link that
    // still carries a name.
    //
    // When the address is still a name, this machine could not resolve it, and
    // the system resolver is the one that failed. Then the name goes to the
    // resolver from the settings, reached directly - see `dns_block_with`.
    let server_name_needs_a_resolver = srv.address.parse::<std::net::IpAddr>().is_err()
        && (dns_opts.server_dns.is_set()
            || (dns_opts.doh_ip.is_some() && crate::dns::doh_url_of(dns).is_some()));
    proxy["domain_resolver"] = json!(if server_name_needs_a_resolver {
        "server_name"
    } else {
        "local"
    });
    // private destinations stay on the machine's own network, so a LAN printer
    // or a router page keeps working; then, with IPv6 off, everything else on
    // IPv6 is refused here rather than being allowed out around the tunnel
    // The order of these rules is what decides whether a refused IPv6
    // connection is felt or waited on, and the two halves of that are both in
    // the core's documented behaviour:
    //
    //   - the reject method (a TCP RST, an ICMP unreachable for UDP) is used for
    //     tunnel connections only while the sniff action has not run yet; once a
    //     connection has been sniffed it is closed quietly instead.
    //   - without `no_drop`, a reject that fires more than 50 times in 30
    //     seconds switches itself to dropping packets for the next 30 seconds.
    //
    // With the sniff rule first and the IPv6 refusal last, a browser that gets
    // IPv6 addresses from its own resolver (its own secure DNS, or a cached
    // answer, neither of which goes through the tunnel's DNS) opens dozens of
    // IPv6 connections and every one of them is dropped without a reset: the
    // browser waits on each one instead of retrying over IPv4. That is the
    // thumbnail hang. Refusing IPv6 before anything is sniffed, and never
    // letting the refusal turn into a drop, is what makes the client fall back
    // at once. Private addresses still come first, so LAN IPv6 stays direct.
    // The server's own address has to leave over the physical adapter, not into
    // the tunnel it is building. `auto_detect_interface` does that by binding
    // the dial, and the next two pieces say the same thing in the config itself:
    // the address is excluded from the tunnel's routes and routed direct. Then a
    // wrong interface detection cannot swallow the dial, and the tunnel is not
    // carrying its own handshake.
    let server_cidr = srv
        .address
        .trim()
        .parse::<std::net::IpAddr>()
        .ok()
        .map(|ip| match ip {
            std::net::IpAddr::V4(v4) => format!("{v4}/32"),
            std::net::IpAddr::V6(v6) => format!("{v6}/128"),
        });
    let mut rules = Vec::new();
    if let Some(cidr) = &server_cidr {
        rules.push(json!({ "ip_cidr": [cidr.clone()], "outbound": "direct" }));
    }
    // the local network direct is the default and can be turned off, but never
    // the other way round: nothing here can widen what leaves the tunnel
    if opts.bypass_lan {
        rules.push(json!({ "ip_is_private": true, "outbound": "direct" }));
    }
    if !ipv6 {
        rules.push(json!({
            "ip_version": 6,
            "action": "reject",
            "method": "default",
            "no_drop": true
        }));
    }
    // Cloudflare's WARP client in Local proxy mode reaches its edge over
    // MASQUE over HTTP/3 only, and that mode has no WireGuard and no HTTP/2
    // fallback. The tunnel carries everything, and a server that carries no UDP
    // has no path for it at all - so WARP sits beside this VPN the way it does
    // when this app is not running: its own edge, over the physical adapter,
    // and nothing else. Two ranges are the whole of Cloudflare's WARP edge, the
    // ports are Cloudflare's own default and fallbacks, and the outbound is
    // direct. Same shape as the server-address rule above, so it behaves the
    // same way under strict_route.
    if opts.allow_warp {
        rules.push(json!({
            "ip_cidr": [WARP_MASQUE_V4, WARP_CONSUMER_V4],
            "network": "udp",
            "port": [443, 500, 1701, 4500, 4443, 8443, 8095],
            "outbound": "direct"
        }));
    }
    if !allow_quic {
        // QUIC is HTTPS over UDP 443, and it is the one path a browser takes
        // that the tunnel cannot serve well: it is UDP, so it is carried as a
        // UDP association, and a server that does not carry UDP silently loses
        // it. Refusing it here, before the sniff action, is a real ICMP port
        // unreachable, and `no_drop` keeps it from degrading to a drop after 50
        // refusals in 30 seconds, which a page load reaches in a second or two.
        // The browser then retries the same request over TCP with no wait.
        rules.push(json!({
            "network": "udp",
            "port": 443,
            "action": "reject",
            "method": "default",
            "no_drop": true
        }));
    }
    rules.push(json!({ "action": "sniff" }));
    rules.push(json!({ "protocol": "dns", "action": "hijack-dns" }));
    // the ads list is refused for everything, including a program the user sent
    // direct: a domain he asked to block is blocked, not only when it goes
    // through the tunnel
    let ads_set = opts.ads.as_deref().and_then(ads_rule_set);
    if ads_set.is_some() {
        rules.push(ads_rule());
    }
    // and then his own list, in the order he gave it
    for r in split_route_rules(&opts.split) {
        rules.push(r);
    }
    let dns_block = dns_block_with(dns, dns_opts, ipv6, server_name_needs_a_resolver);
    let mut tun = json!({
        "type": "tun",
        "tag": "tun-in",
        "interface_name": TUN_NAME,
        "address": [TUN_ADDRESS, TUN6_ADDRESS],
        "mtu": 1500,
        "auto_route": true,
        "strict_route": true,
        "stack": opts.stack.key()
    });
    if let Some(cidr) = &server_cidr {
        // kept out of the routes the tunnel installs, as well as out of its
        // rules: two independent ways of saying "never send this one inside"
        tun["route_exclude_address"] = json!([cidr]);
    }
    let mut cfg = json!({
        "log": { "level": "warn", "timestamp": true },
        "dns": dns_block,
        "inbounds": [tun],
        "outbounds": [
            proxy,
            { "type": "direct", "tag": "direct" }
        ],
        "route": {
            "rules": rules,
            // only written when a rule set exists: an empty key is a key some
            // cores refuse, and a config that cannot start is not worth a
            // tidier shape
            "final": "proxy",
            "auto_detect_interface": true,
            "default_domain_resolver": "local"
        }
    });
    // a rule set is only named when there is one: an empty or null key is a key
    // some cores refuse, and a config that will not start is not worth a tidier
    // shape
    if let Some(set) = ads_set {
        cfg["route"]["rule_set"] = json!([set]);
    }
    apply_dial_timeout(&mut cfg, opts.dial_timeout_secs);
    apply_bind_interface(&mut cfg, &opts.bind_interface);
    Ok(cfg)
}

/// Proxy mode: same core, no tunnel. A SOCKS port and an HTTP port on
/// loopback, plus the option of pointing the Windows system proxy at the HTTP one.
pub fn build_proxy_config(
    srv: &Server,
    socks_port: u16,
    http_port: u16,
    dns: &crate::dns::Resolver,
) -> Result<Value, String> {
    srv.validate()?;
    let mut proxy = outbound(srv)?;
    // the server's own hostname has to resolve without going through itself
    proxy["domain_resolver"] = serde_json::json!("local");
    let cfg = json!({
        "log": { "level": "warn", "timestamp": true },
        "dns": {
            "servers": [ dns.server_json(), { "type": "local", "tag": "local" } ],
            "final": "remote"
        },
        "inbounds": [
            {
                "type": "socks",
                "tag": "socks-in",
                "listen": "127.0.0.1",
                "listen_port": socks_port
            },
            {
                "type": "http",
                "tag": "http-in",
                "listen": "127.0.0.1",
                "listen_port": http_port
            }
        ],
        "outbounds": [
            proxy,
            { "type": "direct", "tag": "direct" }
        ],
        "route": {
            "final": "proxy",
            "auto_detect_interface": true,
            // destination names resolve through the tunnel; the proxy's own
            // address is pinned to the local resolver below so this cannot
            // deadlock on itself
            "default_domain_resolver": "remote"
        }
    });
    // no dial-timeout switch here: the experiment it exists for is a VPN
    // connection, and a proxy-mode run that quietly waited longer would be a
    // second variable in the same comparison
    Ok(cfg)
}

/// The state of multiplexing for this connection, in one line the log can be
/// searched for.
///
/// The trojan question is answered by comparing runs: the same server with mux
/// off and with mux on. A run that does not say which one it was cannot be
/// compared with anything, and the setting lives per server where a reader
/// cannot see it from the log.
pub fn mux_line(srv: &Server) -> &'static str {
    if srv.mux {
        "mux on"
    } else {
        "mux off"
    }
}

/// How long the core waits for a server that does not answer.
///
/// Six seconds, and the number is about retransmission rather than about the
/// connects that worked. Windows retransmits a lost SYN at about 3 s and again
/// at about 6 s, so on a server dropping a fifth to a third of them the stack
/// recovers by itself if the dialer waits. The core's 5 s covered the first
/// retransmit with nothing to spare; 6 s covers it plus a slow round trip, and
/// a dead endpoint still fails inside a human timeframe. The median of the
/// connects that did open says nothing about the ones that needed a retransmit,
/// which is the mistake this number exists to not repeat.
///
/// Nothing here retries: a retry loop of our own would multiply the connections
/// offered to a server that is already dropping them.
pub const DIAL_TIMEOUT_DEFAULT_S: u8 = 6;

/// The user's longer wait for a test, or the default when they have not asked.
pub fn apply_dial_timeout(cfg: &mut Value, secs: u8) {
    let secs = if secs == 0 { DIAL_TIMEOUT_DEFAULT_S } else { secs };
    if let Some(list) = cfg.get_mut("outbounds").and_then(|v| v.as_array_mut()) {
        if let Some(first) = list.first_mut() {
            // a dial field on the outbound: sing-box 1.14.9 carries
            // `connect_timeout` in `option.AbstractDialerOptions`, so the core
            // accepts it and the dialer uses it
            first["connect_timeout"] = json!(format!("{secs}s"));
        }
    }
}

/// Name the adapter the outbound dial leaves by, when we could name one.
///
/// The proxy outbound only: the direct and the DNS outbounds are the core's
/// business, and binding them to a physical adapter would decide where a DNS
/// server is reached from as a side effect. `route.auto_detect_interface` stays
/// on, so the rest keeps the behaviour it has today.
///
/// An empty name writes nothing at all, which is the difference between a
/// config that behaves like today and one whose every dial fails with "no such
/// network interface".
pub fn apply_bind_interface(cfg: &mut Value, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    if let Some(list) = cfg.get_mut("outbounds").and_then(|v| v.as_array_mut()) {
        if let Some(first) = list.first_mut() {
            first["bind_interface"] = json!(name);
        }
    }
}

/// Ask the core to keep a readable connection table on loopback, which is what
/// the per-app view reads. Loopback only, with a secret generated per session.
pub fn with_stats(cfg: &mut Value, port: u16, secret: &str) {
    if let Some(o) = cfg.as_object_mut() {
        o.insert(
            "experimental".into(),
            json!({
                "clash_api": {
                    "external_controller": format!("127.0.0.1:{port}"),
                    "secret": secret
                }
            }),
        );
    }
}

/// Does this core output mean "this build has no clash api"? Only that exact
/// refusal may drop the stats section; any other failure keeps it, so a real
/// config error is never silently papered over.
pub fn stats_refused(output: &str) -> bool {
    let low = output.to_lowercase();
    low.contains("clash api is not included in this build")
        || low.contains("create clash-server")
        || low.contains("with_clash_api")
}

/// Drop the stats endpoint again, for the fallback path where the core refuses
/// it: the tunnel matters more than the per-app view.
pub fn without_stats(cfg: &mut Value) {
    if let Some(o) = cfg.as_object_mut() {
        o.remove("experimental");
    }
}

/// Skip certificate verification on the proxy's own TLS.
pub fn apply_insecure(cfg: &mut Value) {
    if let Some(list) = cfg.get_mut("outbounds").and_then(|v| v.as_array_mut()) {
        for ob in list.iter_mut() {
            if let Some(tls) = ob.get_mut("tls").and_then(|t| t.as_object_mut()) {
                if tls.get("enabled").and_then(|e| e.as_bool()) == Some(true) {
                    tls.insert("insecure".to_string(), Value::Bool(true));
                }
            }
        }
    }
}

#[cfg(test)]
mod ipv6_and_route_tests {
    use super::*;

    fn srv() -> Server {
        crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&path=%2Fws&security=tls#t",
        )
        .expect("a server")
    }

    /// A shadowsocks server that asks for TLS is refused before a config is
    /// built. The core has no `tls` field on a shadowsocks outbound at all, so
    /// the config it would get is refused outright - the sentence here names the
    /// reason instead of the core error arriving after a connection attempt.
    /// Found by the maximal-config check, which built the combination and had it
    /// refused by the core's own `check`.
    #[test]
    fn shadowsocks_with_tls_is_refused_with_a_sentence() {
        let ss = |security: &str| Server {
            protocol: "shadowsocks".to_string(),
            address: "example.com".to_string(),
            port: 443,
            method: "2022-blake3-aes-128-gcm".to_string(),
            password: "a-password".to_string(),
            security: security.to_string(),
            ..Default::default()
        };
        for security in ["tls", "reality", "TLS", " Reality "] {
            let e = check_supported(&ss(security), Mode::Vpn)
                .expect_err("a shadowsocks server with TLS has to be refused");
            assert!(e.contains("shadowsocks"), "{e}");
            assert!(e.contains("TLS settings"), "{e}");
        }
        // and the same server without TLS is accepted, which is the shape a real
        // shadowsocks link has
        assert!(check_supported(&ss("none"), Mode::Vpn).is_ok());
        assert!(check_supported(&ss(""), Mode::Vpn).is_ok());
        // every other protocol still carries TLS
        for protocol in ["vless", "vmess", "trojan"] {
            let s = Server {
                protocol: protocol.to_string(),
                address: "example.com".to_string(),
                port: 443,
                uuid: "11111111-2222-3333-4444-555555555555".to_string(),
                password: "a-password".to_string(),
                security: "tls".to_string(),
                ..Default::default()
            };
            assert!(check_supported(&s, Mode::Vpn).is_ok(), "{protocol}");
        }
    }

    /// The gate this change exists for: a shadowsocks link whose plugin asks
    /// for TLS builds an outbound the core can take. The plugin and its options
    /// are written, and neither a `tls` block nor a `transport` block is: a
    /// shadowsocks outbound has neither field, and the core refuses the whole
    /// config over one.
    #[test]
    fn a_plugin_shadowsocks_server_builds_an_outbound_with_the_plugin() {
        let s = crate::link::parse_link(
            "ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388/?plugin=v2ray-plugin%3Btls%3Bhost%3Dcdn.example.com%3Bpath%3D%2Fws#S",
        )
        .expect("the link parses");
        if let Err(e) = check_supported(&s, Mode::Vpn) {
            panic!("a shadowsocks server with a v2ray-plugin was refused: {e}");
        }
        let ob = outbound(&s).expect("an outbound");
        assert_eq!(ob["plugin"], "v2ray-plugin");
        assert_eq!(ob["plugin_opts"], "tls;host=cdn.example.com;path=/ws");
        assert!(ob.get("tls").is_none(), "a shadowsocks outbound was given a tls block");
        assert!(
            ob.get("transport").is_none(),
            "a shadowsocks outbound was given a transport block"
        );
        assert_eq!(ob["method"], "aes-256-gcm");
        // a plugin is a TCP tunnel, and the outbound says so: a UDP flow routed
        // here is refused by the core instead of leaving and never returning
        assert_eq!(ob["network"], "tcp", "a plugin outbound carries no UDP: {ob}");
    }

    /// A plain shadowsocks server writes neither key, which is what it wrote
    /// before any of this existed.
    #[test]
    fn a_plain_shadowsocks_server_builds_an_outbound_with_no_plugin() {
        let s = crate::link::parse_link("ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388#S")
            .expect("the link parses");
        let ob = outbound(&s).expect("an outbound");
        assert!(ob.get("plugin").is_none(), "{ob}");
        assert!(ob.get("plugin_opts").is_none(), "{ob}");
        // and it keeps its UDP: no plugin, no reason to take it away
        assert!(ob.get("network").is_none(), "a plain ss outbound keeps UDP: {ob}");
    }

    /// The refusal fires for exactly one shape: a TLS field with no plugin. A
    /// plugin that carries TLS is the valid way to have both, a plugin name the
    /// core does not have is named with the two it does, and QUIC is the one
    /// mode this build leaves out.
    #[test]
    fn the_refusal_only_fires_for_tls_without_a_plugin() {
        let base = |plugin: &str, opts: &str, security: &str| {
            let mut s = crate::link::parse_link("ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388#S")
                .expect("the link parses");
            s.plugin = plugin.to_string();
            s.plugin_opts = opts.to_string();
            s.security = security.to_string();
            s
        };
        // tls with no plugin: refused, and the sentence names the plugin route
        let e = check_supported(&base("", "", "tls"), Mode::Vpn)
            .expect_err("a shadowsocks server with TLS and no plugin has to be refused");
        assert!(e.contains("TLS settings"), "{e}");
        assert!(e.contains("v2ray-plugin"), "the sentence does not name the way out: {e}");
        assert!(e.contains("plugin="), "the sentence does not show the link shape: {e}");
        // the same server with a plugin that carries its own tls: accepted
        assert!(check_supported(&base("v2ray-plugin", "tls;host=x;path=/y", "tls"), Mode::Vpn).is_ok());
        // and a plugin with no tls is accepted too: it is a WebSocket only
        assert!(check_supported(&base("v2ray-plugin", "host=x;path=/y", "none"), Mode::Vpn).is_ok());
        // a plugin the core does not have is refused by name
        let e = check_supported(&base("kcptun", "", "none"), Mode::Vpn)
            .expect_err("a plugin the core does not carry has to be refused");
        assert!(e.contains("kcptun"), "{e}");
        assert!(e.contains("v2ray-plugin") && e.contains("obfs-local"), "{e}");
        // QUIC is the one mode this build cannot carry
        let e = check_supported(&base("v2ray-plugin", "mode=quic;tls", "tls"), Mode::Vpn)
            .expect_err("mode=quic cannot work in a build without the QUIC part");
        assert!(e.contains("quic"), "{e}");
        // obfs-local is carried, and claims no TLS
        assert!(check_supported(&base("obfs-local", "obfs=http;obfs-host=x", "none"), Mode::Vpn).is_ok());
    }

    #[test]
    fn the_tunnel_always_carries_an_ipv6_address() {
        // with no IPv6 address the IPv6 default routes are never installed, and
        // IPv6 traffic leaves over the physical adapter where nothing can stop
        for ipv6 in [false, true] {
            let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, ipv6, false).unwrap();
            let addr = cfg["inbounds"][0]["address"].as_array().unwrap();
            assert!(addr.iter().any(|a| a.as_str().unwrap().contains(':')));
        }
    }

    #[test]
    fn ipv6_is_refused_when_it_is_off_and_carried_when_it_is_on() {
        let off = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        let rules = off["route"]["rules"].as_array().unwrap();
        assert!(
            rules.iter().any(|r| r["ip_version"] == 6 && r["action"] == "reject"),
            "IPv6 has to be refused inside the tunnel, not left to the adapter"
        );
        let on = build_config(&srv(), &crate::dns::Resolver::Automatic, true, false).unwrap();
        let rules = on["route"]["rules"].as_array().unwrap();
        assert!(
            !rules.iter().any(|r| r["ip_version"] == 6),
            "with IPv6 on nothing may refuse it"
        );
    }

    #[test]
    fn the_local_network_stays_outside_the_tunnel() {
        // a printer or the router's page must not need the server
        for ipv6 in [false, true] {
            let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, ipv6, false).unwrap();
            let rules = cfg["route"]["rules"].as_array().unwrap();
            let i = rules
                .iter()
                .position(|r| r["ip_is_private"] == true)
                .expect("a private rule");
            assert_eq!(rules[i]["outbound"], "direct");
            // and it comes before the IPv6 refusal, so LAN IPv6 stays reachable
            if let Some(j) = rules.iter().position(|r| r["ip_version"] == 6) {
                assert!(i < j);
            }
        }
    }

    #[test]
    fn strict_route_is_on() {
        let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(cfg["inbounds"][0]["strict_route"], true);
        assert_eq!(cfg["inbounds"][0]["auto_route"], true);
    }

    /// A refused IPv6 connection has to be reset, not dropped: the refusal is
    /// evaluated before anything is sniffed, and it can never degrade to
    /// dropping packets. Both halves are what stops a browser from waiting on
    /// IPv6 instead of falling back to IPv4.
    #[test]
    fn ipv6_is_refused_before_anything_is_sniffed_and_never_dropped() {
        let off = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        let rules = off["route"]["rules"].as_array().unwrap();
        let reject = rules
            .iter()
            .position(|r| r["ip_version"] == 6)
            .expect("an IPv6 refusal");
        let sniff = rules
            .iter()
            .position(|r| r["action"] == "sniff")
            .expect("a sniff rule");
        assert!(
            reject < sniff,
            "the refusal must be evaluated before the sniff action: {rules:?}"
        );
        assert_eq!(rules[reject]["action"], "reject");
        assert_eq!(rules[reject]["method"], "default");
        assert_eq!(rules[reject]["no_drop"], true);
        // the DNS hijack still comes after the sniff it depends on
        let dns = rules
            .iter()
            .position(|r| r["action"] == "hijack-dns")
            .expect("a dns hijack rule");
        assert!(sniff < dns, "hijack-dns needs the sniffed protocol: {rules:?}");
    }

    /// With IPv6 off the client must never be handed an IPv6 address to try:
    /// every AAAA answer is empty, so no browser sees an IPv6 path at all.
    #[test]
    fn ipv6_off_answers_aaaa_with_nothing() {
        let s = Server { address: "203.0.113.9".into(), port: 443, protocol: "vless".into(), uuid: "11111111-1111-1111-1111-111111111111".into(), network: "tcp".into(), ..Default::default() };
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(
            cfg["dns"]["rules"],
            json!([{ "query_type": ["AAAA"], "action": "predefined", "rcode": "NOERROR" }])
        );
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(rules.iter().any(|r| r["ip_version"] == 6 && r["action"] == "reject"));
        let addr = cfg["inbounds"][0]["address"].as_array().unwrap();
        assert!(addr.iter().any(|a| a.as_str().unwrap() == TUN6_ADDRESS));
    }

    /// With IPv6 on, nothing filters AAAA and nothing rejects it.
    #[test]
    fn ipv6_on_filters_nothing() {
        let s = Server { address: "203.0.113.9".into(), port: 443, protocol: "vless".into(), uuid: "11111111-1111-1111-1111-111111111111".into(), network: "tcp".into(), ..Default::default() };
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, true, false).unwrap();
        assert!(cfg["dns"].get("rules").is_none());
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(!rules.iter().any(|r| r["ip_version"] == 6));
    }

    /// Cloudflare's WARP client is refused UDP 443 by the QUIC rule, and that
    /// rule is the only thing between it and its edge. The exception names
    /// Cloudflare's two ranges and Cloudflare's own ports, it is placed before
    /// the refusal so the refusal cannot take it first, it leaves the tunnel
    /// rather than entering it, and with the switch off it is not written at
    /// all.
    #[test]
    fn the_warp_exception_is_two_ranges_its_ports_and_is_read_before_the_refusal() {
        let mut opts = RouteOpts::current();
        opts.allow_warp = true;
        let cfg = build_config_opts(
            &srv(),
            &crate::dns::Resolver::Automatic,
            false,
            false,
            &opts,
            &crate::dns::DnsOpts::default(),
        )
        .unwrap();
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let warp = rules
            .iter()
            .position(|r| r["ip_cidr"][0] == WARP_MASQUE_V4)
            .expect("the WARP rule is written when the switch is on");
        let quic = rules
            .iter()
            .position(|r| r["network"] == "udp" && r["port"] == 443 && r["action"] == "reject")
            .expect("the QUIC refusal is still written");
        assert!(
            warp < quic,
            "the exception has to be read before the refusal: {rules:?}"
        );
        // two ranges, and Cloudflare's own ports: not all UDP, not all of
        // Cloudflare's space
        assert_eq!(rules[warp]["ip_cidr"].as_array().unwrap().len(), 2);
        assert_eq!(rules[warp]["ip_cidr"][1], WARP_CONSUMER_V4);
        let ports: Vec<i64> = rules[warp]["port"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(ports, vec![443, 500, 1701, 4500, 4443, 8443, 8095]);
        assert_eq!(rules[warp]["network"], "udp");
        assert_eq!(
            rules[warp]["outbound"], "direct",
            "WARP leaves the tunnel: his servers carry no UDP, so inside it there is no path"
        );
        // and nothing wider: the refusal still matches every other UDP 443 flow
        assert_eq!(rules[quic]["action"], "reject");
        let off = build_config_opts(
            &srv(),
            &crate::dns::Resolver::Automatic,
            false,
            false,
            &RouteOpts::current(),
            &crate::dns::DnsOpts::default(),
        )
        .unwrap();
        assert!(
            !off["route"]["rules"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["ip_cidr"][0] == WARP_MASQUE_V4),
            "with the switch off the exception is not written at all"
        );
    }

    /// QUIC is refused the same way IPv6 is: before the sniff action, with a
    /// real ICMP port unreachable, and never degrading to a drop.
    #[test]
    fn quic_is_refused_before_anything_is_sniffed_and_never_dropped() {
        let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        let rules = cfg["route"]["rules"].as_array().unwrap();
        let quic = rules
            .iter()
            .position(|r| r["network"] == "udp" && r["port"] == 443)
            .expect("a QUIC refusal");
        let sniff = rules
            .iter()
            .position(|r| r["action"] == "sniff")
            .expect("a sniff rule");
        assert!(
            quic < sniff,
            "the QUIC refusal must be evaluated before the sniff action: {rules:?}"
        );
        assert_eq!(rules[quic]["action"], "reject");
        assert_eq!(rules[quic]["method"], "default");
        assert_eq!(rules[quic]["no_drop"], true);
        // it is a port rule, not an address-family rule
        assert!(rules[quic].get("ip_version").is_none());
        // and the private-range pass still comes first, so the LAN stays direct
        assert_eq!(rules[0]["ip_is_private"], true);
    }

    /// Turning QUIC on removes that one rule and changes nothing else, and the
    /// IPv6 setting is untouched by it.
    #[test]
    fn allowing_quic_removes_only_its_own_rule() {
        let blocked = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        let allowed = build_config(&srv(), &crate::dns::Resolver::Automatic, false, true).unwrap();
        let has_quic = |c: &Value| {
            c["route"]["rules"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["network"] == "udp" && r["port"] == 443)
        };
        assert!(has_quic(&blocked), "blocked by default");
        assert!(!has_quic(&allowed), "allowed means no QUIC rule at all");
        for c in [&blocked, &allowed] {
            let rules = c["route"]["rules"].as_array().unwrap();
            assert!(rules.iter().any(|r| r["ip_version"] == 6 && r["action"] == "reject"));
            assert!(rules.iter().any(|r| r["action"] == "sniff"));
            assert!(rules.iter().any(|r| r["action"] == "hijack-dns"));
        }
        assert_eq!(
            blocked["route"]["rules"].as_array().unwrap().len(),
            allowed["route"]["rules"].as_array().unwrap().len() + 1
        );
    }

}

#[cfg(test)]
mod stats_tests {
    use super::*;

    /// The exact line the shipped core printed on a real machine. This string is
    /// what both the check path and the runtime-log path are judged by.
    const REAL_REFUSAL: &str = "FATAL[0000] create clash-server: clash api is not included in this build, rebuild with -tags with_clash_api";

    #[test]
    fn the_real_refusal_is_recognised() {
        assert!(stats_refused(REAL_REFUSAL));
        assert!(stats_refused(&format!("the core rejected this config: {REAL_REFUSAL}")));
        assert!(stats_refused(
            "create service: create clash-server: clash api is not included in this build, rebuild with -tags with_clash_api"
        ));
    }

    #[test]
    fn other_failures_keep_the_stats_section() {
        assert!(!stats_refused("FATAL decode config: unknown field \"outbounds\""));
        assert!(!stats_refused("FATAL start inbound/tun[tun-in]: configure tun interface: access is denied"));
        assert!(!stats_refused(""));
    }

    #[test]
    fn no_flow_is_written_when_there_is_no_flow() {
        let mut srv = crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:1?type=tcp&security=none#t",
        )
        .expect("valid");
        assert!(outbound(&srv).unwrap().get("flow").is_none());
        // the exact value the user's core refused
        srv.flow = "none".into();
        assert!(
            outbound(&srv).unwrap().get("flow").is_none(),
            "flow=none must never reach the core"
        );
        srv.flow = "  ".into();
        assert!(outbound(&srv).unwrap().get("flow").is_none());
        // a real flow is kept
        srv.flow = "xtls-rprx-vision".into();
        assert_eq!(outbound(&srv).unwrap()["flow"], "xtls-rprx-vision");
    }

    #[test]
    fn the_section_can_be_added_and_taken_away() {
        let srv = crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:1?type=ws&path=%2F&security=none#test",
        )
        .expect("a valid test server");
        let dns = crate::dns::Resolver::from_stored("auto");
        let mut cfg = build_proxy_config(&srv, 1080, 1081, &dns).expect("config");
        assert!(cfg.get("experimental").is_none());
        with_stats(&mut cfg, 47811, "secret123");
        let api = &cfg["experimental"]["clash_api"];
        assert_eq!(api["external_controller"], "127.0.0.1:47811");
        assert_eq!(api["secret"], "secret123");
        without_stats(&mut cfg);
        assert!(cfg.get("experimental").is_none());
        assert!(cfg.get("inbounds").is_some(), "the rest of the config is untouched");
    }

    #[test]
    fn a_ws_path_goes_on_the_wire_as_origin_form() {
        assert_eq!(ws_path("/panel"), "/panel");
        assert_eq!(ws_path("/wsnode"), "/wsnode");
        assert_eq!(ws_path(""), "/");
        assert_eq!(ws_path("x"), "/x");
    }

    #[test]
    fn a_double_encoded_link_reaches_the_wire_decoded() {
        // the whole chain: the link's path=%252fpanel, the
        // decoded value, the config we hand the core, and the request line
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:8443\
                    ?encryption=none&security=tls&sni=www.example.com&fp=chrome&type=ws\
                    &host=www.example.com&path=%252fpanel#srv";
        let srv = crate::link::parse_link(link).unwrap();
        assert_eq!(srv.path, "/panel");
        let ob = outbound(&srv).unwrap();
        // the config carries the decoded path, and the log line does not carry
        // the path at all: it says how long it is, so a reader can still tell
        // two servers apart without the panel's address being written down
        assert_eq!(ob["transport"]["path"], json!("/panel"));
        let line = describe(&srv);
        assert!(!line.contains("panel"), "{line}");
        assert!(line.contains("/<path: 5 chars>"), "{line}");
    }

    /// Item 7: an empty `rule_set` is a key some cores refuse, so it is only
    /// written when there is one.
    #[test]
    fn the_rule_set_key_is_only_written_when_a_rule_set_exists() {
        let srv = Server {
            name: "s".into(),
            protocol: "vless".into(),
            address: "1.2.3.4".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            security: "tls".into(),
            ..Default::default()
        };
        let plain = build_config(&srv, &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert!(
            plain["route"].get("rule_set").is_none(),
            "an empty rule_set must not be written: {}",
            plain["route"]
        );
        let opts = RouteOpts {
            stack: TunStack::Gvisor,
            split: vec![],
            bypass_lan: true,
            ads: Some("https://example.com/ads.srs".to_string()),
            dial_timeout_secs: 0,
            bind_interface: String::new(),
            allow_warp: false,
        };
        let with = build_config_opts(
            &srv,
            &crate::dns::Resolver::Automatic,
            false,
            false,
            &opts,
            &crate::dns::DnsOpts::default(),
        )
        .unwrap();
        assert!(with["route"]["rule_set"].is_array(), "{}", with["route"]);
    }

    /// The tunnel stack is a choice now, and the choice has to reach the config:
    /// One stack reaches the config, and a stored value that is no longer
    /// offered comes back as that one stack rather than as a value the window
    /// cannot show.
    #[test]
    fn the_tunnel_stack_in_the_config_is_gvisor_and_nothing_else() {
        let srv = Server {
            name: "s".into(),
            protocol: "vless".into(),
            address: "1.2.3.4".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            security: "tls".into(),
            ..Default::default()
        };
        let opts = RouteOpts {
            stack: TunStack::Gvisor,
            split: vec![],
            bypass_lan: true,
            ads: None,
            dial_timeout_secs: 0,
            bind_interface: String::new(),
            allow_warp: false,
        };
        let cfg = build_config_opts(
            &srv,
            &crate::dns::Resolver::Automatic,
            false,
            false,
            &opts,
            &crate::dns::DnsOpts::default(),
        )
        .unwrap();
        let tun = cfg["inbounds"]
            .as_array()
            .and_then(|a| a.iter().find(|i| i["type"] == json!("tun")))
            .expect("a tun inbound");
        assert_eq!(tun["stack"], json!("gvisor"));
        // every stored word, including the two that are gone, is gvisor
        for stored in ["", "gvisor", "mixed", "system", " nonsense ", "SYSTEM"] {
            assert_eq!(TunStack::from_stored(stored), TunStack::Gvisor, "{stored}");
            assert_eq!(TunStack::from_stored(stored).key(), "gvisor", "{stored}");
        }
    }

    /// Item 7: the log keeps the shape of the request and not the address.
    #[test]
    fn the_request_line_in_the_log_does_not_carry_the_path() {
        let s = Server { name: "s".into(), protocol: "vless".into(), address: "1.2.3.4".into(), port: 443, network: "ws".into(), path: "/secret-panel-path-9f3a".into(), ..Default::default() };
        let line = describe(&s);
        assert!(!line.contains("secret-panel-path"), "{line}");
        assert!(line.contains("chars"), "{line}");
        assert!(line.contains("Host: 1.2.3.4"), "the host stays: {line}");
    }

    #[test]
    fn a_fingerprinted_websocket_carries_the_headers_xray_sends() {
        let mut s = Server { protocol: "vless".into(), uuid: "11111111-2222-3333-4444-555555555555".into(), address: "a.example".into(), port: 8443, network: "ws".into(), security: "tls".into(), host: "h.example".into(), path: "/stream".into(), fingerprint: "chrome".into(), ..Default::default() };
        let ob = outbound(&s).unwrap();
        let h = &ob["transport"]["headers"];
        assert_eq!(h["Host"], json!("h.example"));
        assert!(
            h["User-Agent"]
                .as_str()
                .unwrap()
                .starts_with("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"),
            "{h}"
        );
        assert_eq!(h["Sec-Fetch-Mode"], json!("websocket"));
        assert_eq!(h["Sec-CH-UA-Mobile"], json!("?0"));
        assert_eq!(h["Accept-Language"], json!("en-US,en;q=0.9"));
        // every fingerprint Xray was captured with sends the same block, so the
        // same one goes out for firefox as for chrome
        s.fingerprint = "firefox".into();
        let ob2 = outbound(&s).unwrap();
        assert_eq!(ob2["transport"]["headers"], *h);
    }

    #[test]
    fn a_websocket_without_a_fingerprint_stays_plain() {
        let mut s = Server { protocol: "vless".into(), uuid: "11111111-2222-3333-4444-555555555555".into(), address: "a.example".into(), port: 8080, network: "ws".into(), security: "none".into(), host: "h.example".into(), path: "/ws".into(), ..Default::default() };
        let ob = outbound(&s).unwrap();
        let h = &ob["transport"]["headers"];
        assert_eq!(h["Host"], json!("h.example"));
        assert!(h.get("User-Agent").is_none(), "no browser is imitated: {h}");
        // and a fingerprint on a plain server is not a browser either
        s.fingerprint = "chrome".into();
        let ob2 = outbound(&s).unwrap();
        assert!(ob2["transport"]["headers"].get("User-Agent").is_none());
    }

    #[test]
    fn an_empty_alpn_names_http1_and_a_fingerprint_still_sends_its_own() {
        let mut s = Server { address: "a.example".into(), port: 443, network: "tcp".into(), security: "tls".into(), ..Default::default() };
        let tls = tls_block(&s).expect("a tls block");
        // a tcp transport cannot speak h2, so the list names http/1.1 even when
        // the link named nothing: the fingerprint would otherwise offer h2
        assert_eq!(tls["alpn"], json!(["http/1.1"]));
        assert!(tls.get("utls").is_none());
        // a tcp transport names http/1.1 itself, so the fingerprint's list is
        // not what reaches the wire and the line must not claim it is
        s.fingerprint = "chrome".into();
        assert!(
            describe(&s).contains("ALPN http/1.1 (named here, so no fingerprint list is used)"),
            "{}",
            describe(&s)
        );
        // a transport that speaks h2 does fall back to the fingerprint's list
        s.network = "grpc".into();
        assert!(describe(&s).contains("the chrome fingerprint's own list"), "{}", describe(&s));
        // an upgrade transport says http/1.1 whatever the link asked for
        for network in ["ws", "httpupgrade"] {
            s.network = network.into();
            s.alpn.clear();
            assert!(
                describe(&s).contains("an upgrade request is HTTP/1.1"),
                "{network}: {}",
                describe(&s)
            );
            // the line prints what is really sent, not what the link asked for
            s.alpn = "h2,http/1.1".into();
            assert!(
                describe(&s).contains("an upgrade request is HTTP/1.1"),
                "{network}: {}",
                describe(&s)
            );
        }
        // a tcp link that names a list prints the link's list as before
        s.network = "tcp".into();
        assert!(describe(&s).contains("ALPN h2,http/1.1"), "{}", describe(&s));
    }

    /// A WebSocket request is an HTTP/1.1 upgrade and there is no such thing
    /// over HTTP/2. A server that offers both picks h2 from our list, answers
    /// the upgrade with 400, and every proxied connection closes with an empty
    /// reply while the dial counters look healthy - his 1.212 bundle.
    /// A transport that cannot speak HTTP/2 must not offer it, even when the
    /// link names no list at all: the uTLS fingerprints carry their own.
    #[test]
    fn a_transport_that_cannot_speak_h2_does_not_offer_it() {
        // tcp over tls, no alpn in the link: the fingerprint would have offered h2
        let s = Server { address: "a.example".into(), port: 443, network: "tcp".into(), security: "tls".into(), fingerprint: "chrome".into(), ..Default::default() };
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["http/1.1"]));
        // and the same with no fingerprint at all, so the answer does not depend on it
        let plain = Server { address: "a.example".into(), port: 443, network: "tcp".into(), security: "tls".into(), ..Default::default() };
        assert_eq!(tls_block(&plain).unwrap()["alpn"], json!(["http/1.1"]));
        // httpupgrade is the same upgrade: it cannot speak h2 either
        let up = Server { address: "a.example".into(), port: 443, network: "httpupgrade".into(), security: "tls".into(), fingerprint: "chrome".into(), ..Default::default() };
        assert_eq!(tls_block(&up).unwrap()["alpn"], json!(["http/1.1"]));
        let up_named = Server { address: "a.example".into(), port: 443, network: "httpupgrade".into(), security: "tls".into(), alpn: "h2,http/1.1".into(), ..Default::default() };
        assert_eq!(tls_block(&up_named).unwrap()["alpn"], json!(["http/1.1"]));
        // a transport that genuinely speaks h2 keeps its own list, and keeps
        // having none when the link gave none
        let grpc = Server { address: "a.example".into(), port: 443, network: "grpc".into(), security: "tls".into(), fingerprint: "chrome".into(), ..Default::default() };
        assert!(tls_block(&grpc).unwrap().get("alpn").is_none());
        let grpc_named = Server { address: "a.example".into(), port: 443, network: "grpc".into(), security: "tls".into(), alpn: "h2".into(), ..Default::default() };
        assert_eq!(tls_block(&grpc_named).unwrap()["alpn"], json!(["h2"]));
        // a link that named its own list keeps it, h2 included: it asked
        let named = Server { address: "a.example".into(), port: 443, network: "tcp".into(), security: "tls".into(), alpn: "h2,http/1.1".into(), ..Default::default() };
        assert_eq!(tls_block(&named).unwrap()["alpn"], json!(["h2", "http/1.1"]));
    }

    /// The interface is named on the proxy outbound and nowhere else, and an
    /// empty name writes nothing: a key the core cannot resolve fails every
    /// dial, while no key fails the way today does.
    #[test]
    fn the_interface_is_named_on_the_proxy_outbound_only() {
        let mut cfg = json!({"outbounds":[{"type":"vless","tag":"proxy"},{"type":"direct","tag":"direct"}]});
        apply_bind_interface(&mut cfg, "");
        assert!(cfg["outbounds"][0].get("bind_interface").is_none(), "no name, no key");
        apply_bind_interface(&mut cfg, "   ");
        assert!(cfg["outbounds"][0].get("bind_interface").is_none(), "spaces are no name");
        apply_bind_interface(&mut cfg, " Wi-Fi ");
        assert_eq!(cfg["outbounds"][0]["bind_interface"], json!("Wi-Fi"), "trimmed and written");
        assert!(
            cfg["outbounds"][1].get("bind_interface").is_none(),
            "the direct outbound keeps the core's own behaviour"
        );
    }

    /// A lost SYN should cost two seconds, not the core's five, and the longer
    /// wait the settings offer for a test still wins when it is on.
    #[test]
    fn a_lost_syn_gets_the_retransmit_and_the_longer_wait_still_wins() {
        let mut cfg = json!({"outbounds":[{"type":"vless","server":"1.2.3.4"}]});
        apply_dial_timeout(&mut cfg, 0);
        assert_eq!(cfg["outbounds"][0]["connect_timeout"], json!("6s"), "the default covers the 3 s retransmit");
        apply_dial_timeout(&mut cfg, 10);
        assert_eq!(cfg["outbounds"][0]["connect_timeout"], json!("10s"), "the test setting still wins");
    }

    #[test]
    fn an_upgrade_transport_never_offers_h2() {
      for network in ["ws", "httpupgrade"] {
        let mut s = Server { address: "a.example".into(), port: 443, network: network.into(), security: "tls".into(), fingerprint: "chrome".into(), alpn: "h2,http/1.1".into(), ..Default::default() };
        let tls = tls_block(&s).expect("a tls block");
        assert_eq!(tls["utls"]["fingerprint"], json!("chrome"));
        assert_eq!(tls["alpn"], json!(["http/1.1"]), "h2 must never be offered to a ws endpoint");
        // a link that names h2 alone still gets the one protocol ws can use
        s.alpn = "h2".into();
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["http/1.1"]));
        // and one that names http/1.1 keeps exactly what it asked for
        s.alpn = "http/1.1".into();
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["http/1.1"]));
        // no list at all is the same list
        s.alpn.clear();
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["http/1.1"]));
      }
        // every other transport still passes its list through untouched
        let mut s = Server { address: "a.example".into(), port: 443, network: "tcp".into(), security: "tls".into(), fingerprint: "chrome".into(), alpn: "h2,http/1.1".into(), ..Default::default() };
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["h2", "http/1.1"]));
        // and so does one that speaks h2 as its transport
        s.network = "h2".into();
        assert_eq!(tls_block(&s).unwrap()["alpn"], json!(["h2", "http/1.1"]));
    }
}

#[cfg(test)]
mod test_outbound_tests {
    use super::*;

    /// Trojan is a TLS session with the password hashed inside it, so an
    /// outbound without a TLS block is one no server can accept. The config
    /// builder refuses it with the fix in the sentence, rather than writing a
    /// plaintext trojan dial at a TLS port - the shape of "the same server works
    /// in another client and not in ours".
    #[test]
    fn a_trojan_outbound_without_tls_is_refused_and_the_reason_names_the_fix() {
        let mut t = srv("trojan.example.com", "trojan");
        t.password = "hunter2".to_string();
        t.security = "none".to_string();
        let e = check_supported(&t, Mode::Vpn).expect_err("a plaintext trojan server was accepted");
        assert!(e.contains("needs TLS"), "the sentence does not name the reason: {e}");
        assert!(e.contains("set TLS to tls"), "the sentence does not name the fix: {e}");

        // and the same server with TLS is accepted, and its outbound carries one
        t.security = "tls".to_string();
        check_supported(&t, Mode::Vpn).expect("a trojan server with TLS was refused");
        let ob = outbound(&t).expect("an outbound");
        assert!(ob.get("tls").is_some(), "the trojan outbound carries no tls block: {ob}");
    }

    fn srv(host: &str, proto: &str) -> Server {
        let mut s = crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&path=%2Fws&security=tls#t",
        )
        .expect("a server");
        s.address = host.to_string();
        s.protocol = proto.to_string();
        s
    }

    /// The config that runs keeps its connection exactly as it was: the
    /// connected outbound is first and `final` still points at it. Everything
    /// else is an extra outbound with the tag the delay test asks for.
    #[test]
    fn every_other_server_is_an_extra_outbound_and_the_connection_is_untouched() {
        let mut trojan = srv("c.example.com", "trojan");
        trojan.password = "pw".to_string();
        let servers = vec![srv("a.example.com", "vless"), srv("b.example.com", "vless"), trojan];
        let mut cfg =
            build_config(&servers[0], &crate::dns::Resolver::Automatic, false, false).unwrap();
        let before = cfg["outbounds"][0].clone();
        let included = with_test_outbounds(&mut cfg, &servers, 0);
        assert_eq!(included, vec![1, 2], "the connected one is not duplicated");
        let list = cfg["outbounds"].as_array().unwrap();
        assert_eq!(list.len(), 4, "proxy, direct, and the two extras");
        assert_eq!(cfg["outbounds"][0], before, "the connected outbound is untouched");
        assert_eq!(cfg["route"]["final"], json!("proxy"));
        assert_eq!(list[2]["tag"], json!(crate::delay::tag(1)));
        assert_eq!(list[2]["server"], json!("b.example.com"));
        assert_eq!(list[3]["tag"], json!(crate::delay::tag(2)));
        // each extra resolves its own name outside the tunnel, like the
        // connected outbound does
        assert_eq!(list[2]["domain_resolver"], json!("local"));
    }

    /// One server the core cannot build must not be sent: a config it refuses
    /// means no connection at all, which is worse than a row without a number.
    #[test]
    fn a_server_that_cannot_be_built_is_left_out_of_the_running_config() {
        let servers = vec![srv("a.example.com", "vless"), srv("b.example.com", "hysteria2")];
        let mut cfg =
            build_config(&servers[0], &crate::dns::Resolver::Automatic, false, false).unwrap();
        let included = with_test_outbounds(&mut cfg, &servers, 0);
        assert_eq!(included, Vec::<usize>::new());
        assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 2, "nothing was added");
    }

    /// A server whose name this machine could not resolve goes to the core with
    /// the resolver from the settings, reached directly - not with the system
    /// resolver that just failed.
    ///
    /// The DoH entry the app already writes detours through the tunnel, so it
    /// cannot answer before the tunnel is up. This one is written with the
    /// address that resolver was already reached on and goes out directly.
    /// Without it, handing the name to the core would hand it to the same
    /// resolver that could not answer, which is his 21 December bundle: two
    /// attempts, zero dials, and a name that answers from everywhere but his
    /// machine.
    #[test]
    fn a_name_the_app_could_not_resolve_is_handed_over_with_the_settings_resolver() {
        let server = srv("gr6.example.com", "vless");
        let opts = crate::dns::DnsOpts {
            udp: false,
            doh_ip: Some("1.1.1.1".to_string()),
            h3: false,
            fakeip: false,
            server_dns: Default::default(),
            doh_failed: false,
        };
        let cfg = build_config_opts(
            &server,
            &crate::dns::Resolver::Cloudflare,
            true,
            false,
            &RouteOpts::current(),
            &opts,
        )
        .expect("the config builds");
        assert_eq!(
            cfg["outbounds"][0]["domain_resolver"],
            json!("server_name"),
            "the outbound does not ask the entry written for it: {}",
            cfg["outbounds"][0]
        );
        let servers = cfg["dns"]["servers"].as_array().expect("servers");
        let entry = servers
            .iter()
            .find(|s| s["tag"] == json!("server_name"))
            .expect("the entry for the server's own name is missing");
        assert_eq!(
            entry["server"],
            json!("1.1.1.1"),
            "it has to be the address that was already resolved"
        );
        assert!(
            entry.get("detour").is_none(),
            "a detour was written: the core refuses one that names a direct outbound, and one              through the proxy cannot answer before the tunnel is up"
        );
        assert_eq!(entry["tls"]["server_name"], json!("cloudflare-dns.com"));
    }

    /// An address needs no resolver at all, and nothing is written for it: the
    /// ordinary path stays exactly as it was.
    #[test]
    fn an_address_keeps_the_system_resolver_and_adds_no_entry() {
        let server = srv("31.76.98.170", "vless");
        let opts = crate::dns::DnsOpts {
            udp: false,
            doh_ip: Some("1.1.1.1".to_string()),
            h3: false,
            fakeip: false,
            server_dns: Default::default(),
            doh_failed: false,
        };
        let cfg = build_config_opts(
            &server,
            &crate::dns::Resolver::Cloudflare,
            true,
            false,
            &RouteOpts::current(),
            &opts,
        )
        .expect("the config builds");
        assert_eq!(cfg["outbounds"][0]["domain_resolver"], json!("local"));
        assert!(
            cfg["dns"]["servers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["tag"] != json!("server_name")),
            "an entry was written for a name that is already an address"
        );
    }

    #[test]
    fn the_connected_row_is_timed_through_the_cores_own_proxy() {
        assert_eq!(crate::delay::tag_while_connected(0, 0), "proxy");
        assert_eq!(crate::delay::tag_while_connected(2, 0), crate::delay::tag(2));
    }
}

#[cfg(test)]
mod dial_tests {
    use super::*;

    fn srv() -> Server {
        crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&path=%2Fws&security=tls#t",
        )
        .expect("a server")
    }

    #[test]
    fn a_name_is_looked_up_once_and_the_address_is_what_the_core_dials() {
        let mut s = srv();
        s.address = "localhost".into();
        s.sni = String::new();
        s.host = "www.example.com".into();
        let (p, note) = pin_dial(&s).expect("lookup");
        assert!(note.contains("localhost"), "{note}");
        assert!(note.contains("127.0.0.1"), "{note}");
        assert_eq!(p.address, "127.0.0.1");
        let cfg = build_config(&p, &crate::dns::Resolver::Automatic, false, false).unwrap();
        let ob = &cfg["outbounds"][0];
        assert_eq!(ob["server"], "127.0.0.1");
        // the name survives as the TLS name and as the Host header
        assert_eq!(ob["tls"]["server_name"], "localhost");
        assert_eq!(
            ob["transport"]["headers"]["Host"],
            "www.example.com"
        );
        // and the outbound's own resolver is pinned to the system one
        assert_eq!(ob["domain_resolver"], "local");
    }

    #[test]
    fn an_address_in_the_link_is_used_as_it_is() {
        let mut s = srv();
        s.address = "104.26.15.217".into();
        s.sni = String::new();
        let (p, note) = pin_dial(&s).expect("pin");
        assert_eq!(p.address, "104.26.15.217");
        assert!(note.contains("nothing is looked up"), "{note}");
        let cfg = build_config(&p, &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(cfg["outbounds"][0]["server"], "104.26.15.217");
    }

    #[test]
    fn a_server_with_no_address_is_refused_in_words() {
        let mut s = srv();
        s.address = "   ".into();
        match pin_dial(&s) {
            Ok(_) => panic!("an empty address must not reach the core"),
            Err(e) => assert!(e.contains("no address"), "{e}"),
        }
    }
    #[test]
    fn early_data_goes_in_the_header_and_leaves_the_path_bare() {
        let s = crate::link::parse_link(
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&path=%2Fray%3Fed%3D2048&security=tls&host=cdn.example.com#t",
        )
        .expect("a server");
        assert_eq!(s.path, "/ray");
        assert_eq!(s.ed, 2048);
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, false, false).unwrap();
        let ws = &cfg["outbounds"][0]["transport"];
        assert_eq!(ws["path"], "/ray");
        assert_eq!(ws["max_early_data"], 2048);
        assert_eq!(ws["early_data_header_name"], "Sec-WebSocket-Protocol");
    }

    #[test]
    fn a_link_without_early_data_sends_none() {
        let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        let ws = &cfg["outbounds"][0]["transport"];
        assert_eq!(ws["path"], "/ws");
        assert!(ws.get("max_early_data").is_none());
        assert!(ws.get("early_data_header_name").is_none());
    }

    #[test]
    fn a_path_that_still_carries_early_data_is_split_at_build_time() {
        // a server stored before this change keeps the query in its path
        let mut s = srv();
        s.path = "/ray?ed=2048".into();
        s.ed = 0;
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, false, false).unwrap();
        let ws = &cfg["outbounds"][0]["transport"];
        assert_eq!(ws["path"], "/ray");
        assert_eq!(ws["max_early_data"], 2048);
    }

    #[test]
    fn early_data_is_split_off_the_path() {
        assert_eq!(crate::link::split_early_data("/ray?ed=2048"), ("/ray".to_string(), 2048));
        assert_eq!(crate::link::split_early_data("/ws"), ("/ws".to_string(), 0));
        assert_eq!(crate::link::split_early_data(""), (String::new(), 0));
        assert_eq!(crate::link::split_early_data("/ray?ed=abc"), ("/ray".to_string(), 0));
    }

    #[test]
    fn the_server_address_is_kept_out_of_the_tunnel_itself() {
        let mut s = srv();
        s.address = "104.26.15.217".into();
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(
            cfg["inbounds"][0]["route_exclude_address"][0],
            "104.26.15.217/32"
        );
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert_eq!(rules[0]["ip_cidr"][0], "104.26.15.217/32");
        assert_eq!(rules[0]["outbound"], "direct");
        // the private-range rule is still there, right after it
        assert_eq!(rules[1]["ip_is_private"], true);
        // and auto-detection stays on top of the explicit exclusion
        assert_eq!(cfg["route"]["auto_detect_interface"], true);
    }

    #[test]
    fn an_ipv6_server_is_excluded_as_a_single_address() {
        let mut s = srv();
        s.address = "2606:4700::1".into();
        let cfg = build_config(&s, &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(
            cfg["inbounds"][0]["route_exclude_address"][0],
            "2606:4700::1/128"
        );
    }

    #[test]
    fn a_server_given_by_name_excludes_nothing_and_still_relies_on_detection() {
        let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert!(cfg["inbounds"][0].get("route_exclude_address").is_none());
        assert_eq!(cfg["route"]["auto_detect_interface"], true);
    }
    #[test]
    fn the_core_logs_only_the_important_things_by_default() {
        let cfg = build_config(&srv(), &crate::dns::Resolver::Automatic, false, false).unwrap();
        assert_eq!(cfg["log"]["level"], "warn");
        let mut on = cfg.clone();
        set_log_level(&mut on, true);
        assert_eq!(on["log"]["level"], "info");
        set_log_level(&mut on, false);
        assert_eq!(on["log"]["level"], "warn");
    }

    #[test]
    fn the_lookup_is_capped_and_still_pins_when_it_answers() {
        let mut s = srv();
        s.address = "localhost".into();
        let pinned = pin_dial_within(&s, std::time::Duration::from_secs(2));
        let (p, note) = (pinned.srv, pinned.note);
        assert_eq!(p.address, "127.0.0.1");
        assert!(note.contains("localhost"), "{note}");
    }

    /// The two DNS addresses from Settings, in the config: when they are set the
    /// server's name is resolved through them, and the DoH entry is not written.
    #[test]
    fn the_dns_pair_takes_the_server_name_entry_when_it_is_set() {
        let mut server = srv();
        server.address = "gr6.example.com".to_string();
        let opts = crate::dns::DnsOpts {
            udp: false,
            doh_ip: Some("1.1.1.1".to_string()),
            h3: false,
            fakeip: false,
            server_dns: crate::dns::ServerDns::new("8.8.8.8", "1.1.1.1"),
            doh_failed: false,
        };
        let cfg = build_config_opts(
            &server,
            &crate::dns::Resolver::Cloudflare,
            false,
            false,
            &RouteOpts::current(),
            &opts,
        )
        .expect("the config builds");
        let servers = cfg["dns"]["servers"].as_array().unwrap();
        let entry = servers
            .iter()
            .find(|s| s["tag"] == json!("server_name"))
            .expect("the server's name has a resolver entry");
        assert_eq!(entry["type"], json!("tcp"), "{entry}");
        assert_eq!(entry["server"], json!("8.8.8.8"), "the primary is the one used: {entry}");
        assert!(
            entry.get("detour").is_none(),
            "a query that happens before the tunnel cannot go through it: {entry}"
        );
        let second = servers
            .iter()
            .find(|s| s["tag"] == json!("server_name_secondary"))
            .expect("the secondary is written too");
        assert_eq!(second["server"], json!("1.1.1.1"), "{second}");
        assert!(
            !servers.iter().any(|s| s["tag"] == json!("server_name") && s["type"] == json!("https")),
            "the DoH entry gives way to his pair: {servers:?}"
        );
        assert_eq!(cfg["outbounds"][0]["domain_resolver"], json!("server_name"));
    }

    /// And when the two fields are empty, the entry is exactly the DoH one it
    /// was: the pair changes nothing until he types something.
    #[test]
    fn an_empty_pair_leaves_the_doh_entry_exactly_as_it_was() {
        let mut server = srv();
        server.address = "gr6.example.com".to_string();
        let opts = crate::dns::DnsOpts {
            udp: false,
            doh_ip: Some("1.1.1.1".to_string()),
            h3: false,
            fakeip: false,
            server_dns: Default::default(),
            doh_failed: false,
        };
        let cfg = build_config_opts(
            &server,
            &crate::dns::Resolver::Cloudflare,
            false,
            false,
            &RouteOpts::current(),
            &opts,
        )
        .expect("the config builds");
        let servers = cfg["dns"]["servers"].as_array().unwrap();
        let entry = servers
            .iter()
            .find(|s| s["tag"] == json!("server_name"))
            .expect("the DoH entry is still there");
        assert_eq!(entry["type"], json!("https"), "{entry}");
        assert_eq!(entry["server"], json!("1.1.1.1"), "{entry}");
        assert_eq!(entry["tls"]["server_name"], json!("cloudflare-dns.com"), "{entry}");
        assert!(
            !servers.iter().any(|s| s["tag"] == json!("server_name_secondary")),
            "nothing of his is added when he set nothing: {servers:?}"
        );
    }

    /// An address that is not a name is not a lookup, and it is not a dead name
    /// either: nothing is asked, and the sentence is about the link.
    #[test]
    fn an_address_that_is_not_a_name_says_so_and_asks_nobody() {
        for bad in ["", "gr6..example.com", "exa mple", "-gr6.example.com", "gr6.example.com-"] {
            let p = name_problem(bad).unwrap_or_else(|| panic!("{bad:?} was accepted as a name"));
            assert!(
                !p.contains("does not exist"),
                "an address that is not a name is not a dead name: {p}"
            );
            assert!(
                !p.to_lowercase().contains("resolver in settings"),
                "the sentence must not send him to a setting that cannot fix the link: {p}"
            );
        }
        // and the names that are names are left alone
        for good in ["gr6.example.com", "example.com.", "a-b.example", "xn--80ak6aa92e.example"] {
            assert!(name_problem(good).is_none(), "{good} is a name a resolver can be asked about");
        }
        // the empty address keeps its own sentence
        assert!(name_problem("").unwrap().contains("no address"));
        // and the lookup path refuses before anything is asked: a name that is
        // not a name never reaches a resolver, so the failure cannot be reported
        // as one the network gave
        let srv = Server { address: "gr6..example.com".into(), port: 443, ..Default::default() };
        let pinned = pin_dial_within(&srv, std::time::Duration::from_millis(50));
        match pinned.why {
            Some(Why::BadAddress(p)) => assert!(p.contains("gr6..example.com"), "{p}"),
            other => panic!("a malformed address was reported as {other:?}"),
        }
    }

    /// A DoH server this machine cannot reach does not refuse the connect: the
    /// attempt asks the machine's own resolver instead, and says so in one line.
    ///
    /// The old shape refused here with "Change the resolver in Settings", which
    /// on his network is the refusal that made a working browser and a dead
    /// tunnel at the same time.
    #[test]
    fn a_doh_that_failed_falls_back_to_the_machines_own_resolver() {
        let mut server = srv();
        server.address = "gr6.example.com".to_string();
        let opts = crate::dns::DnsOpts {
            udp: false,
            doh_ip: None,
            h3: false,
            fakeip: false,
            server_dns: Default::default(),
            doh_failed: true,
        };
        let cfg = build_config_opts(
            &server,
            &crate::dns::Resolver::Cloudflare,
            false,
            false,
            &RouteOpts::current(),
            &opts,
        )
        .expect("a DoH failure does not refuse the config");
        let servers = cfg["dns"]["servers"].as_array().unwrap();
        let remote = servers
            .iter()
            .find(|s| s["tag"] == json!("remote"))
            .expect("there is still a resolver for names");
        assert_eq!(remote["type"], json!("local"), "this attempt asks the machine: {remote}");
        assert!(
            !servers.iter().any(|s| s["type"] == json!("https")),
            "the DoH entry is not written when it could not be reached: {servers:?}"
        );
        assert_eq!(cfg["dns"]["final"], json!("remote"));
    }
}
