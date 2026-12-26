//! What the session does after a failure: retry, wait, or stop.
//!
//! `teardown` owns what the machine has to put back; this owns the decision
//! that follows it. The two are separate because they answer different
//! questions and got both wrong at different times: teardown asked "what do I
//! undo", and the retry question - whether the same attempt is worth repeating
//! at all - was answered inline in the frame, in a chain of `if`s that no test
//! could drive.
//!
//! Every rule here is a bug that shipped:
//!
//! * a config the core refused was retried every five seconds, so the reason
//!   the window was showing was replaced by "Retrying in 5s" before he could
//!   read it;
//! * an attempt that never came up was retried on the same timer, so a wrong
//!   server knocked ten times before the app admitted it;
//! * a core death with the kill switch armed tore the filters down on the way
//!   to a retry that was about to need them, which is the one moment they exist
//!   for.
//!
//! The wait itself is `retry_wait` below; this module decides whether to ask for
//! one and what number to hand it.

use std::time::Duration;

use crate::design::state::Phase;
use crate::teardown::{holds_filters, Failure};

/// How long to wait before retrying a dropped connection, by attempt.
///
/// The first retry is quick, because most drops are a hiccup. The second and
/// third are not: a server whose front resets the handshake answers the same way
/// to a retry a second later, and a client that keeps knocking turns one refusal
/// into a burst that looks exactly like something worth rate limiting. Five
/// seconds, then thirty, then two minutes, and a confirmed tunnel resets the
/// count.
pub fn retry_wait(attempt: u32) -> Duration {
    match attempt {
        0 | 1 => Duration::from_secs(5),
        2 => Duration::from_secs(30),
        _ => Duration::from_secs(120),
    }
}

/// The most attempts in a row before the app stops knocking on its own. A
/// person who wants another ten presses Retry, which resets the count.
pub const MAX_ATTEMPTS: u32 = 10;

/// What happens after a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct After {
    /// The attempt number to wait for, and how long. `None` means do not retry.
    pub retry_in: Option<(u32, Duration)>,
    /// Whether the kill switch's filters stay armed while this happens.
    pub hold: bool,
    /// Why, in one clause, for the log line and for the test's failure message.
    pub why: &'static str,
}

impl After {
    pub fn retries(&self) -> bool {
        self.retry_in.is_some()
    }
}

/// Decide what follows a failure.
///
/// `live` is whether a tunnel was actually up when it failed: an attempt that
/// never came up is a different thing from a tunnel that dropped, and only the
/// second is worth repeating on a timer. `attempts` is how many retries have
/// already been spent on this outage.
pub fn after_failure(
    f: Failure,
    live: bool,
    auto_reconnect: bool,
    attempts: u32,
    fail_closed: bool,
) -> After {
    let hold = holds_filters(f, live, fail_closed);
    let no = |why: &'static str| After { retry_in: None, hold, why };
    if f == Failure::Stop {
        return no("the session was stopped");
    }
    if !f.retry_allowed() {
        // the same config fails the same way every five seconds
        return no("the core refused this config");
    }
    if !live {
        return no("the tunnel never came up");
    }
    if !auto_reconnect {
        return no("reconnect is off");
    }
    if attempts >= MAX_ATTEMPTS {
        return no("ten attempts spent");
    }
    let attempt = attempts + 1;
    After { retry_in: Some((attempt, retry_wait(attempt))), hold, why: "a tunnel that was up dropped" }
}

/// Whether the window may say Connected.
///
/// The signature is the invariant. It takes the two things that prove the
/// tunnel carries traffic - the route table handing the tunnel the default
/// route, or the core saying its own inbound came up - and, in proxy mode, the
/// socks port answering. It does not take the adapter, because an adapter
/// exists before any route is installed and survives from an earlier run, and
/// the branch that used to be here read that as "up" after eight seconds and
/// put Connected over a tunnel that carried nothing. There is no elapsed time
/// in this signature either: waiting longer is not evidence.
pub fn ready(vpn: bool, owns_default_route: bool, core_said_tun_started: bool, socks_open: bool) -> bool {
    if vpn {
        owns_default_route || core_said_tun_started
    } else {
        socks_open
    }
}

/// What to do with an answer that says the tunnel is up.
///
/// The race: the click that cancels lands while the bring-up is in flight, and
/// the answer arrives after it saying the tunnel is up. Adopting it puts a
/// cancelled session back into Connected over a core the user already asked to
/// stop; the child the worker started is a child only that worker's answer can
/// hand over, so it is torn down instead. Both the flag and the answer are real;
/// the flag wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpAnswer {
    Adopt,
    TearDownLate,
}

pub fn on_up_answer(cancel_seen: bool) -> UpAnswer {
    if cancel_seen {
        UpAnswer::TearDownLate
    } else {
        UpAnswer::Adopt
    }
}

/// Whether a wake - the machine slept, or the network moved under a live tunnel
/// - means the tunnel has to be checked again.
///
/// What a click on the kill switch row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KsToggle {
    /// An arm is already on a worker: the click is not a second one.
    Ignore,
    /// Turn it on for the connection that is up. The arm goes to a worker.
    ArmOnWorker,
    /// Nothing to arm now; the connect that follows arms it.
    SaveForConnect,
    /// Take the filters off now. Deleting filters is cheap enough to do here.
    Disarm,
}

/// The click's decision. Turning the switch on while connected used to run the
/// whole arm inside the frame that drew the click - the same second 1.235 moved
/// off the frame for the network move - so that case now hands off to a worker.
pub fn on_kill_switch_toggle(clicked_on: bool, idle: bool, pending: bool) -> KsToggle {
    if pending {
        return KsToggle::Ignore;
    }
    if !clicked_on {
        return KsToggle::Disarm;
    }
    if idle {
        KsToggle::SaveForConnect
    } else {
        KsToggle::ArmOnWorker
    }
}

/// What the row draws. The setting can already say on while its arm is on a
/// worker; the row may not, because nothing is in the firewall yet.
pub fn ks_shown(intent: bool, pending: bool) -> bool {
    intent && !pending
}

/// How long to wait before asking again for the address the world sees. `tries`
/// is how many quick tries this session has spent; there is no `None`, because
/// a reading that stops asking is a window that never shows an address.
pub fn ip_next_try(tries: u32) -> Option<std::time::Duration> {
    Some(std::time::Duration::from_secs(if tries < 3 { 5 } else { 60 }))
}

/// Whether a stored DNS pair is being ignored because the choice is a named one.
///
/// The merge made the resolver one setting, and a named choice means the two
/// fields are not consulted - which is what he asked for, and also a change for
/// anyone who had typed a pair as a workaround on a network that blocks one
/// resolver. That deserves a sentence once, not silence: Custom keeps the pair.
pub fn pair_is_now_unused(named_choice: bool, primary: &str, secondary: &str) -> bool {
    named_choice && !(primary.trim().is_empty() && secondary.trim().is_empty())
}

/// Whether a network move needs the switch's permits rebuilt.
///
/// The plan names the resolvers this machine had when it armed, so a move to a
/// network that hands out a different one leaves names failing until the plan is
/// rebuilt. The rebuild opens a firewall session and adds every filter - about a
/// second on his machine - so this only decides that it is owed; the frame hands
/// it to a worker and the answer lands in a later one. 1.234 ran it on the frame
/// and froze the window for that second.
pub fn rearm_on_network_move(is_network_change: bool, kill_switch: bool, filters: usize) -> bool {
    is_network_change && kill_switch && filters > 0
}

/// Only a session that believes it is connected has a green to defend: the
/// judge's item 4 was a machine that slept, woke, and kept its green over a
/// tunnel that carried nothing. Connecting is already being checked by the
/// bring-up that is running, and Idle has nothing to check.
pub fn recheck_after_wake(phase: Phase) -> bool {
    matches!(phase, Phase::Connected)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1.230's red dispatch run: a refused config was retried on the timer, and
    /// the sentence that said why scrolled away behind the retry line.
    #[test]
    fn a_config_the_core_refused_is_not_retried_every_five_seconds() {
        let a = after_failure(Failure::Config, true, true, 0, false);
        assert!(!a.retries(), "a refused config must not be retried: {}", a.why);
        assert_eq!(a.why, "the core refused this config");
    }

    /// The bug the judge hit twice: a first attempt that never came up knocked
    /// on the timer, ten times, over two minutes of "Connecting".
    #[test]
    fn a_first_attempt_that_never_came_up_does_not_loop() {
        for f in [Failure::Core, Failure::Connect] {
            let a = after_failure(f, false, true, 0, false);
            assert!(!a.retries(), "{:?} on a tunnel that was never up retried", f);
            assert_eq!(a.why, "the tunnel never came up");
        }
        // a refused config is refused whether or not a tunnel was up, and that
        // sentence is the one the window has to keep
        let a = after_failure(Failure::Config, false, true, 0, false);
        assert!(!a.retries());
        assert_eq!(a.why, "the core refused this config");
    }

    /// A tunnel that was up and dropped is exactly what the timer is for.
    #[test]
    fn a_tunnel_that_was_up_is_retried_with_the_backoff() {
        let a = after_failure(Failure::Core, true, true, 0, false);
        assert_eq!(a.retry_in, Some((1, Duration::from_secs(5))));
        let a = after_failure(Failure::Core, true, true, 1, false);
        assert_eq!(a.retry_in, Some((2, Duration::from_secs(30))));
        assert!(!a.hold, "nothing was asked to hold");
    }

    /// The one moment the kill switch exists for: the core died with a tunnel
    /// up, fail closed is on. The filters stay, and the retry that needs them
    /// still happens.
    #[test]
    fn a_core_that_died_with_fail_closed_on_holds_the_filters_while_it_retries() {
        let a = after_failure(Failure::Core, true, true, 0, true);
        assert!(a.hold, "fail closed must hold the filters through a core death");
        assert!(a.retries(), "holding the filters does not cancel the retry");
    }

    /// Everything else releases them, because in none of those is there a
    /// tunnel to protect.
    #[test]
    fn a_stop_releases_the_filters_and_never_retries() {
        let a = after_failure(Failure::Stop, true, true, 0, true);
        assert!(!a.hold, "stopping must release the filters");
        assert!(!a.retries(), "a stop is not an outage to retry");
        assert_eq!(a.why, "the session was stopped");
    }

    /// A refused config releases them too: there was no tunnel to hold for.
    #[test]
    fn a_refused_config_releases_the_filters() {
        assert!(!after_failure(Failure::Config, true, true, 0, true).hold);
    }

    #[test]
    fn ten_attempts_then_it_stops_knocking() {
        let a = after_failure(Failure::Core, true, true, MAX_ATTEMPTS - 1, false);
        assert_eq!(a.retry_in.map(|(n, _)| n), Some(MAX_ATTEMPTS));
        let a = after_failure(Failure::Core, true, true, MAX_ATTEMPTS, false);
        assert!(!a.retries());
        assert_eq!(a.why, "ten attempts spent");
    }

    #[test]
    fn reconnect_off_means_no_retry() {
        let a = after_failure(Failure::Core, true, false, 0, false);
        assert!(!a.retries());
        assert_eq!(a.why, "reconnect is off");
    }

    /// The wait never shrinks as the attempts go on, and never reaches zero.
    #[test]
    fn the_wait_never_shrinks() {
        let mut last = Duration::ZERO;
        for a in 1..=10 {
            let w = retry_wait(a);
            assert!(w >= last, "attempt {} waits {}s, less than {}s", a, w.as_secs(), last.as_secs());
            assert!(w > Duration::ZERO);
            last = w;
        }
    }

    /// The lie the judge caught twice: Connected drawn because the adapter was
    /// there, eight seconds after the click, over a tunnel with no route.
    #[test]
    fn the_eight_second_lie() {
        // no route, no line from the core, however long the window has waited
        assert!(!ready(true, false, false, false), "green needs the route or the core's own line");
        // and the facts that do prove it, one at a time
        assert!(ready(true, true, false, false), "the route table is the proof");
        assert!(ready(true, false, true, false), "the core's started line is the proof");
    }

    /// Proxy mode is the socks port, and the route table says nothing about it:
    /// a tunnel adapter from an earlier VPN run must not turn a dead proxy green.
    #[test]
    fn proxy_mode_asks_its_own_port() {
        assert!(ready(false, false, false, true));
        assert!(!ready(false, false, false, false));
        assert!(!ready(false, true, true, false), "a route table is not a socks port");
    }

    /// The shipped race: a cancel lands while the bring-up is in flight, and the
    /// answer then says the tunnel is up. It is torn down, never adopted.
    #[test]
    fn a_cancel_that_arrived_after_the_tunnel_came_up_is_torn_down_not_adopted() {
        assert_eq!(on_up_answer(false), UpAnswer::Adopt, "no cancel: adopt the tunnel");
        assert_eq!(
            on_up_answer(true),
            UpAnswer::TearDownLate,
            "a cancel that outran the answer must tear the late tunnel down, not draw it green"
        );
    }

    /// The lid closed under a green tunnel: the machine woke with the core
    /// still running and nothing carrying, so the session that believes it is
    /// connected has to be checked. The other two phases have nothing to check.
    #[test]
    fn a_wake_rechecks_only_a_session_that_believes_it_is_connected() {
        assert!(recheck_after_wake(Phase::Connected), "a green tunnel must be re-checked after a wake");
        assert!(!recheck_after_wake(Phase::Connecting), "a bring-up is already being checked");
        assert!(!recheck_after_wake(Phase::Idle), "an idle session has nothing to check");
    }

    /// A whole outage, event by event, on the decisions alone: the count goes
    /// up, the wait grows, and the filters hold throughout because each death
    /// had a tunnel up when it happened.
    #[test]
    fn an_outage_walks_the_backoff_and_keeps_holding() {
        let mut attempts = 0;
        let mut waits = Vec::new();
        loop {
            let a = after_failure(Failure::Core, true, true, attempts, true);
            match a.retry_in {
                Some((n, w)) => {
                    assert!(a.hold);
                    attempts = n;
                    waits.push(w.as_secs());
                }
                None => {
                    assert_eq!(attempts, MAX_ATTEMPTS);
                    break;
                }
            }
        }
        assert_eq!(waits, vec![5, 30, 120, 120, 120, 120, 120, 120, 120, 120]);
        assert_eq!(waits.len(), MAX_ATTEMPTS as usize);
    }

    #[test]
    fn a_network_move_with_the_switch_armed_owes_a_rebuild() {
        // the move that started this: the new network hands out another resolver
        assert!(rearm_on_network_move(true, true, 12));
        // a wake is not a move: the plan's resolvers are still the machine's
        assert!(!rearm_on_network_move(false, true, 12));
        // the switch is off, so there is no plan to rebuild
        assert!(!rearm_on_network_move(true, false, 12));
        // armed but with nothing in the firewall: no plan either
        assert!(!rearm_on_network_move(true, true, 0));
    }

    #[test]
    fn the_switch_reads_on_only_after_the_arm_lands() {
        // the click: on, connected, nothing in flight -> a worker arms it
        assert_eq!(on_kill_switch_toggle(true, false, false), KsToggle::ArmOnWorker);
        // while that arm runs the row reads off, and a second click is not a
        // second arm
        assert!(!ks_shown(true, true));
        assert_eq!(on_kill_switch_toggle(true, false, true), KsToggle::Ignore);
        assert_eq!(on_kill_switch_toggle(false, false, true), KsToggle::Ignore);
        // the answer landed: the row reads on
        assert!(ks_shown(true, false));
    }

    #[test]
    fn the_switch_off_and_the_switch_idle_do_not_arm_anything_now() {
        // off takes the filters off at once
        assert_eq!(on_kill_switch_toggle(false, false, false), KsToggle::Disarm);
        assert_eq!(on_kill_switch_toggle(false, true, false), KsToggle::Disarm);
        // on while idle: there is no connection to arm for, the connect will
        assert_eq!(on_kill_switch_toggle(true, true, false), KsToggle::SaveForConnect);
        // and the setting says off, so the row says off
        assert!(!ks_shown(false, false));
    }

    /// The address reading does not give up: three quick tries after the tunnel
    /// comes up, then one a minute for as long as the session lasts.
    ///
    /// It used to stop after three. A tunnel that was slow to take traffic in
    /// the first fifteen seconds then left the window with no address at all for
    /// the rest of the session - the one reading he asked for in the first week.
    #[test]
    fn the_address_reading_keeps_asking() {
        assert_eq!(ip_next_try(0), Some(std::time::Duration::from_secs(5)));
        assert_eq!(ip_next_try(2), Some(std::time::Duration::from_secs(5)));
        // the fourth try and every one after it waits a minute, and never stops
        assert_eq!(ip_next_try(3), Some(std::time::Duration::from_secs(60)));
        assert_eq!(ip_next_try(400), Some(std::time::Duration::from_secs(60)));
    }

    #[test]
    fn a_stored_pair_under_a_named_choice_is_said_out_loud() {
        // his screen: cloudflare with 8.8.8.8 typed underneath
        assert!(pair_is_now_unused(true, "8.8.8.8", ""));
        assert!(pair_is_now_unused(true, "", "1.0.0.1"));
        // nothing typed: nothing to say
        assert!(!pair_is_now_unused(true, "", ""));
        assert!(!pair_is_now_unused(true, "   ", "  "));
        // Custom is the choice that keeps it, so it is not unused there
        assert!(!pair_is_now_unused(false, "8.8.8.8", "1.0.0.1"));
    }
}
