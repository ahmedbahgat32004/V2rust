//! A host for the pages that draw from the library, with values a person can
//! read off a picture.
//!
//! The pages ask the window for their state through `SettingsHost`. A test has
//! no window, so this is the smallest thing that answers: real fields, a real
//! palette built the way the window builds it - the theme, then the colours set
//! by hand over it - and a couple of colours actually overridden, because a page
//! drawn over placeholders proves the drawing runs and nothing about what he
//! will see.
//!
//! Where a value does not matter to a picture it is a default and says so: the
//! busy flags, the two dialogs and the counters are here because the trait asks
//! for them, not because anything drawn reads them.

#![allow(dead_code)]

use v2rayrust::page::colours::EditorState;
use v2rayrust::page::settings::SettingsHost;
use v2rayrust::theme::Pal;

/// The colours this fixture has set by hand: two of them, so the page shows a
/// row that can be reset and a row that cannot, which is the difference the
/// page exists to show.
pub const OVERRIDDEN: [(&str, &str); 2] = [("accent", "#8ab4f8"), ("card", "#1b1b22")];

pub struct Fixture {
    /// what the page asked for, in order: a setter the picture cannot show
    /// still leaves a record
    pub calls: Vec<String>,
    pub lang: v2rayrust::lang::Lang,
    pub st: v2rayrust::store::AppState,
    pub dns_primary: String,
    pub dns_secondary: String,
    pub dns_error_primary: Option<String>,
    pub dns_error_secondary: Option<String>,
    pub resolver_input: String,
    pub dns_pair_error: Option<String>,
    pub autostart_error: Option<String>,
    pub resolver_lookup_busy: bool,
    pub resolver_answers: Option<Result<Vec<std::net::IpAddr>, String>>,
    pub notice: Option<String>,
    pub core_update: Option<String>,
    pub core_dl: Option<(u64, u64)>,
    pub ruleset_msg: Option<String>,
    pub settings_query: String,
    pub colour_view: usize,
    pub colour_group: usize,
    pub colour_pick: Option<String>,
    pub colours_open: bool,
    pub mode: v2rayrust::vpn::Mode,
    pub state: v2rayrust::session_state::SessionState,
    pub elevated: bool,
    pub ks_pending_on: bool,
    pub ks_reduced: bool,
    pub core_version: Option<String>,
    pub font_families: Vec<(String, String)>,
    pub resolver_busy: bool,
    pub core_update_busy: bool,
    pub ruleset_busy: bool,
    pub ks_in_force: bool,
    pub arm_server: Option<v2rayrust::link::Server>,
}

impl Default for Fixture {
    fn default() -> Self {
        Fixture {
            calls: Vec::new(),
            lang: Default::default(),
            st: Default::default(),
            dns_primary: String::new(),
            dns_secondary: String::new(),
            dns_error_primary: None,
            dns_error_secondary: None,
            resolver_input: String::new(),
            dns_pair_error: None,
            autostart_error: None,
            resolver_lookup_busy: false,
            resolver_answers: None,
            notice: None,
            core_update: None,
            core_dl: None,
            ruleset_msg: None,
            settings_query: String::new(),
            colour_view: 0,
            colour_group: 0,
            colour_pick: None,
            colours_open: false,
            mode: v2rayrust::vpn::Mode::Vpn,
            state: Default::default(),
            elevated: false,
            ks_pending_on: false,
            ks_reduced: false,
            core_version: None,
            // the app always offers at least the bundled face, so a render with
            // an empty list draws a control the window never draws: the Font row
            // came back as an empty grey band and was reported as a defect in the
            // page. The harness now offers what the app offers.
            font_families: vec![(
                v2rayrust::fonts::BUNDLED.id.to_string(),
                v2rayrust::fonts::BUNDLED.label.to_string(),
            )],
            resolver_busy: false,
            core_update_busy: false,
            ruleset_busy: false,
            ks_in_force: false,
            arm_server: None,
        }
    }
}

impl Fixture {
    /// A host the way the window starts: the dark theme, two colours set by
    /// hand, and a colour picked that is not the default one, so the editor's
    /// selection row and its picker both have something to show.
    pub fn new() -> Self {
        let mut f = Fixture {
            lang: v2rayrust::lang::Lang::Arabic,
            dns_primary: "1.1.1.1".to_string(),
            dns_secondary: "1.0.0.1".to_string(),
            ..Default::default()
        };
        f.st.theme = "dark".to_string();
        for (n, v) in OVERRIDDEN {
            f.st.theme_overrides.push((n.to_string(), v.to_string()));
        }
        f.colour_pick = Some("accent".to_string());
        f.colour_group = 0;
        f.colour_view = 0;
        f
    }
}

impl SettingsHost for Fixture {
    fn st(&mut self) -> &mut v2rayrust::store::AppState {
        &mut self.st
    }

    fn dns(&mut self) -> (&mut String, &mut String) {
        (&mut self.dns_primary, &mut self.dns_secondary)
    }

    fn dns_errors(&mut self) -> (&mut Option<String>, &mut Option<String>) {
        (&mut self.dns_error_primary, &mut self.dns_error_secondary)
    }

    fn start_rearm(&mut self, srv: &v2rayrust::link::Server, kind: v2rayrust::page::settings::RearmKind) {
        let _ = (srv, kind);
        self.calls.push("start_rearm".to_string());
    }

    fn dns_pair_error(&mut self) -> &mut Option<String> {
        &mut self.dns_pair_error
    }

    fn resolver_lookup_busy(&self) -> bool {
        self.resolver_lookup_busy
    }

    fn autostart_error(&mut self) -> &mut Option<String> {
        &mut self.autostart_error
    }

    fn resolver_input(&mut self) -> &mut String {
        &mut self.resolver_input
    }

    fn resolver_answers(&mut self) -> &mut Option<Result<Vec<std::net::IpAddr>, String>> {
        &mut self.resolver_answers
    }

    fn colour_edit(&mut self) -> EditorState<'_> {
        EditorState {
            view: &mut self.colour_view,
            pick: &mut self.colour_pick,
            group: &mut self.colour_group,
        }
    }

    fn pal(&self) -> Pal {
        Pal::resolve(&self.st.theme, &self.st.theme_overrides)
    }

    fn overridden(&self, name: &str) -> bool {
        self.st.theme_overrides.iter().any(|(n, _)| n == name)
    }

    fn set_colour(&mut self, role: &str, hex: &str) {
        match self.st.theme_overrides.iter_mut().find(|(n, _)| n == role) {
            Some(slot) => slot.1 = hex.to_string(),
            None => self.st.theme_overrides.push((role.to_string(), hex.to_string())),
        }
    }

    fn reset_colour(&mut self, name: &str) {
        self.st.theme_overrides.retain(|(n, _)| n != name);
    }

    fn reset_colours(&mut self) {
        self.st.theme_overrides.clear();
    }

    fn set_theme(&mut self, name: &str) {
        self.st.theme = name.to_string();
    }

    fn set_lang(&mut self, l: v2rayrust::lang::Lang) {
        self.lang = l;
    }
    fn notice(&mut self) -> &mut Option<String> {
        &mut self.notice
    }
    fn core_update(&mut self) -> &mut Option<String> {
        &mut self.core_update
    }
    fn core_dl(&mut self) -> &mut Option<(u64, u64)> {
        &mut self.core_dl
    }
    fn ruleset_msg(&mut self) -> &mut Option<String> {
        &mut self.ruleset_msg
    }
    fn settings_query(&mut self) -> &mut String {
        &mut self.settings_query
    }
    fn colour_view(&mut self) -> &mut usize {
        &mut self.colour_view
    }
    fn colour_group(&mut self) -> &mut usize {
        &mut self.colour_group
    }
    fn colour_pick(&mut self) -> &mut Option<String> {
        &mut self.colour_pick
    }
    fn colours_open(&mut self) -> &mut bool {
        &mut self.colours_open
    }
    fn mode(&self) -> v2rayrust::vpn::Mode {
        self.mode
    }
    fn state(&self) -> &v2rayrust::session_state::SessionState {
        &self.state
    }
    fn elevated(&self) -> bool {
        self.elevated
    }
    fn ks_pending_on(&self) -> bool {
        self.ks_pending_on
    }
    fn ks_reduced(&self) -> bool {
        self.ks_reduced
    }
    fn core_version(&self) -> Option<String> {
        self.core_version.clone()
    }
    fn font_families(&self) -> Vec<(String, String)> {
        self.font_families.clone()
    }
    fn resolver_busy(&self) -> bool {
        self.resolver_busy
    }
    fn core_update_busy(&self) -> bool {
        self.core_update_busy
    }
    fn ruleset_busy(&self) -> bool {
        self.ruleset_busy
    }
    fn set_font_family(&mut self, id: &str) {
        self.calls.push("set_font_family".to_string());
    }
    fn set_font_scale(&mut self, s: f32) {
        self.calls.push("set_font_scale".to_string());
    }
    fn save(&mut self) {
        self.calls.push("save".to_string());
    }
    fn apply_autostart(&mut self) {
        self.calls.push("apply_autostart".to_string());
    }
    fn check_core_update(&mut self) {
        self.calls.push("check_core_update".to_string());
    }
    fn check_ruleset_update(&mut self) {
        self.calls.push("check_ruleset_update".to_string());
    }
    fn update_core(&mut self) {
        self.calls.push("update_core".to_string());
    }
    fn start_resolver_lookup(&mut self) {
        self.calls.push("start_resolver_lookup".to_string());
    }
    fn disarm_kill_switch(&mut self) {
        self.calls.push("disarm_kill_switch".to_string());
    }
    fn start_rearm_kill_switch(&mut self, srv: &v2rayrust::link::Server) {
        self.calls.push("start_rearm_kill_switch".to_string());
    }
    fn restore_network(&mut self) {
        self.calls.push("restore_network".to_string());
    }
    fn confirm_insecure(&mut self) {
        self.calls.push("confirm_insecure".to_string());
    }
    fn ks_in_force(&self) -> bool {
        self.ks_in_force
    }
    fn set_ks_pending(&mut self, v: bool) {
        self.calls.push("set_ks_pending".to_string());
    }
    fn arm_server(&self) -> Option<v2rayrust::link::Server> {
        self.arm_server.clone()
    }
    fn log(&mut self, line: String) {
        self.calls.push("log".to_string());
    }
}
