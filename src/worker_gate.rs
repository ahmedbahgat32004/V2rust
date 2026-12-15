//! Closing down the workers a window may have in flight before the process exits.
//!
//! The failure this exists for: a quit that arrives while a bring-up is still on
//! its worker. The worker then arms the kill switch and spawns the core after the
//! window has already released the network, and what is left behind is a core
//! holding the fixed ports, so the next connect fails with "Port N is already in
//! use by another program". The flag goes first and the drain second, so the
//! worker is told to stop before its next step and the process does not leave
//! while it still holds a child.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Tell a worker to stop, then wait, briefly, for its answer.
///
/// Returns true when the worker answered inside the budget. The wait is bounded
/// on purpose: a worker can be inside a name lookup that cannot be interrupted,
/// and a quit that hangs is worse than a quit that says it did not wait.
pub fn stop_and_drain<T>(cancel: &AtomicBool, rx: Option<Receiver<T>>, budget: Duration) -> bool {
    cancel.store(true, Ordering::Relaxed);
    match rx {
        Some(rx) => drain(rx, budget),
        None => false,
    }
}

/// Wait for a worker that cannot be cancelled, only waited for. A stop's worker
/// always finishes on its own; the question is only whether it finished in time.
pub fn drain<T>(rx: Receiver<T>, budget: Duration) -> bool {
    match rx.recv_timeout(budget) {
        Ok(_) => true,
        // the sender is gone: the worker is done, however it ended
        Err(RecvTimeoutError::Disconnected) => true,
        Err(RecvTimeoutError::Timeout) => false,
    }
}

/// The deadline a caller should hand `drain` when it has a hard exit of its own
/// coming: the wait has to finish before the watchdog fires, or the process dies
/// mid-drain and the answer is lost anyway.
pub fn budget_before(deadline: Instant, share: f32) -> Duration {
    let left = deadline.saturating_duration_since(Instant::now());
    left.mul_f32(share.clamp(0.05, 0.9))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::sync::Arc;

    /// The sequence the quit path depends on: the flag is visible to the worker
    /// before the drain returns, so the worker stops instead of starting its next
    /// step after the window has already released the network.
    #[test]
    fn the_flag_is_seen_before_the_answer_is_waited_for() {
        let cancel = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel::<&'static str>();
        let c = cancel.clone();
        let s = seen.clone();
        std::thread::spawn(move || {
            while !c.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            s.store(true, Ordering::Relaxed);
            let _ = tx.send("stopped");
        });
        let answered = stop_and_drain(&cancel, Some(rx), Duration::from_millis(500));
        assert!(answered, "the worker answered inside the budget");
        assert!(seen.load(Ordering::Relaxed), "the worker never saw the flag");
    }

    /// A worker that cannot answer in time must not hold the quit: the wait is
    /// bounded and it says so.
    #[test]
    fn a_worker_that_does_not_answer_does_not_hold_the_quit() {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel::<u8>();
        // the sender stays alive and silent, the shape of a worker stuck in a
        // lookup it cannot interrupt
        let _keep = tx;
        let t0 = Instant::now();
        let answered = stop_and_drain(&cancel, Some(rx), Duration::from_millis(60));
        let took = t0.elapsed();
        assert!(!answered, "a silent worker must report as unanswered");
        assert!(took < Duration::from_millis(600), "the wait was not bounded: {took:?}");
        // the half that matters most: the worker was told to stop anyway
        assert!(cancel.load(Ordering::Relaxed));
    }

    /// With no worker at all there is nothing to wait for, and the flag still
    /// goes up so a worker started a moment later sees it.
    #[test]
    fn no_worker_means_no_wait_but_the_flag_still_goes_up() {
        let cancel = Arc::new(AtomicBool::new(false));
        let t0 = Instant::now();
        assert!(!stop_and_drain::<u8>(&cancel, None, Duration::from_secs(5)));
        assert!(t0.elapsed() < Duration::from_millis(50));
        assert!(cancel.load(Ordering::Relaxed));
    }

    /// A worker that died without sending counts as done: there is nothing left
    /// to wait for, and the quit should not spend its whole budget on it.
    #[test]
    fn a_dead_worker_counts_as_answered() {
        let (tx, rx) = channel::<u8>();
        drop(tx);
        let t0 = Instant::now();
        assert!(drain(rx, Duration::from_secs(5)));
        assert!(t0.elapsed() < Duration::from_millis(50));
    }
}
