//! What the app says about itself, and what the user can do about it.
//!
//! This is the status matrix from the redesign brief, written once as data. The
//! point of it is that a sentence on the screen is computed from the thing it
//! claims to describe: the app used to say "Connected" while the kill switch was
//! armed but not blocking, and that is the defect this table exists to stop.
//!
//! Two rules hold for every state:
//!
//!   * the text says what will happen, not what failed technically;
//!   * a state with no action is a bug, so `actions` is never empty.

/// The connection's own phase, before anything else is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Connecting,
    Connected,
}

/// How loud a state is. The window turns these into palette tokens; the names
/// are roles, so no colour is decided here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Neutral,
    Action,
    Ok,
    Warn,
    Err,
}

/// Something the user can press from a state. Each one is a real thing the app
/// can already do; nothing here invents a feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    Cancel,
    Disconnect,
    Test,
    Why,
    Retry,
    TurnOff,
    EditServer,
    CopyDetails,
    RetryNow,
    Stop,
    SwitchToVpn,
    ShowThem,
    Remove,
    LocateCore,
}

impl Action {
    /// The words on the control. Short, because they sit next to each other.
    pub fn label(self) -> &'static str {
        match self {
            Action::Connect => "Connect",
            Action::Cancel => "Cancel",
            Action::Disconnect => "Disconnect",
            Action::Test => "Test",
            Action::Why => "Why?",
            Action::Retry => "Retry",
            Action::TurnOff => "Turn it off",
            Action::EditServer => "Edit server",
            Action::CopyDetails => "Copy details",
            Action::RetryNow => "Retry now",
            Action::Stop => "Stop",
            Action::SwitchToVpn => "Switch to VPN",
            Action::ShowThem => "Show them",
            Action::Remove => "Remove",
            Action::LocateCore => "Locate core…",
        }
    }
}

/// Everything the matrix needs to decide. Filled from the live app; the tests
/// fill it the same way.
#[derive(Clone, Debug, Default)]
pub struct Flags {
    pub phase: Option<Phase>,
    /// the selected server's display name, for "Connecting to …"
    pub server_name: String,
    /// how long the current attempt has been running
    pub connecting_secs: u64,
    pub latency_ms: Option<u32>,
    pub exit_ip: Option<String>,
    /// the country's name, from the same reading as the code: the row that
    /// shows the address says the name, and the code only when there is no name
    pub exit_country: Option<String>,
    pub exit_cc: Option<String>,
    /// the switch is on in the state file
    pub kill_switch_on: bool,
    /// and its filters are actually in the firewall
    pub kill_switch_in_force: bool,
    /// the core refused the config itself
    pub config_refused: bool,
    /// the retry timer is running: (seconds until the next try, attempt, of)
    pub dropped: Option<(u64, u32, u32)>,
    /// fail-closed is holding: the tunnel is down and the filters are still on
    pub holding: bool,
    /// the mode the app is in, and whether settings that only apply to VPN mode
    /// are switched on
    pub proxy_mode: bool,
    pub vpn_only_settings: bool,
    /// servers in the file that this build cannot build
    pub protected_servers: usize,
    pub core_missing: bool,
}

/// What the status card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub level: Level,
    pub text: String,
    pub actions: Vec<Action>,
}

fn st(level: Level, text: String, actions: &[Action]) -> Status {
    Status {
        level,
        text,
        actions: actions.to_vec(),
    }
}

/// The matrix. Order matters: a state that means "you are not protected"
/// outranks one that means "something is inconvenient", and both outrank the
/// ordinary running states, because the whole reason this table exists is that
/// the app used to report the calmest true thing it could find.
pub fn status(f: &Flags) -> Status {
    if f.core_missing {
        return st(
            Level::Err,
            crate::lang::trf_plain("sing-box.exe is missing. Unzip the whole folder.", &[]),
            &[Action::LocateCore],
        );
    }
    if f.config_refused {
        return st(
            Level::Err,
            crate::lang::trf_plain("This server's config was refused by the core.", &[]),
            &[Action::EditServer, Action::CopyDetails],
        );
    }
    if f.phase == Some(Phase::Connected) && f.kill_switch_on && !f.kill_switch_in_force {
        return st(
            Level::Err,
            crate::lang::trf_plain(
                "Connected, but the kill switch is on and not blocking: if the tunnel drops, traffic leaves unprotected.",
                &[],
            ),
            &[Action::Why, Action::Retry, Action::TurnOff],
        );
    }
    if f.holding {
        return st(
            Level::Err,
            crate::lang::trf_plain(
                "The tunnel is down and the kill switch is still blocking: nothing leaves this machine until you retry or disconnect.",
                &[],
            ),
            &[Action::Retry, Action::Disconnect],
        );
    }
    if let Some((secs, attempt, of)) = f.dropped {
        return st(
            Level::Warn,
            crate::lang::trf_plain(
                "Dropped. Retrying in {} s ({} of {}). Network is back to normal.",
                &[&secs, &attempt, &of],
            ),
            &[Action::RetryNow, Action::Stop],
        );
    }
    if f.protected_servers > 0 {
        let n = f.protected_servers;
        // one sentence per plural, because a table entry is a whole sentence:
        // Arabic does not take the English plural rule
        let sentence = if n == 1 {
            crate::lang::trf_plain(
                "{} server in the file cannot be built by this build. Nothing will be written over them.",
                &[&n],
            )
        } else {
            crate::lang::trf_plain(
                "{} servers in the file cannot be built by this build. Nothing will be written over them.",
                &[&n],
            )
        };
        return st(Level::Warn, sentence, &[Action::ShowThem, Action::Remove]);
    }
    if f.proxy_mode && f.vpn_only_settings {
        return st(
            Level::Warn,
            crate::lang::trf_plain("Split rules, ads and DNS apply to VPN mode only.", &[]),
            &[Action::SwitchToVpn],
        );
    }
    match f.phase {
        Some(Phase::Connected) => {
            // never a blank where an address belongs: an unknown exit is said
            // the name when the reading has one, the code when it has only a
            // code, and the address alone when it has neither: the same order
            // the Home row uses, from the same reading
            let exit = match (&f.exit_ip, &f.exit_country, &f.exit_cc) {
                (Some(ip), Some(name), _) if !name.is_empty() => format!("{ip} ({name})"),
                (Some(ip), _, Some(cc)) if !cc.is_empty() => format!("{ip} ({cc})"),
                (Some(ip), _, _) => ip.clone(),
                _ => crate::lang::trf_plain("IP unknown", &[]),
            };
            let ms = match f.latency_ms {
                Some(ms) => format!(" · {}", crate::lang::trf_plain("{} ms", &[&ms])),
                None => String::new(),
            };
            st(
                Level::Ok,
                crate::lang::trf_plain("Connected{} · exit {}", &[&ms, &exit]),
                &[Action::Disconnect, Action::Test],
            )
        }
        Some(Phase::Connecting) => st(
            Level::Action,
            crate::lang::trf_plain(
                "Connecting to {}… ({}s)",
                &[&f.server_name, &f.connecting_secs],
            ),
            &[Action::Cancel],
        ),
        Some(Phase::Idle) | None => st(
            Level::Neutral,
            crate::lang::trf_plain("Not connected", &[]),
            &[Action::Connect],
        ),
    }
}

/// Whether a state is one the Home page still has to say out loud.
///
/// Home is the disc, the clock, the test mark and the three buttons, and the
/// bar that used to sit above the list is gone: it repeated the disc ("Connected"),
/// carried a second Test button, and was there every single frame whether or not
/// it had anything to say. What it is still for is the case it was written for:
/// the app about to claim a protection it does not have, or a connection that
/// cannot be made at all. Those are `Warn` and `Err`. Idle, connecting and
/// connected are already on the page in a shape he asked for.
pub fn speaks(s: &Status) -> bool {
    matches!(s.level, Level::Warn | Level::Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Flags {
        Flags {
            phase: Some(Phase::Connected),
            server_name: "Berlin-02".into(),
            latency_ms: Some(42),
            exit_ip: Some("185.244.10.7".into()),
            exit_cc: Some("DE".into()),
            ..Flags::default()
        }
    }

    /// The card says the country's name when the reading has one, the code when
    /// it has only a code, and the address alone when it has neither: the same
    /// order and the same reading as the Home row.
    #[test]
    fn the_exit_says_the_countrys_name_then_the_code() {
        let mut f = connected();
        f.exit_country = Some("Germany".into());
        assert!(status(&f).text.contains("(Germany)"), "{}", status(&f).text);
        // only a code: the code, which is right and is not a guess
        f.exit_country = None;
        assert!(status(&f).text.contains("(DE)"), "{}", status(&f).text);
        // an empty name is not a name
        f.exit_country = Some(String::new());
        assert!(status(&f).text.contains("(DE)"), "{}", status(&f).text);
        // neither: the address alone, never a blank where the address belongs
        f.exit_cc = None;
        assert!(status(&f).text.contains("185.244.10.7"), "{}", status(&f).text);
        assert!(!status(&f).text.contains("()"), "{}", status(&f).text);
    }

    #[test]
    fn idle_offers_connect() {        let s = status(&Flags::default());
        assert_eq!(s.level, Level::Neutral);
        assert_eq!(s.text, "Not connected");
        assert_eq!(s.actions, vec![Action::Connect]);
    }

    #[test]
    fn connecting_says_which_server_and_how_long() {
        let f = Flags {
            phase: Some(Phase::Connecting),
            server_name: "Berlin-02".into(),
            connecting_secs: 4,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Action);
        assert_eq!(s.text, "Connecting to Berlin-02… (4s)");
        assert_eq!(s.actions, vec![Action::Cancel]);
    }

    #[test]
    fn connected_carries_latency_and_the_exit() {
        let s = status(&connected());
        assert_eq!(s.level, Level::Ok);
        assert_eq!(s.text, "Connected · 42 ms · exit 185.244.10.7 (DE)");
        assert_eq!(s.actions, vec![Action::Disconnect, Action::Test]);
    }

    /// The one this table exists for: connected is not good news when the kill
    /// switch is armed but not blocking.
    #[test]
    fn connected_with_an_armed_but_unenforced_kill_switch_is_an_error() {
        let f = Flags {
            kill_switch_on: true,
            kill_switch_in_force: false,
            ..connected()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Err);
        assert!(s.text.contains("not blocking"), "{}", s.text);
        assert_eq!(s.actions, vec![Action::Why, Action::Retry, Action::TurnOff]);
    }

    #[test]
    fn a_refused_config_points_at_the_server() {
        let f = Flags {
            config_refused: true,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Err);
        assert_eq!(s.text, "This server's config was refused by the core.");
        assert_eq!(s.actions, vec![Action::EditServer, Action::CopyDetails]);
    }

    #[test]
    fn a_drop_says_when_it_retries_and_that_the_network_is_back() {
        let f = Flags {
            dropped: Some((5, 2, 10)),
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Warn);
        assert_eq!(s.text, "Dropped. Retrying in 5 s (2 of 10). Network is back to normal.");
        assert_eq!(s.actions, vec![Action::RetryNow, Action::Stop]);
    }

    #[test]
    fn proxy_mode_with_vpn_only_settings_on_is_a_warning() {
        let f = Flags {
            proxy_mode: true,
            vpn_only_settings: true,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Warn);
        assert_eq!(s.text, "Split rules, ads and DNS apply to VPN mode only.");
        assert_eq!(s.actions, vec![Action::SwitchToVpn]);
    }

    #[test]
    fn protected_servers_are_counted_and_nothing_is_written_over_them() {
        let f = Flags {
            protected_servers: 2,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Warn);
        assert!(s.text.starts_with("2 servers in the file"), "{}", s.text);
        assert!(s.text.contains("Nothing will be written over them"), "{}", s.text);
        assert_eq!(s.actions, vec![Action::ShowThem, Action::Remove]);
    }

    #[test]
    fn a_missing_core_is_an_error_with_a_way_out() {
        let f = Flags {
            core_missing: true,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Err);
        assert_eq!(s.text, "sing-box.exe is missing. Unzip the whole folder.");
        assert_eq!(s.actions, vec![Action::LocateCore]);
    }

    /// An unknown exit address is said, never left blank.
    #[test]
    fn an_unknown_exit_says_so() {
        let f = Flags {
            latency_ms: None,
            exit_ip: None,
            exit_cc: None,
            ..connected()
        };
        let s = status(&f);
        assert!(s.text.contains("IP unknown"), "{}", s.text);
        assert!(!s.text.contains("· exit \u{a0}"), "{}", s.text);
    }

    /// Fail-closed holding is its own state, and it offers both ways out.
    #[test]
    fn holding_traffic_blocked_says_so_and_offers_retry_and_disconnect() {
        let f = Flags {
            holding: true,
            ..Flags::default()
        };
        let s = status(&f);
        assert_eq!(s.level, Level::Err);
        assert!(s.text.contains("still blocking"), "{}", s.text);
        assert_eq!(s.actions, vec![Action::Retry, Action::Disconnect]);
    }

    /// Rule (b) of the matrix: no state is a dead end.
    /// The nine states and the level each one must carry, in his own map. One
    /// table, so a state that changes level has to change here too, and the
    /// window's colour for it follows from the level rather than from a second
    /// decision made in the drawing code.
    #[test]
    fn the_nine_states_carry_the_levels_his_map_gives_them() {
        let mut f = connected();
        f.phase = Some(Phase::Idle);
        assert_eq!(status(&f).level, Level::Neutral, "idle");

        let mut f = connected();
        f.phase = Some(Phase::Connecting);
        assert_eq!(status(&f).level, Level::Action, "connecting");

        assert_eq!(status(&connected()).level, Level::Ok, "connected");

        let mut f = connected();
        f.kill_switch_on = true;
        f.kill_switch_in_force = false;
        assert_eq!(status(&f).level, Level::Err, "armed but not in force");

        let mut f = connected();
        f.config_refused = true;
        assert_eq!(status(&f).level, Level::Err, "config refused");

        let mut f = connected();
        f.dropped = Some((5, 2, 10));
        assert_eq!(status(&f).level, Level::Warn, "dropped");

        let mut f = connected();
        f.proxy_mode = true;
        f.vpn_only_settings = true;
        assert_eq!(status(&f).level, Level::Warn, "proxy with VPN-only settings");

        let mut f = connected();
        f.protected_servers = 2;
        assert_eq!(status(&f).level, Level::Warn, "state file protected");

        let mut f = connected();
        f.core_missing = true;
        assert_eq!(status(&f).level, Level::Err, "core missing");
    }

    #[test]
    fn every_state_offers_at_least_one_action() {
        let cases = vec![
            Flags::default(),
            Flags {
                phase: Some(Phase::Connecting),
                server_name: "x".into(),
                ..Flags::default()
            },
            connected(),
            Flags {
                kill_switch_on: true,
                ..connected()
            },
            Flags {
                config_refused: true,
                ..Flags::default()
            },
            Flags {
                dropped: Some((5, 1, 10)),
                ..Flags::default()
            },
            Flags {
                proxy_mode: true,
                vpn_only_settings: true,
                ..Flags::default()
            },
            Flags {
                protected_servers: 3,
                ..Flags::default()
            },
            Flags {
                core_missing: true,
                ..Flags::default()
            },
        ];
        for f in cases {
            let s = status(&f);
            assert!(!s.actions.is_empty(), "{:?} has no action", s.text);
            assert!(!s.text.is_empty(), "a state with no sentence is a bug");
        }
    }

    #[test]
    fn the_page_is_silent_until_there_is_something_wrong() {
        // the three states Home draws itself: the disc, the clock, the test mark
        assert!(!speaks(&status(&Flags::default())), "idle");
        assert!(
            !speaks(&status(&Flags {
                phase: Some(Phase::Connecting),
                server_name: "Berlin-02".into(),
                ..Flags::default()
            })),
            "connecting: the disc already turns and cancels"
        );
        assert!(!speaks(&status(&connected())), "connected");
    }

    #[test]
    fn a_protection_that_is_not_in_place_is_still_said() {
        // armed in the settings but not in the firewall: the defect the card
        // exists for, and the one thing Home must not go quiet about
        let armed = Flags {
            phase: Some(Phase::Connected),
            kill_switch_on: true,
            kill_switch_in_force: false,
            ..connected()
        };
        assert!(speaks(&status(&armed)));
        assert!(speaks(&status(&Flags {
            config_refused: true,
            ..Flags::default()
        })));
        assert!(speaks(&status(&Flags {
            core_missing: true,
            ..Flags::default()
        })));
    }
}
