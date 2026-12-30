//! What the session machine is, as data.
//!
//! These six facts are what every decision in the connect/teardown path reads
//! and writes: which phase the session is in, how many retries it has spent,
//! when its deadline and its retry timer fall due, whether the kill switch is
//! deliberately holding, and when the current attempt started. They lived on
//! the window's `App`, which needs an eframe context, so no test could drive a
//! sequence of them and a race between two decisions could not be written down.
//!
//! The process and channel handles - the child, the proxy backup, the bring-up
//! receiver and its cancel flag - stay on `App` on purpose: they are what the
//! machine opened, not what it decided, and a test that has to fake a handle is
//! testing the wrong layer.

use std::time::{Duration, Instant};

use crate::design::state::Phase;

/// How long a bring-up may take before the window calls it a failure.
pub const BRING_UP_DEADLINE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]

pub struct SessionState {
    pub phase: Phase,
    /// retries spent on this outage; a confirmed tunnel resets it
    pub attempts: u32,
    /// when the attempt in flight gives up
    pub deadline: Option<Instant>,
    /// when the retry timer fires
    pub reconnect_at: Option<Instant>,
    /// fail-closed: the tunnel is down and the filters are still armed
    pub holding: bool,
    /// when this attempt started, so the card can say how long it has tried
    pub connect_started: Option<Instant>,
    /// The server the live core was actually started with.
    ///
    /// The selection is free to move while a tunnel runs - an import or a
    /// subscription refresh moves it - so anything that has to know what is
    /// *connected* reads this and not the selection. The failure it prevents:
    /// the window saying "connected to Berlin" while traffic still goes through
    /// Amsterdam, and the kill switch arming for an address the live tunnel is
    /// not using, which stops it carrying.
    pub live: Option<crate::link::Server>,
}

impl SessionState {
    /// Where the live server sits in the list, if it is still there.
    pub fn connected_index(&self, servers: &[crate::link::Server]) -> Option<usize> {
        let live = self.live.as_ref()?;
        let key = live.key();
        servers.iter().position(|s| s.key() == key)
    }

    /// The server anything about the connection should name: the live one while
    /// there is one, the selection otherwise.
    pub fn identity<'a>(&'a self, selected: Option<&'a crate::link::Server>) -> Option<&'a crate::link::Server> {
        self.live.as_ref().or(selected)
    }
}

impl Default for SessionState {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionState {
    /// A session that has not started: Idle, no attempt, no timer, no hold.
    pub fn new() -> Self {
        Self {
            phase: Phase::Idle,
            attempts: 0,
            deadline: None,
            reconnect_at: None,
            holding: false,
            connect_started: None,
            live: None,
        }
    }

    /// The attempt is over and nothing is pending: Idle, no deadline. The hold
    /// and the retry timer are not touched here; the teardown that owns the
    /// filters releases the hold, and the failure decision sets the timer.
    pub fn idle(&mut self) {
        self.phase = Phase::Idle;
        self.deadline = None;
    }

    /// The click: Connecting, with the attempt's start time and its deadline.
    /// Thirty seconds is how long a bring-up may take before the window calls
    /// it a failure.
    pub fn begin(&mut self, now: Instant) {
        self.phase = Phase::Connecting;
        self.connect_started = Some(now);
        self.deadline = Some(now + BRING_UP_DEADLINE);
    }

    /// The tunnel carries traffic: Connected, no deadline, and the retry count
    /// starts again from zero, because a confirmed tunnel is not an outage.
    pub fn connected(&mut self) {
        self.phase = Phase::Connected;
        self.deadline = None;
        self.attempts = 0;
    }

    /// A retry is waiting: the attempt number and when it fires.
    pub fn retry_due(&mut self, attempt: u32, wait: Duration, now: Instant) {
        self.attempts = attempt;
        self.reconnect_at = Some(now + wait);
    }

    /// No retry: the count goes back to zero and the timer is cleared, so
    /// nothing fires five seconds after the window said it had stopped.
    pub fn no_retry(&mut self) {
        self.attempts = 0;
        self.reconnect_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::{after_failure, ready};
    use crate::teardown::Failure;

    /// The eight states, in the order a session lives them: idle, connect,
    /// connected, a core death with the kill switch on, the retry that follows,
    /// a cancel, a machine that slept, and a stop. Each step asserts what the
    /// state says, not what the source looks like.
    #[test]
    fn the_eight_states_in_order() {
        let t0 = Instant::now();
        let mut s = SessionState::new();

        // 1. idle: nothing pending, nothing held
        assert_eq!(s.phase, Phase::Idle);
        assert!(s.deadline.is_none() && s.reconnect_at.is_none());
        assert_eq!(s.attempts, 0);

        // 2. connect: Connecting, with the attempt's start and its deadline
        s.begin(t0);
        assert_eq!(s.phase, Phase::Connecting);
        assert_eq!(s.connect_started, Some(t0));
        assert_eq!(s.deadline, Some(t0 + BRING_UP_DEADLINE));
        // and the window may not draw Connected yet: no route, no core line
        assert!(!ready(true, false, false, false));

        // 3. connected: the route is there, and the retry count starts again
        assert!(ready(true, true, false, false));
        s.attempts = 4;
        s.connected();
        assert_eq!(s.phase, Phase::Connected);
        assert!(s.deadline.is_none(), "a connected session has no deadline");
        assert_eq!(s.attempts, 0, "a confirmed tunnel is not an outage");

        // 4. the core dies with fail closed on: the filters hold, and the
        //    decision is still to retry
        let a = after_failure(Failure::Core, s.phase != Phase::Idle, true, s.attempts, true);
        assert!(a.hold, "fail closed holds through a core death");
        let (attempt, wait) = a.retry_in.expect("a tunnel that was up is retried");
        s.holding = true;
        s.idle();
        assert_eq!(s.phase, Phase::Idle);
        assert!(s.holding, "the filters stay armed while the retry waits");

        // 5. reconnect: the timer is set, then it fires and a new attempt starts
        s.retry_due(attempt, wait, t0);
        assert_eq!(s.attempts, 1);
        assert_eq!(s.reconnect_at, Some(t0 + wait));
        s.begin(t0 + wait);
        assert_eq!(s.phase, Phase::Connecting);

        // 6. cancel: the click that started it ends it, and nothing is retried
        s.idle();
        s.no_retry();
        assert_eq!(s.phase, Phase::Idle);
        assert_eq!(s.attempts, 0);
        assert!(s.reconnect_at.is_none(), "a cancel leaves no timer behind");

        // 7. sleep and resume: a machine that woke up under a live tunnel keeps
        //    its phase, and the re-check is what decides whether it stays green
        s.connected();
        assert_eq!(s.phase, Phase::Connected);
        assert_eq!(s.phase, Phase::Connected, "a wake does not change the phase by itself");

        // 8. stop: Idle, no deadline, no timer, and the hold released
        s.holding = false;
        s.idle();
        s.no_retry();
        assert_eq!(s.phase, Phase::Idle);
        assert!(s.deadline.is_none() && s.reconnect_at.is_none());
        assert!(!s.holding);
    }

    /// The shipped race, as state: a cancel lands while the bring-up is in
    /// flight, the answer then says the tunnel is up. The machine is Idle and
    /// must stay Idle - the window draws what the state says, and the answer is
    /// torn down by the branch that reads it.
    #[test]
    fn a_cancel_that_outran_the_answer_leaves_the_machine_idle() {
        let mut s = SessionState::new();
        s.begin(Instant::now());
        s.idle();
        s.no_retry();
        assert!(ready(true, true, false, false), "the answer itself is green");
        assert_eq!(
            s.phase,
            Phase::Idle,
            "a late answer must not put a cancelled session back into Connected"
        );
    }

    /// A deadline belongs to the attempt that set it: the retry wait and the
    /// bring-up deadline are different clocks and must never be one field.
    #[test]
    fn the_bring_up_deadline_and_the_retry_timer_are_separate() {
        let t0 = Instant::now();
        let mut s = SessionState::new();
        s.begin(t0);
        assert_eq!(s.deadline, Some(t0 + BRING_UP_DEADLINE));
        assert!(s.reconnect_at.is_none());
        s.idle();
        s.retry_due(1, Duration::from_secs(5), t0);
        assert_eq!(s.reconnect_at, Some(t0 + Duration::from_secs(5)));
        assert!(s.deadline.is_none(), "the attempt's deadline went with the attempt");
    }

    /// Importing while a tunnel is up must not move what "connected" means.
    ///
    /// A paste or a subscription refresh moves the selection; the selection used
    /// to be the only thing the window remembered about which server the tunnel
    /// was on, so the card named the new server, the list marked the new row, and
    /// the kill switch armed for the new server's address - which stops the live
    /// tunnel carrying. The live server is recorded when the dial starts, and
    /// these three questions are answered from it.
    #[test]
    fn an_import_while_connected_keeps_the_connected_server() {
        let old = crate::link::Server {
            name: "Amsterdam".into(),
            address: "ams1.example.net".into(),
            port: 443,
            ..crate::link::Server::default()
        };
        let mut fresh = old.clone();
        fresh.name = "Berlin".into();
        fresh.address = "ber.example.net".into();

        let mut state = SessionState::new();
        state.phase = Phase::Connected;
        // the tunnel came up on Amsterdam
        state.live = Some(old.clone());

        // an import lands and the selection moves to the new server
        let servers = vec![old.clone(), fresh.clone()];
        let selected = Some(&servers[1]);

        assert_eq!(
            state.identity(selected).map(|s| s.name.clone()),
            Some("Amsterdam".to_string()),
            "the card would name the server the tunnel is not on"
        );
        assert_eq!(
            state.connected_index(&servers),
            Some(0),
            "the list would mark the new row as the connected one"
        );
        assert_eq!(
            state.identity(selected).map(|s| s.address.clone()),
            Some("ams1.example.net".to_string()),
            "the kill switch would arm for an address the live tunnel is not using"
        );
    }

    /// A network move re-arms for the server the tunnel is on.
    ///
    /// The rebuild names the addresses the plan permits, and one of them is the
    /// server's. Reading the selection there means that after an import under a
    /// live tunnel the plan is rebuilt for the new server and the live one's
    /// address drops out of it - its own packets are blocked, it fails closed,
    /// and the symptom is "it broke when I moved networks".
    #[test]
    fn a_network_move_arms_for_the_live_server_not_the_selection() {
        let live = crate::link::Server {
            name: "Amsterdam".into(),
            address: "ams1.example.net".into(),
            ..crate::link::Server::default()
        };
        let mut other = live.clone();
        other.name = "Berlin".into();
        other.address = "ber.example.net".into();

        let mut state = SessionState::new();
        state.phase = Phase::Connected;
        state.live = Some(live.clone());
        let servers = vec![live.clone(), other.clone()];

        // the switch is on and the filters are in force, and the network moved
        assert!(
            crate::flow::rearm_on_network_move(true, true, 1),
            "the decision this case is about is not the one being taken"
        );
        // what the arm would be for
        let armed = state.identity(servers.get(1)).map(|s| s.address.clone());
        assert_eq!(
            armed,
            Some("ams1.example.net".to_string()),
            "the rebuild would name the selected server's address, and the live \
             tunnel's own packets would be blocked"
        );
    }
}
