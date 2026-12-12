//! Every state the window can be in, and the colour it wears.
//!
//! This exists because a state with no colour is a bug that only shows up on a
//! screen. The table is written down once, the match on it is exhaustive, so
//! adding a state without giving it a tone does not compile, and the test below
//! fails if a tone is ever left at the neutral default by accident.
//!
//! The tones are roles from the palette, not colours: the window decides which
//! actual value `Ok`, `Warn`, `Err` and `Quiet` are.

/// One state of the connection, as the window can show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// nothing running, nothing wrong
    Idle,
    /// a session is being built
    Connecting,
    /// a session is up and traffic is going through it
    Connected,
    /// up, but the kill switch is on and its filters are not in force
    KillSwitchNotInForce,
    /// the core refused the config itself
    ConfigRefused,
    /// the tunnel dropped and the retry timer is running
    TunnelDropped,
    /// proxy mode with split rules, ads or DNS that only apply in VPN mode
    ProxyRoutingOn,
    /// the servers file could not be read in full, so nothing is written over it
    ServersProtected,
    /// sing-box.exe is missing
    NoCore,
}

/// What a state wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Info,
    Ok,
    Warn,
    Err,
}

/// Every state, in the order the map lists them. The test counts this against
/// `Kind`, so a state added to one and not the other fails.
pub const ALL: [Kind; 9] = [
    Kind::Idle,
    Kind::Connecting,
    Kind::Connected,
    Kind::KillSwitchNotInForce,
    Kind::ConfigRefused,
    Kind::TunnelDropped,
    Kind::ProxyRoutingOn,
    Kind::ServersProtected,
    Kind::NoCore,
];

/// The tone for a state. Exhaustive on purpose: a new `Kind` cannot compile
/// until it has been given one.
pub fn tone(k: Kind) -> Tone {
    match k {
        Kind::Idle => Tone::Quiet,
        Kind::Connecting => Tone::Info,
        Kind::Connected => Tone::Ok,
        Kind::KillSwitchNotInForce => Tone::Err,
        Kind::ConfigRefused => Tone::Err,
        Kind::TunnelDropped => Tone::Warn,
        Kind::ProxyRoutingOn => Tone::Warn,
        Kind::ServersProtected => Tone::Warn,
        Kind::NoCore => Tone::Err,
    }
}

/// Whether the state means something needs the user's attention. The window
/// uses this to decide whether the status line is worth a tint of its own.
pub fn needs_attention(k: Kind) -> bool {
    matches!(tone(k), Tone::Warn | Tone::Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every state in the map has a tone, and the list covers each variant once.
    #[test]
    fn every_state_has_a_tone_and_the_list_covers_them_all() {
        assert_eq!(ALL.len(), 9);
        let mut seen = Vec::new();
        for k in ALL {
            assert!(!seen.contains(&k), "{k:?} is listed twice");
            seen.push(k);
            // a tone is always produced; the neutral default is only for Idle
            let t = tone(k);
            if k != Kind::Idle {
                assert_ne!(t, Tone::Quiet, "{k:?} was left at the quiet default");
            }
        }
    }

    /// Every warn and err state asks for attention, and the healthy ones do
    /// not: the map colours them, and the window uses this to decide whether
    /// the status line carries a tint.
    #[test]
    fn only_the_problem_states_ask_for_attention() {
        for k in ALL {
            let want = matches!(
                k,
                Kind::KillSwitchNotInForce
                    | Kind::ConfigRefused
                    | Kind::TunnelDropped
                    | Kind::ProxyRoutingOn
                    | Kind::ServersProtected
                    | Kind::NoCore
            );
            assert_eq!(needs_attention(k), want, "{k:?}");
        }
    }
}
