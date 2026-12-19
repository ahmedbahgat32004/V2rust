//! The durable store: everything that survives a restart, in one place, with the rules
//! that keep a store written by an older build readable.
//!
//! The app writes this as JSON and seals it with the device key before it reaches the
//! disk; this module owns the JSON half only, so it compiles and tests on the host with
//! no Android, no egui and no keystore.
//!
//! Two rules carry the migrations:
//!
//! * every struct here is `#[serde(default)]` at the container level, so a field that did
//!   not exist when a blob was written takes its default instead of failing the parse. A
//!   missing field must never cost the user their nodes: a parse that fails takes the whole
//!   `Settings` down with it, and 0.1.1 lost a store exactly that way when `groups` was
//!   added without a default behind it.
//! * `version` is written on every save. A build that finds a newer store still reads what
//!   it recognises, for the same reason: unknown fields are ignored, absent ones default.
//!
//! A blob that cannot be parsed at all is the caller's problem, and the caller keeps it
//! aside instead of overwriting it.

use serde::{Deserialize, Serialize};

/// Bumped when a field's meaning changes. Adding a field does not need a bump, because the
/// default rule already covers it; this exists so a future change that cannot be read by an
/// older build has a marker to look for.
pub const STORE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Server {
    pub name: String,
    pub address: String,
    pub protocol: String,
    pub raw: String,
    /// Measured through the core, in milliseconds. Zero means not tested yet. It is
    /// never stored: a probe result is live state, and writing the store on every
    /// result would put a keystore round trip on the drawing thread.
    #[serde(skip)]
    pub latency: u32,
    /// The subscription this node came from, or None for a node added by hand.
    pub group: Option<u32>,
    /// A node the user edited: a refresh never overwrites it and removing its group
    /// never deletes it.
    pub pinned: bool,
}

/// One subscription the user added: a named group with its own refresh time and the
/// account line its provider reports.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub url: String,
    /// Unix seconds of the last successful refresh; 0 means it never succeeded.
    pub refreshed_at: u64,
    pub upload: i64,
    pub download: i64,
    pub total: i64,
    pub expire: i64,
    /// How many lines the last payload carried that this core cannot run.
    pub unsupported: u32,
    /// The last failure, shown under the group instead of replacing its nodes.
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// 0 dark, 1 light, 2 follow the device.
    pub theme: u8,
    pub selected: usize,
    pub servers: Vec<Server>,
    /// Off by default: the tunnel refuses IPv6 unless this is on.
    pub ipv6: bool,
    /// Index into UI_SCALES.
    pub scale: u8,
    /// Colour overrides by palette key, as [r, g, b, a]. Empty means the theme defaults.
    pub colors: std::collections::BTreeMap<String, [u8; 4]>,
    /// Subscriptions the user added, each with its own nodes and refresh time.
    pub groups: Vec<Group>,
    /// How old a group may get before opening the app refreshes it.
    pub refresh_hours: u8,
    /// Unix seconds when the always-on banner was dismissed; it returns after seven days.
    pub guard_dismissed_at: i64,
    /// Which apps the tunnel carries: 0 every app, 1 every app except the listed ones,
    /// 2 only the listed ones. A store written before this field existed reads as 0, which
    /// is the behaviour every build up to 0.1.4 had, so an upgrade never starts filtering
    /// traffic behind the user's back.
    pub per_app_mode: u8,
    /// Package names the mode applies to. Empty with mode 0 is every app.
    pub per_app: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            selected: 0,
            servers: Vec::new(),
            ipv6: false,
            scale: 1,
            colors: std::collections::BTreeMap::new(),
            groups: Vec::new(),
            refresh_hours: 12,
            guard_dismissed_at: 0,
            per_app_mode: 0,
            per_app: Vec::new(),
        }
    }
}

/// Drops the stored selection down to the apps the phone still has, and puts the mode back to
/// all apps when "only" mode is left with nothing chosen. The second half matters as much as
/// the first: a screen that lists nothing while saying "only the chosen apps pass" is the one
/// state where the sentence and the tunnel can disagree, so the housekeeping that empties the
/// list also ends the mode that needs contents.
pub fn prune_per_app(settings: &mut Settings, installed: &[String]) -> bool {
    let mode_before = settings.per_app_mode;
    let len_before = settings.per_app.len();
    settings.per_app.retain(|name| installed.iter().any(|package| package == name));
    if settings.per_app_mode == 2 && settings.per_app.is_empty() {
        settings.per_app_mode = 0;
    }
    settings.per_app_mode != mode_before || settings.per_app.len() != len_before
}

/// The plaintext the caller seals. `version` is stamped here rather than kept on
/// `Settings`: it describes the file, not the running state.
pub fn encode(settings: &Settings) -> Option<String> {
    let mut value = serde_json::to_value(settings).ok()?;
    value
        .as_object_mut()?
        .insert("version".into(), serde_json::json!(STORE_VERSION));
    serde_json::to_string(&value).ok()
}

/// The settings a stored blob carries, or None when it is not readable at all.
pub fn decode(text: &str) -> Option<Settings> {
    serde_json::from_str::<Settings>(text).ok()
}

/// The version a blob was written with. 1 for a blob written before the field existed.
/// Read by the tests today, and the marker a migration will look for when a change cannot
/// be read by an older build.
#[cfg_attr(not(test), allow(dead_code))]
pub fn version_of(text: &str) -> u32 {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|value| value.get("version").and_then(|v| v.as_u64()))
        .map(|v| v as u32)
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0.1.0's file, as that build wrote it: no groups, no refresh_hours, no guard field,
    /// and servers without the group and pinned keys that came later.
    const V010: &str = r#"{"theme":0,"ipv6":false,"scale":1,"colors":{},
        "selected":0,
        "servers":[{"name":"Amsterdam","address":"ams.example:443","protocol":"VLESS",
                    "raw":"vless://11111111-2222-3333-4444-555555555555@ams.example:443#AMS"}]}"#;

    /// 0.1.1's file: the subscription's nodes were stored, the subscription itself was not.
    const V011: &str = r#"{"theme":1,"ipv6":true,"scale":2,"colors":{"connected":[1,2,3,4]},
        "selected":1,
        "servers":[
          {"name":"CI relay","address":"10.0.2.2:8443","protocol":"VLESS",
           "raw":"vless://11111111-2222-3333-4444-555555555555@10.0.2.2:8443?type=tcp#CI"},
          {"name":"Node 2","address":"n2.example:443","protocol":"VMess",
           "raw":"vmess://eyJhZGQiOiJuMi5leGFtcGxlIn0="}]}"#;

    /// 0.1.2's file: the group row and the node that names it.
    const V012: &str = r#"{"theme":0,"ipv6":false,"scale":1,"colors":{},
        "selected":0,
        "servers":[{"name":"Node A","address":"a.example:443","protocol":"VLESS",
                    "raw":"vless://aaaa@a.example:443#A","group":7,"pinned":true}],
        "groups":[{"id":7,"name":"Provider","url":"https://provider.example/sub?token=x",
                   "refreshed_at":1766000000,"upload":10,"download":20,"total":100,
                   "expire":1769000000,"unsupported":0,"error":null}],
        "refresh_hours":6,"guard_dismissed_at":1766100000}"#;

    /// 0.1.4's file, exactly as that build wrote it: no per-app field exists yet.
    const V014: &str = r#"{"version":2,"theme":0,"ipv6":false,"scale":1,"colors":{},
        "selected":0,
        "servers":[{"name":"CI relay","address":"10.0.2.2:8443","protocol":"VLESS",
                    "raw":"vless://11111111-2222-3333-4444-555555555555@10.0.2.2:8443?type=tcp#CI",
                    "group":null,"pinned":false}],
        "groups":[],"refresh_hours":12,"guard_dismissed_at":0}"#;

    /// The upgrade rule, as a test rather than as a default in a struct: a store written by
    /// 0.1.4 must read as "every app", or a build that arrives with per-app routing would
    /// start filtering traffic the person never asked it to filter.
    #[test]
    fn a_store_from_0_1_4_routes_every_app() {
        let settings = decode(V014).expect("0.1.4's file must load");
        assert_eq!(settings.per_app_mode, 0, "an upgrade must not start filtering apps");
        assert!(settings.per_app.is_empty(), "no app can be pre-selected by a build that never had the field");
        assert_eq!(settings.servers.len(), 1, "and the rest of the store is untouched");
    }

    #[test]
    fn the_prune_that_empties_an_only_list_puts_the_mode_back_to_all_apps() {
        let mut settings = Settings::default();
        settings.per_app_mode = 2;
        settings.per_app = vec!["com.gone.app".to_string()];
        let installed = vec!["com.android.settings".to_string()];
        assert!(prune_per_app(&mut settings, &installed), "the prune changed the state");
        assert!(settings.per_app.is_empty(), "the uninstalled package is dropped");
        assert_eq!(settings.per_app_mode, 0, "an only list with nothing in it is no longer a mode");
    }

    #[test]
    fn the_prune_keeps_an_only_list_that_still_has_an_app() {
        let mut settings = Settings::default();
        settings.per_app_mode = 2;
        settings.per_app = vec!["com.android.settings".to_string(), "com.gone.app".to_string()];
        let installed = vec!["com.android.settings".to_string()];
        assert!(prune_per_app(&mut settings, &installed));
        assert_eq!(settings.per_app, vec!["com.android.settings".to_string()]);
        assert_eq!(settings.per_app_mode, 2, "a list that still has an app keeps its mode");
    }

    #[test]
    fn the_prune_leaves_an_empty_exclude_list_alone() {
        // Excluding nothing means everything passes, which is what the screen says, so the
        // mode is honest and the prune has nothing to fix.
        let mut settings = Settings::default();
        settings.per_app_mode = 1;
        assert!(!prune_per_app(&mut settings, &["com.android.settings".to_string()]));
        assert_eq!(settings.per_app_mode, 1);
    }

    #[test]
    fn a_store_from_0_1_0_keeps_its_servers() {
        let settings = decode(V010).expect("0.1.0's file must still load");
        assert_eq!(settings.servers.len(), 1);
        assert_eq!(settings.servers[0].raw, "vless://11111111-2222-3333-4444-555555555555@ams.example:443#AMS");
        assert!(settings.groups.is_empty());
        assert_eq!(settings.refresh_hours, 12, "the field 0.1.0 never wrote takes its default");
        assert_eq!(settings.guard_dismissed_at, 0);
    }

    #[test]
    fn a_store_from_0_1_1_keeps_its_nodes() {
        let settings = decode(V011).expect("0.1.1's file must still load");
        assert_eq!(settings.servers.len(), 2);
        assert_eq!(settings.theme, 1);
        assert_eq!(settings.scale, 2);
        assert!(settings.ipv6);
        assert_eq!(settings.colors["connected"], [1, 2, 3, 4]);
        assert_eq!(settings.selected, 1);
    }

    /// The point of the whole exercise: the subscription written by 0.1.2 is still a
    /// subscription after a load, URL, refresh time and the node that names it included.
    #[test]
    fn a_subscription_written_by_0_1_2_survives_the_load() {
        let settings = decode(V012).expect("0.1.2's file must load");
        assert_eq!(settings.groups.len(), 1);
        let group = &settings.groups[0];
        assert_eq!(group.id, 7);
        assert_eq!(group.url, "https://provider.example/sub?token=x");
        assert_eq!(group.refreshed_at, 1766000000);
        assert_eq!(group.total, 100);
        assert_eq!(settings.servers.len(), 1);
        assert_eq!(settings.servers[0].group, Some(7), "the node still names its group");
        assert!(settings.servers[0].pinned);
        assert_eq!(settings.refresh_hours, 6);
        assert_eq!(settings.guard_dismissed_at, 1766100000);
    }

    #[test]
    fn a_save_round_trips_every_field_it_stores() {
        let settings = decode(V012).unwrap();
        let text = encode(&settings).expect("encode");
        assert_eq!(version_of(&text), STORE_VERSION);
        let back = decode(&text).expect("what encode wrote, decode must read");
        assert_eq!(back.groups.len(), 1);
        assert_eq!(back.groups[0].url, settings.groups[0].url);
        assert_eq!(back.servers[0].raw, settings.servers[0].raw);
        assert_eq!(back.servers[0].group, Some(7));
        assert_eq!(back.refresh_hours, 6);
        assert_eq!(back.guard_dismissed_at, settings.guard_dismissed_at);
        assert_eq!(back.colors, settings.colors);
    }

    /// The probe result is live state and must not reach the disk.
    #[test]
    fn a_measured_latency_is_not_stored() {
        let mut settings = Settings::default();
        settings.servers.push(Server {
            name: "n".into(),
            address: "n.example:443".into(),
            protocol: "VLESS".into(),
            raw: "vless://a@n.example:443#n".into(),
            latency: 137,
            group: None,
            pinned: false,
        });
        let text = encode(&settings).unwrap();
        assert!(!text.contains("latency"), "the store carries no probe result");
        assert_eq!(decode(&text).unwrap().servers[0].latency, 0);
    }

    /// A newer build's file still loads what this one knows, and the caller is told which
    /// version it came from.
    #[test]
    fn a_newer_store_loads_what_this_build_knows() {
        let text = r#"{"version":9,"theme":2,"ipv6":false,"scale":1,"colors":{},
            "selected":0,"servers":[],"groups":[],"refresh_hours":3,
            "guard_dismissed_at":0,"something_new":{"a":1}}"#;
        assert_eq!(version_of(text), 9);
        let settings = decode(text).expect("an unknown field must not fail the load");
        assert_eq!(settings.theme, 2);
        assert_eq!(settings.refresh_hours, 3);
    }

    #[test]
    fn a_blob_that_is_not_a_store_is_refused_rather_than_guessed() {
        assert!(decode("not json at all").is_none());
        assert!(decode("").is_none());
        assert!(decode("[1,2,3]").is_none());
    }
}
