//! The risk strip: one chip per thing that can change where the user's traffic
//! goes, each showing the state that is true now.
//!
//! This is the only place a user can see that protection is not in place, so a
//! chip is never decorative: its level comes from the same values the config
//! builder reads, and the counts come from the code, never from a literal.

use crate::design::state::{Action, Level};
use crate::store::AppState;
use crate::vpn;

/// The mode the stored value means. The state file keeps the word, and the
/// window reads it the same way `connect()` does, so the strip cannot disagree
/// with what a connection would do.
pub fn proxy_mode(st: &AppState) -> bool {
    st.mode.trim().eq_ignore_ascii_case("proxy")
}

/// One chip in the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub text: String,
    pub level: Level,
    /// what pressing it does; every chip that shows a bad state is clickable
    pub action: Option<Action>,
}

impl Chip {
    fn new(text: impl Into<String>, level: Level, action: Option<Action>) -> Chip {
        Chip {
            text: text.into(),
            level,
            action,
        }
    }
}

/// The strip, in the order the brief puts it: kill switch, split, DNS, ads.
///
/// `armed_filters` and `in_force` are passed in rather than read here, because
/// the filter count belongs to the firewall (it is what `killswitch::plan`
/// produced) and a pure function cannot ask Windows. When the switch is on and
/// the filters are not in the firewall, that is the err state: the app is
/// claiming a protection it does not have.
pub fn chips(st: &AppState, armed_filters: usize, in_force: bool) -> Vec<Chip> {
    let mut out = Vec::new();

    let kill = if !st.kill_switch {
        Chip::new("Kill switch: off", Level::Neutral, None)
    } else if in_force {
        Chip::new(
            format!("Kill switch: armed · {armed_filters} filters"),
            Level::Ok,
            None,
        )
    } else {
        Chip::new(
            "Kill switch: on, not in force",
            Level::Err,
            Some(Action::Why),
        )
    };
    out.push(kill);

    // the number is the rules that will really reach the config, which is the
    // same function the Apps header and the builder use
    let rules = vpn::split_rules_in_config(&st.split);
    let split = if rules == 0 {
        Chip::new("Split: off", Level::Neutral, None)
    } else if proxy_mode(st) {
        Chip::new(
            format!("Split: {rules} · VPN mode only"),
            Level::Warn,
            Some(Action::SwitchToVpn),
        )
    } else {
        Chip::new(format!("Split: {rules} rules"), Level::Neutral, None)
    };
    out.push(split);

    let dns = if st.dns_fakeip {
        Chip::new("DNS: fake-IP", Level::Neutral, None)
    } else {
        Chip::new(
            format!("DNS: {}", if st.dns_proto.is_empty() { "auto" } else { st.dns_proto.as_str() }),
            Level::Neutral,
            None,
        )
    };
    out.push(dns);

    let ads = if st.block_ads && !st.ads_url.trim().is_empty() {
        Chip::new("Ads: on", Level::Neutral, None)
    } else {
        Chip::new("Ads: off", Level::Neutral, None)
    };
    out.push(ads);

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{SplitMode, SplitRule};

    fn state() -> AppState {
        AppState::default()
    }

    fn rule(exe: &str) -> SplitRule {
        SplitRule {
            exe: exe.into(),
            mode: SplitMode::Direct,
        }
    }

    #[test]
    fn a_switch_that_is_armed_and_enforced_reads_ok_with_its_filter_count() {
        let mut st = state();
        st.kill_switch = true;
        let c = chips(&st, 16, true);
        assert_eq!(c[0].text, "Kill switch: armed · 16 filters");
        assert_eq!(c[0].level, Level::Ok);
        assert_eq!(c[0].action, None);
    }

    /// The state the strip exists for: on in the file, absent from the firewall.
    #[test]
    fn a_switch_that_is_on_but_not_in_force_reads_err_and_can_be_asked_about() {
        let mut st = state();
        st.kill_switch = true;
        let c = chips(&st, 0, false);
        assert_eq!(c[0].level, Level::Err);
        assert_eq!(c[0].action, Some(Action::Why));
    }

    #[test]
    fn split_rules_in_proxy_mode_say_they_apply_to_vpn_only() {
        let mut st = state();
        st.mode = "proxy".into();
        st.split = vec![rule("chrome.exe"), rule("steam.exe")];
        let split = &chips(&st, 0, false)[1];
        assert_eq!(split.text, "Split: 2 · VPN mode only");
        assert_eq!(split.level, Level::Warn);
        assert_eq!(split.action, Some(Action::SwitchToVpn));
    }

    #[test]
    fn the_split_count_is_the_number_that_reaches_the_config() {
        let mut st = state();
        st.mode = "vpn".into();
        // a stored rule the core would refuse is not in the config, so it must
        // not be counted in the strip either
        st.split = vec![rule("chrome.exe"), rule("C:\\Program Files\\chrome.exe")];
        let split = &chips(&st, 0, false)[1];
        assert_eq!(split.text, "Split: 1 rules");
        assert_eq!(split.level, Level::Neutral);
    }

    #[test]
    fn dns_and_ads_report_the_state_they_are_in() {
        let mut st = state();
        st.dns_fakeip = true;
        st.block_ads = true;
        st.ads_url = "https://example.org/ads.srs".into();
        let c = chips(&st, 0, false);
        assert_eq!(c[2].text, "DNS: fake-IP");
        assert_eq!(c[3].text, "Ads: on");

        let mut off = state();
        off.block_ads = true; // no rule set typed, so nothing is blocked
        let c = chips(&off, 0, false);
        assert_eq!(c[3].text, "Ads: off", "a switch with no rule set blocks nothing");
    }

    #[test]
    fn the_strip_always_has_one_chip_per_risk_in_order() {
        let c = chips(&state(), 0, false);
        assert_eq!(c.len(), 4);
        assert!(c[0].text.starts_with("Kill switch:"));
        assert!(c[1].text.starts_with("Split:"));
        assert!(c[2].text.starts_with("DNS:"));
        assert!(c[3].text.starts_with("Ads:"));
    }
}
