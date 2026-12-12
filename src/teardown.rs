//! What a session leaves behind, and the one list of things that takes it all
//! away.
//!
//! Before 1.66 only `rollback()` undid everything, and two other failure paths
//! (`fail_core`, `fail_connect`) set the phase to Idle and stopped there. That
//! was survivable while the kill switch could never arm: there were no filters
//! to leave behind. From 1.65 the switch arms, so a config the core refuses
//! after arming left the machine firewalled while the window said Idle. This
//! module is the decision, as data, so a test can assert that every failure
//! kind releases everything, and the window only has to run the list.

/// Why a session is being taken down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// the core would not start, or stopped on its own
    Core,
    /// the config could not be written or was refused before the core ran
    Config,
    /// the connection could not be built at all (no server, no rights, no core)
    Connect,
    /// the user pressed disconnect, or the app is closing
    Stop,
}

impl Failure {
    /// Whether the same attempt may be retried on a timer. A config the core
    /// refused never becomes acceptable by waiting, so it is not retried; the
    /// rest are.
    pub fn retry_allowed(self) -> bool {
        !matches!(self, Failure::Config)
    }

    pub fn label(self) -> &'static str {
        match self {
            Failure::Core => "the core stopped",
            Failure::Config => "the config was refused",
            Failure::Connect => "the connection could not be built",
            Failure::Stop => "the session was stopped",
        }
    }
}

/// The work of taking a session down. Every field is a thing that has to happen
/// for the machine to be usable again; the point of the list is that no failure
/// kind can pick a subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    /// stop the sampler before its port disappears
    pub stop_traffic: bool,
    /// end the core process, if one is running
    pub stop_core: bool,
    /// put the Windows proxy settings back
    pub restore_proxy: bool,
    /// remove the tunnel adapter and the routes it installed
    pub cleanup_tunnel: bool,
    /// take the kill-switch filters off
    pub disarm: bool,
    /// remove the marker files a crash-recovery sweep reads
    pub remove_markers: bool,
}

/// The steps for a failure. There is one answer for all four, and the test
/// below is what keeps it that way: a future early return that skips the
/// disarm would put a machine offline with nothing in the window to say so.
/// `live` says whether a session had started. When it had, every step runs.
/// When it had not, the one step that costs a system call to the network stack
/// (removing an adapter that cannot exist) is skipped, and the rest still run,
/// because they are no-ops that cost nothing and are the steps nobody may
/// forget.
/// The one case that may hold the filters: the core died on its own while a
/// session was live, and the user asked to fail closed. Everything else - the
/// user stopping, quitting or exiting, a config the core refused before a tunnel
/// existed, a connection that could never be built - releases them, because in
/// none of those is there a tunnel to protect.
pub fn holds_filters(f: Failure, live: bool, fail_closed: bool) -> bool {
    live && fail_closed && matches!(f, Failure::Core)
}

pub fn steps(f: Failure, live: bool, vpn: bool) -> Steps {
    steps_with(f, live, vpn, false)
}

/// The same list, with the fail-closed choice made explicit. `steps` above is
/// what every caller that has no such choice uses, and it never holds.
pub fn steps_with(f: Failure, live: bool, vpn: bool, fail_closed: bool) -> Steps {
    Steps {
        stop_traffic: true,
        stop_core: true,
        restore_proxy: true,
        // proxy mode never made an adapter, so there is none to remove
        cleanup_tunnel: live && vpn,
        disarm: !holds_filters(f, live, fail_closed),
        remove_markers: true,
    }
}

/// The line the log gets when the teardown is done, so the order of events is
/// readable after the fact.
pub fn done_line(f: Failure) -> String {
    format!(
        "Rolled back after {}: the system proxy, the tunnel routes, the DNS and the kill-switch filters are back to normal.",
        f.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Failure; 4] = [Failure::Core, Failure::Config, Failure::Connect, Failure::Stop];

    /// The one invariant this module exists for.
    #[test]
    fn every_failure_kind_releases_everything() {
        for f in ALL {
            let s = steps(f, true, true);
            assert!(s.stop_traffic, "{f:?} left the sampler running");
            assert!(s.stop_core, "{f:?} left the core running");
            assert!(s.restore_proxy, "{f:?} left the system proxy set");
            assert!(s.cleanup_tunnel, "{f:?} left the tunnel adapter");
            assert!(s.disarm, "{f:?} left the kill switch armed");
            assert!(s.remove_markers, "{f:?} left a marker a sweep would read");
        }
    }

    /// A failure before any session started still releases what could exist:
    /// the filters and the markers. Only the adapter removal is skipped, and
    /// only because there is no adapter yet.
    #[test]
    fn a_failure_before_a_session_still_disarms_and_clears_the_markers() {
        for f in ALL {
            let s = steps(f, false, true);
            assert!(s.disarm, "{f:?}");
            assert!(s.remove_markers, "{f:?}");
            assert!(s.restore_proxy, "{f:?}");
            assert!(!s.cleanup_tunnel, "{f:?} should not touch an adapter it never made");
        }
    }

    /// Proxy mode never creates an adapter, so its teardown does not go looking
    /// for one.
    #[test]
    fn proxy_mode_does_not_touch_a_tunnel_adapter() {
        for f in ALL {
            assert!(!steps(f, true, false).cleanup_tunnel, "{f:?}");
            assert!(steps(f, true, true).cleanup_tunnel, "{f:?}");
        }
    }

    #[test]
    fn only_a_refused_config_is_kept_out_of_the_retry_loop() {
        assert!(!Failure::Config.retry_allowed());
        for f in [Failure::Core, Failure::Connect, Failure::Stop] {
            assert!(f.retry_allowed(), "{f:?} should be retryable");
        }
    }

    #[test]
    fn the_done_line_names_the_reason_and_nothing_else() {
        let l = done_line(Failure::Config);
        assert!(l.contains("the config was refused"), "{l}");
        assert!(l.contains("kill-switch filters"), "{l}");
        assert!(!l.contains('\n'));
        for f in ALL {
            assert!(!done_line(f).is_empty());
        }
    }
}

#[cfg(test)]
mod fail_closed_tests {
    use super::*;

    const ALL: [Failure; 4] = [Failure::Core, Failure::Config, Failure::Connect, Failure::Stop];

    /// The four paths that must always release the filters, even with fail
    /// closed on: the user stopping, quitting or exiting (all `Stop`), a config
    /// the core refused, and a connection that was never built.
    #[test]
    fn fail_closed_never_holds_the_filters_on_a_release_path() {
        for f in [Failure::Stop, Failure::Config, Failure::Connect] {
            for live in [true, false] {
                assert!(
                    !holds_filters(f, live, true),
                    "{f:?} (live={live}) must release the filters even when fail closed is on"
                );
                assert!(steps_with(f, live, true, true).disarm, "{f:?} left them armed");
            }
        }
    }

    /// The one case it holds: the core died on its own while a session was live.
    #[test]
    fn fail_closed_holds_only_when_the_core_dies_under_a_live_session() {
        assert!(holds_filters(Failure::Core, true, true));
        assert!(!steps_with(Failure::Core, true, true, true).disarm);
        // and not when the setting is off, or when nothing was live
        assert!(!holds_filters(Failure::Core, true, false));
        assert!(steps_with(Failure::Core, true, true, false).disarm);
        assert!(!holds_filters(Failure::Core, false, true));
        assert!(steps_with(Failure::Core, false, true, true).disarm);
    }

    /// With the setting off, every path behaves exactly as it did before the
    /// setting existed: same steps, same disarm.
    #[test]
    fn with_the_setting_off_nothing_changes_from_before() {
        for f in ALL {
            for live in [true, false] {
                for vpn in [true, false] {
                    assert_eq!(
                        steps_with(f, live, vpn, false),
                        steps(f, live, vpn),
                        "{f:?} live={live} vpn={vpn}"
                    );
                    assert!(steps_with(f, live, vpn, false).disarm);
                }
            }
        }
    }

    /// The crash case is the dynamic WFP session's property, not a code path
    /// here: the filters live in a session that the kernel tears down when the
    /// process dies. This test pins the constant that makes that true, so a
    /// change to it fails here rather than on someone's machine.
    #[test]
    fn the_filters_live_in_a_dynamic_session_so_a_crash_releases_them() {
        assert_eq!(
            v2rayrust_killswitch_session_is_dynamic(),
            true,
            "the kill switch must arm in a dynamic WFP session, or a crash would leave the machine blocked"
        );
    }

    /// Reads the flag from the kill switch module without a Windows build.
    fn v2rayrust_killswitch_session_is_dynamic() -> bool {
        crate::killswitch::SESSION_IS_DYNAMIC
    }
}
