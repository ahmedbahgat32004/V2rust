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
pub fn hint(protocol: &str) -> &'static str {
    match secret(protocol) {
        Secret::Uuid => "the id from your config",
        Secret::Password => "the password from your config",
        Secret::MethodAndPassword => "the password from your config",
    }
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
