//! What the kill switch chip may say, decided in one place.
//!
//! The Settings chip used to be green whenever the setting was on and the app was
//! in VPN mode - it never asked whether any filter was actually in the firewall.
//! So a build whose arming had failed, or whose filters had been removed, still
//! showed "armed · kill switch" in green, which is a promise the process had no
//! evidence for. The honest predicate already existed (`ks_in_force`, the count the
//! arming plan returned); the chip just did not read it.
//!
//! This module is the decision without the drawing, so it can be tested anywhere.

/// What the chip says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    /// The setting is off: the normal state.
    Off,
    /// On, and the filters are in the firewall.
    Armed,
    /// On, and only new connections are covered: a smaller promise, said out loud.
    NewOnly,
    /// On, in proxy mode, where a dropped tunnel is not the machine's problem.
    VpnOnly,
    /// On, and nothing is in the firewall. Not a green chip, whatever the mode.
    NotArmed,
}

/// The decision, from the four facts that decide it.
pub fn chip(setting_on: bool, in_force: bool, reduced: bool, vpn: bool) -> Chip {
    if !setting_on {
        return Chip::Off;
    }
    if !in_force {
        return Chip::NotArmed;
    }
    if reduced {
        return Chip::NewOnly;
    }
    if vpn {
        Chip::Armed
    } else {
        Chip::VpnOnly
    }
}

/// The answer an arm attempt came back with, as the switch's setting must read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The filters are in the firewall.
    Armed,
    /// Windows refused; nothing was put in.
    Refused,
    /// The server's address is not one this app can permit, so nothing can be.
    NoAddress,
}

/// What the switch's setting becomes when an arm's answer lands.
///
/// The setting is what the toggle draws, so it may only say on when the filters
/// are actually in the firewall. Every other answer turns it back off: a switch
/// that reads on while nothing is armed is worse than the freeze it replaced,
/// because the state line would promise protection the machine does not have.
pub fn setting_after_answer(a: Answer) -> bool {
    a == Answer::Armed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_with_no_filters_is_not_green() {
        // the defect: on, VPN mode, and nothing armed - the old chip said Armed
        assert_eq!(chip(true, false, false, true), Chip::NotArmed);
        assert_eq!(chip(true, false, false, false), Chip::NotArmed);
        // and a reduced arming that is not in force is still not armed
        assert_eq!(chip(true, false, true, true), Chip::NotArmed);
    }

    #[test]
    fn the_four_states_read_in_the_order_that_matters() {
        assert_eq!(chip(false, false, false, true), Chip::Off, "off beats everything");
        assert_eq!(chip(true, true, false, true), Chip::Armed);
        assert_eq!(chip(true, true, true, true), Chip::NewOnly, "reduced is smaller than armed");
        assert_eq!(chip(true, true, false, false), Chip::VpnOnly);
    }

    #[test]
    fn only_an_armed_answer_leaves_the_switch_reading_on() {
        assert!(setting_after_answer(Answer::Armed));
        // the click said on, the arm said no: the row must go back to off
        assert!(!setting_after_answer(Answer::Refused));
        assert!(!setting_after_answer(Answer::NoAddress));
    }
}
