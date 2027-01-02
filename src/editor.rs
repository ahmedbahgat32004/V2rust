//! What the server editor asks for, per protocol.
//!
//! The form used to have one field called "UUID / password" bound to the uuid,
//! and the save wrote the uuid and nothing else. A trojan server keeps its
//! secret in `password`, so a trojan server opened in the editor showed an empty
//! field and a trojan server saved from it had no password at all - it looked
//! edited and connected nowhere. The label, the value the field holds and the
//! field the save writes now come from one place, so they cannot disagree.

use crate::link::Server;

/// Which secret a protocol keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    /// vless and vmess: the id in `uuid`.
    Uuid,
    /// trojan: the password in `password`.
    Password,
    /// shadowsocks: a method and a password, two fields that belong together.
    MethodAndPassword,
}

/// The secret a protocol keeps, from the protocol name a link or the store
/// carries. Anything unknown is treated as a uuid, which is what the two
/// most-used protocols keep.
pub fn secret(protocol: &str) -> Secret {
    match protocol.trim().to_ascii_lowercase().as_str() {
        "trojan" => Secret::Password,
        "shadowsocks" | "ss" => Secret::MethodAndPassword,
        _ => Secret::Uuid,
    }
}

/// The label over the field, as the window shows it.
pub fn label(protocol: &str) -> &'static str {
    match secret(protocol) {
        Secret::Uuid => "UUID",
        Secret::Password | Secret::MethodAndPassword => "Password",
    }
}

/// The hint under the field, in the editor's own voice.
///
/// Through `tr_any` rather than left English: the window shapes what this
/// returns, and a hint that only some protocols have a table entry for is a field
/// that explains itself in Arabic for vless and in English for trojan. The
/// protocol's own words - UUID, TLS, SNI, ALPN, Multiplexing - stay Latin on
/// purpose: they are the names the core and the link use, not words to translate.
pub fn hint(protocol: &str) -> &'static str {
    crate::lang::tr_any(match secret(protocol) {
        Secret::Uuid => "the id from your config",
        Secret::Password => "the password from your config",
        Secret::MethodAndPassword => "the password from your config",
    })
}

/// Whether this protocol also needs the shadowsocks method beside the password.
pub fn needs_method(protocol: &str) -> bool {
    secret(protocol) == Secret::MethodAndPassword
}

/// What the editor's secret field holds when this server is opened.
pub fn load(s: &Server) -> String {
    match secret(&s.protocol) {
        Secret::Uuid => s.uuid.clone(),
        Secret::Password | Secret::MethodAndPassword => s.password.clone(),
    }
}

/// Write the editor's secret field back. Only the field this protocol keeps is
/// touched: a uuid left over from another protocol is not the secret here, and
/// writing it would put a value in a field the core ignores.
pub fn store(s: &mut Server, value: &str) {
    match secret(&s.protocol) {
        Secret::Uuid => s.uuid = value.to_string(),
        Secret::Password | Secret::MethodAndPassword => s.password = value.to_string(),
    }
}


/// One row the editor can show. The protocol decides which of these exist, in
/// this order, and nothing else does: a trojan server has no uuid row, a
/// shadowsocks server has no transport or TLS row, and a vmess server has the
/// alterId and the vmess cipher that the others do not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Name,
    Address,
    Port,
    Uuid,
    Password,
    Method,
    /// The SIP003 plugin a shadowsocks stream is wrapped in, by name.
    Plugin,
    /// The plugin's own options, as the one string the core parses.
    PluginOpts,
    Flow,
    AlterId,
    Transport,
    ServiceName,
    Path,
    HostHeader,
    Tls,
    Sni,
    Fingerprint,
    Alpn,
    /// Several streams over one tunnel connection.
    Mux,
    /// Split the TLS handshake across packets.
    Fragment,
}

const ADDRESS: [Row; 3] = [Row::Name, Row::Address, Row::Port];
const TRANSPORT: [Row; 4] = [Row::Transport, Row::ServiceName, Row::Path, Row::HostHeader];
const TLS: [Row; 4] = [Row::Tls, Row::Sni, Row::Fingerprint, Row::Alpn];

/// The rows a protocol's editor shows, in the order they appear. This is the
/// whole mapping: the form walks it, and a field that is not here is not drawn
/// and is cleared on save, so a value from another protocol cannot survive in a
/// server it does not belong to.
pub fn rows(protocol: &str) -> Vec<Row> {
    let mut out = ADDRESS.to_vec();
    match secret(protocol) {
        Secret::Uuid => {
            out.push(Row::Uuid);
            if protocol.trim().eq_ignore_ascii_case("vless") {
                out.push(Row::Flow);
            }
            if protocol.trim().eq_ignore_ascii_case("vmess") {
                out.push(Row::AlterId);
            }
        }
        Secret::Password => out.push(Row::Password),
        Secret::MethodAndPassword => {
            out.push(Row::Method);
            out.push(Row::Password);
            // shadowsocks carries no transport or TLS block of its own, but it
            // can carry both inside a plugin: the plugin row is where that
            // server's WebSocket, Host header and TLS are written, and the
            // options row is the plugin's own string
            out.push(Row::Plugin);
            out.push(Row::PluginOpts);
            // and it does carry mux: the core allows it on all four protocols
            if mux_allowed(protocol) {
                out.push(Row::Mux);
            }
            return out;
        }
    }
    out.extend_from_slice(&TRANSPORT);
    out.extend_from_slice(&TLS);
    if mux_allowed(protocol) {
        // the two switches that are about how the tunnel carries streams
        // rather than about the connection itself
        out.push(Row::Mux);
        out.push(Row::Fragment);
    }
    out
}

/// Whether the bundled core can carry multiplexing for this protocol.
///
/// One rule, in one place: `vpn::check_supported` refuses mux on anything but
/// these four, so the row is shown for exactly these four. A row that offered
/// mux to a protocol the core refuses would be a form that builds a server the
/// next connect rejects.
pub fn mux_allowed(protocol: &str) -> bool {
    matches!(
        protocol.trim().to_ascii_lowercase().as_str(),
        "vless" | "vmess" | "trojan" | "shadowsocks"
    )
}

/// Whether a protocol's editor shows this row.
pub fn shows(protocol: &str, row: Row) -> bool {
    rows(protocol).contains(&row)
}

/// The label over a row, as the window shows it.
///
/// The same rule as the hint: the window's word for it, and the protocol's own
/// vocabulary stays Latin because it is what the link and the core call the
/// field.
pub fn row_label(row: Row) -> &'static str {
    crate::lang::tr_any(match row {
        Row::Name => "Name",
        Row::Address => "Address",
        Row::Port => "Port",
        Row::Uuid => "UUID",
        Row::Password => "Password",
        Row::Method => "Method",
        Row::Plugin => "Plugin",
        Row::PluginOpts => "Plugin options",
        Row::Flow => "Flow",
        Row::AlterId => "Alter ID",
        Row::Mux => "Multiplexing",
        Row::Fragment => "Fragment the TLS handshake",
        Row::Transport => "Transport",
        Row::ServiceName => "Service name",
        Row::Path => "Path",
        Row::HostHeader => "Host header",
        Row::Tls => "TLS",
        Row::Sni => "SNI",
        Row::Fingerprint => "Fingerprint",
        Row::Alpn => "ALPN",
    })
}

/// Clear every value this protocol does not use. A trojan server that somehow
/// holds a uuid loses it on save: the next person to open the file should not
/// find a secret in a field the protocol ignores, and the core should not be
/// handed one either.
pub fn clear_unused(s: &mut Server) {
    let protocol = s.protocol.clone();
    if !shows(&protocol, Row::Uuid) {
        s.uuid.clear();
    }
    if !shows(&protocol, Row::Password) {
        s.password.clear();
    }
    if !shows(&protocol, Row::Method) {
        s.method.clear();
    }
    if !shows(&protocol, Row::Plugin) {
        s.plugin.clear();
        s.plugin_opts.clear();
    }
    if !shows(&protocol, Row::Flow) {
        s.flow.clear();
    }
    if !shows(&protocol, Row::AlterId) {
        s.alter_id = 0;
    }
    if !shows(&protocol, Row::Transport) {
        // the app's own defaults, not empty strings: the config builder writes
        // "tcp" when the network is empty anyway, and a file that says what the
        // app means is easier to read than one that says nothing
        s.network = "tcp".to_string();
        s.path.clear();
        s.host.clear();
        s.service_name.clear();
        s.ed = 0;
    }
    if !shows(&protocol, Row::Tls) {
        s.security = "none".to_string();
        s.sni.clear();
        s.fingerprint.clear();
        s.alpn.clear();
    }
    if !shows(&protocol, Row::Mux) {
        s.mux = false;
    }
    if !shows(&protocol, Row::Fragment) {
        s.fragment = false;
    }
}

/// Which role the colour editor is editing, and the only thing that decides it.
///
/// One owner, because two made the bug he hit: the panel remembered the role it
/// last edited and preferred it to the row he had just pressed, so pressing B
/// while A was open sent the edit to A. The selected row is the target, full
/// stop; the group's first role is what shows before he has picked anything, so
/// the panel is never empty.
pub fn panel_role(pick: Option<&str>, group_first: &str) -> String {
    pick.filter(|r| !r.trim().is_empty())
        .unwrap_or(group_first)
        .to_string()
}

/// What the form cannot save without: the secret this protocol keeps.
///
/// A trojan server saved with an empty password is a server that cannot
/// connect, and the form used to allow exactly that - the field shows a
/// hint, the hint looks like a value, and Save wrote an empty password.
/// Returns the label of the field that is missing, or None when it is there.
pub fn missing_secret(protocol: &str, shown: &str) -> Option<&'static str> {
    if shown.trim().is_empty() {
        Some(label(protocol))
    } else {
        None
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn trojan() -> Server {
        Server {
            protocol: "trojan".into(),
            address: "ams1.example.com".into(),
            port: 443,
            password: "the-real-secret".into(),
            ..Default::default()
        }
    }


    /// Each protocol's form is exactly the rows its type needs, and nothing
    /// from another type leaks in.
    #[test]
    fn each_protocol_shows_exactly_its_own_rows() {
        use Row::*;
        assert_eq!(
            rows("vless"),
            vec![Name, Address, Port, Uuid, Flow, Transport, ServiceName, Path, HostHeader, Tls, Sni, Fingerprint, Alpn, Mux, Fragment]
        );
        assert_eq!(
            rows("vmess"),
            vec![Name, Address, Port, Uuid, AlterId, Transport, ServiceName, Path, HostHeader, Tls, Sni, Fingerprint, Alpn, Mux, Fragment]
        );
        assert_eq!(
            rows("trojan"),
            vec![Name, Address, Port, Password, Transport, ServiceName, Path, HostHeader, Tls, Sni, Fingerprint, Alpn, Mux, Fragment]
        );
        assert_eq!(
            rows("shadowsocks"),
            vec![Name, Address, Port, Method, Password, Plugin, PluginOpts, Mux]
        );
        // the three that must never appear where they do not belong
        assert!(!shows("trojan", Uuid));
        assert!(!shows("trojan", Flow));
        assert!(!shows("trojan", AlterId));
        assert!(!shows("shadowsocks", Tls));
        assert!(!shows("shadowsocks", Transport));
        assert!(!shows("vless", Password));
    }

    /// A trojan server that somehow carries a uuid loses it on save, and a
    /// shadowsocks server loses the transport and TLS block it cannot use.
    #[test]
    fn saving_clears_what_the_protocol_does_not_use() {
        let mut t = Server {
            protocol: "trojan".into(),
            uuid: "stale-uuid".into(),
            password: "keep-me".into(),
            flow: "xtls-rprx-vision".into(),
            alter_id: 64,
            ..Default::default()
        };
        clear_unused(&mut t);
        assert_eq!(t.uuid, "");
        assert_eq!(t.flow, "");
        assert_eq!(t.alter_id, 0);
        assert_eq!(t.password, "keep-me");

        let mut ss = Server {
            protocol: "shadowsocks".into(),
            method: "aes-256-gcm".into(),
            password: "ss-secret".into(),
            network: "ws".into(),
            security: "tls".into(),
            sni: "x.example.com".into(),
            ..Default::default()
        };
        clear_unused(&mut ss);
        assert_eq!(ss.network, "tcp", "the app's default, not a leftover ws");
        assert_eq!(ss.security, "none");
        assert_eq!(ss.sni, "");
        assert_eq!(ss.method, "aes-256-gcm");
        assert_eq!(ss.password, "ss-secret");
    }

    /// What the hand-placed form had, written down, so the table can answer
    /// "what did the old form have that this one does not".
    ///
    /// The form was converted to a table and mux and fragment fell out of it:
    /// the rows were gone, and worse, the save still wrote `cand.mux =
    /// self.edit_mux` from a control that no longer existed, so every save
    /// turned multiplexing off on a server that had it. This list is the old
    /// form's fields, and the test fails if the table cannot reach one of them.
    #[test]
    fn the_table_covers_every_field_the_old_form_had() {
        // the field names the pre-1.169 dialog placed by hand, and the row that
        // has to carry each one now
        let old_form: [(&str, Row); 20] = [
            ("edit_name", Row::Name),
            ("edit_addr", Row::Address),
            ("edit_port", Row::Port),
            ("edit_uuid", Row::Uuid),
            ("edit_method", Row::Method),
            ("edit_flow", Row::Flow),
            ("edit_alter", Row::AlterId),
            ("edit_network", Row::Transport),
            ("edit_service", Row::ServiceName),
            ("edit_path", Row::Path),
            ("edit_host", Row::HostHeader),
            ("edit_security", Row::Tls),
            ("edit_sni", Row::Sni),
            ("edit_fp", Row::Fingerprint),
            ("edit_alpn", Row::Alpn),
            // the two the plugin adds, which have no row of their own on any
            // other protocol
            ("edit_plugin", Row::Plugin),
            ("edit_plugin_opts", Row::PluginOpts),
            ("edit_mux", Row::Mux),
            ("edit_fragment", Row::Fragment),
            // the secret field itself is a row per protocol, and every protocol
            // has one of the two
            ("edit_uuid", Row::Password),
        ];
        for (field, row) in old_form {
            let shown_somewhere = ["vless", "vmess", "trojan", "shadowsocks"]
                .iter()
                .any(|p| super::rows(p).contains(&row));
            assert!(
                shown_somewhere,
                "{field} was on the old form and no protocol's row list reaches {row:?}"
            );
        }
        // and the two that were lost are reachable for every protocol the core
        // allows mux on
        for p in ["vless", "vmess", "trojan", "shadowsocks"] {
            assert!(super::rows(p).contains(&Row::Mux), "{p} has no mux row");
        }
        // fragment is a TLS handshake, so it is offered where there is a TLS
        // handshake to fragment: shadowsocks carries none here
        for p in ["vless", "vmess", "trojan"] {
            assert!(
                super::rows(p).contains(&Row::Fragment),
                "{p} has no fragment row"
            );
        }
        assert!(!super::rows("shadowsocks").contains(&Row::Fragment));
    }

    /// Mux and fragment survive an open-and-save, and turning them off in the
    /// form turns them off in the server.
    #[test]
    fn mux_and_fragment_survive_the_form() {
        let mut s = crate::link::parse_link(
            "trojan://hunter2@example.com:443?sni=example.com#t",
        )
        .expect("the link parses");
        s.mux = true;
        s.fragment = true;
        // what the form shows, then a save with nothing touched
        super::clear_unused(&mut s);
        assert!(s.mux, "an open-and-save turned mux off");
        assert!(s.fragment, "an open-and-save turned fragment off");
        // and the other way: the switch is a value the form writes
        s.mux = false;
        s.fragment = false;
        super::clear_unused(&mut s);
        assert!(!s.mux && !s.fragment);
    }

    /// The selected row is the target, and it is the only thing that decides it.
    ///
    /// The bug this replaces: the panel preferred the role it had last edited
    /// over the row just pressed, so pressing B while A was open edited A - the
    /// change landed on a colour he had already changed. The old function took
    /// the remembered role as an argument; there is nowhere left to pass one.
    #[test]
    fn the_selected_row_is_the_only_thing_that_decides_the_target() {
        assert_eq!(super::panel_role(Some("state_down"), "bg"), "state_down");
        assert_eq!(super::panel_role(Some("state_up"), "bg"), "state_up");
        // nothing picked yet: the group's first role, so the panel is never empty
        assert_eq!(super::panel_role(None, "bg"), "bg");
        // a stale empty string is not a role
        assert_eq!(super::panel_role(Some(""), "card"), "card");
    }

    /// The bug he hit: a trojan server saved with no password. The form has to
    /// refuse the save and name the field, and the same value has to land in
    /// `password` when it is given.
    #[test]
    fn a_server_cannot_be_saved_without_the_secret_its_protocol_keeps() {
        for p in ["vless", "vmess", "trojan", "shadowsocks"] {
            let what = missing_secret(p, "   ");
            assert!(what.is_some(), "{p} saved with an empty secret");
            let what = what.unwrap();
            assert!(!what.is_empty(), "{p} refused the save without saying which field");
        }
        assert_eq!(missing_secret("trojan", ""), Some("Password"));
        assert_eq!(missing_secret("vless", ""), Some("UUID"));
        assert_eq!(missing_secret("shadowsocks", ""), Some("Password"));
        assert_eq!(missing_secret("trojan", "hunter2"), None);
        // and the value goes where the protocol keeps it
        let mut s = crate::link::parse_link(
            "trojan://hunter2@example.com:443?sni=example.com#t",
        )
        .expect("the link parses");
        assert_eq!(s.password, "hunter2");
        super::store(&mut s, "another");
        assert_eq!(s.password, "another");
        assert!(s.uuid.is_empty(), "a trojan server kept a uuid");
    }

    /// The form asks each protocol for its own rows, and nothing more.
    #[test]
    fn each_protocol_gets_its_own_rows() {
        use super::Row::*;
        let got = |p: &str| rows(p);
        assert_eq!(got("shadowsocks").len(), 8, "shadowsocks: {:?}", got("shadowsocks"));
        assert_eq!(got("trojan").len(), 14, "trojan: {:?}", got("trojan"));
        assert_eq!(got("vless").len(), 15, "vless: {:?}", got("vless"));
        assert_eq!(got("vmess").len(), 15, "vmess: {:?}", got("vmess"));
        assert!(!got("trojan").contains(&Uuid), "trojan asked for a uuid");
        assert!(!got("shadowsocks").contains(&Tls), "shadowsocks asked for TLS");
        assert!(got("shadowsocks").contains(&Method));
        // a shadowsocks server's WebSocket, Host header and TLS come from its
        // plugin, so the two plugin rows stand where the transport and TLS rows
        // stand for the other protocols
        assert!(got("shadowsocks").contains(&Plugin));
        assert!(got("shadowsocks").contains(&PluginOpts));
        assert!(got("vless").contains(&Flow));
        assert!(got("vmess").contains(&AlterId));
        assert!(!got("trojan").contains(&Flow));
    }

    /// Every protocol, end to end: a link, through the parser, into the
    /// editor's rows, out through the save with no edit, and the server is
    /// unchanged.
    #[test]
    fn every_protocol_survives_open_and_save() {
        let links = [
            "vless://11111111-2222-3333-4444-555555555555@example.com:443?encryption=none&security=tls&sni=example.com&type=ws&path=%2Fws#v",
            "vmess://eyJhZGQiOiJleGFtcGxlLmNvbSIsInBvcnQiOiI0NDMiLCJpZCI6IjExMTExMTExLTIyMjItMzMzMy00NDQ0LTU1NTU1NTU1NTU1NSIsIm5ldCI6IndzIiwidGxzIjoidGxzIiwicHMiOiJ2bSJ9",
            "trojan://s3cret@example.com:443?sni=example.com#t",
            "ss://YWVzLTI1Ni1nY206cGFzcw==@example.com:8388#s",
        ];
        for link in links {
            let s = crate::link::parse_link(link).unwrap_or_else(|e| panic!("{link}: {e}"));
            let protocol = s.protocol.clone();
            let mut edited = s.clone();
            // what the form shows, then a save with nothing touched
            let shown = load(&edited);
            store(&mut edited, &shown);
            clear_unused(&mut edited);
            // the secret the link carried is still the secret
            assert_eq!(load(&edited), shown, "{protocol}: the secret changed on save");
            assert!(!shown.is_empty(), "{protocol}: the editor showed an empty secret");
            // and nothing the protocol does not use is left holding a value
            if !shows(&protocol, Row::Uuid) {
                assert!(edited.uuid.is_empty(), "{protocol} kept a uuid");
            }
            if !shows(&protocol, Row::Flow) {
                assert!(edited.flow.is_empty(), "{protocol} kept a flow");
            }
            if !shows(&protocol, Row::AlterId) {
                assert_eq!(edited.alter_id, 0, "{protocol} kept an alterId");
            }
            if !shows(&protocol, Row::Tls) {
                assert_eq!(edited.security, "none", "{protocol} kept TLS");
                assert!(edited.sni.is_empty(), "{protocol} kept an SNI");
            }
            // saving twice is the same as saving once
            let once = edited.clone();
            clear_unused(&mut edited);
            assert_eq!(edited, once, "{protocol}: a second save changed the server");
        }
    }

    #[test]
    fn each_protocol_asks_for_the_secret_it_keeps() {
        assert_eq!(secret("vless"), Secret::Uuid);
        assert_eq!(secret("vmess"), Secret::Uuid);
        assert_eq!(secret("trojan"), Secret::Password);
        assert_eq!(secret("shadowsocks"), Secret::MethodAndPassword);
        assert_eq!(label("vless"), "UUID");
        assert_eq!(label("trojan"), "Password");
        assert_eq!(hint("trojan"), "the password from your config");
        assert!(needs_method("shadowsocks"));
        assert!(!needs_method("trojan"));
    }

    /// The defect: a trojan server opened in the editor showed an empty field,
    /// and a save wrote the uuid it had been given and left the password alone.
    #[test]
    fn a_trojan_server_round_trips_through_the_editor_unchanged() {
        let mut s = trojan();
        let shown = load(&s);
        assert_eq!(shown, "the-real-secret", "the editor shows the password, not the uuid");
        // saved untouched
        store(&mut s, &shown);
        assert_eq!(s.password, "the-real-secret");
        assert_eq!(s.uuid, "", "the uuid stays empty: it is not this protocol's secret");
    }

    #[test]
    fn a_vless_server_still_writes_its_uuid() {
        let mut s = Server {
            protocol: "vless".into(),
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            password: "not-this-one".into(),
            ..Default::default()
        };
        assert_eq!(load(&s), "11111111-2222-3333-4444-555555555555");
        store(&mut s, "new-id");
        assert_eq!(s.uuid, "new-id");
        assert_eq!(s.password, "not-this-one", "the password is not this protocol's secret");
    }

    /// A trojan link, through the parser, into the editor and back out: the
    /// password a subscription brought survives an open-and-save with no edit.
    #[test]
    fn a_trojan_link_survives_open_and_save() {
        let link = "trojan://s3cret@ams1.example.com:443?sni=ams1.example.com#Amsterdam";
        let s = crate::link::parse_link(link).expect("the link parses");
        assert_eq!(s.protocol, "trojan");
        let mut edited = s.clone();
        let shown = load(&edited);
        assert_eq!(shown, "s3cret", "the editor shows the password the link carried");
        store(&mut edited, &shown);
        assert_eq!(edited.password, "s3cret");
        assert_eq!(edited, s, "opening and saving with no edit changes nothing");
    }
}
