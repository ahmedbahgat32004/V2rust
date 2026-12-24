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

use std::time::Instant;

use crate::design::state::Phase;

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
        }
    }

    /// Forget the attempt: the phase goes Idle and both timers are cleared.
    /// The hold is not touched here; it is released by the teardown that owns
    /// the filters.
    pub fn idle(&mut self) {
        self.phase = Phase::Idle;
        self.deadline = None;
        self.connect_started = None;
    }
}
