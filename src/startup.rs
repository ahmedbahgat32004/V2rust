//! What this app does about its own leftovers when it starts.
//!
//! A run that is killed rather than closed can leave two things behind: a core
//! process still holding the tunnel adapter, and the adapter itself. Either one
//! makes the next connect fail with "Cannot create a file when that file
//! already exists", which reads to the user as the app being broken.
//!
//! The scope is deliberately small. Only processes whose image sits in this
//! app's own folder, started before this app, and never this process. Only the
//! adapter this app creates. Nothing else on the machine is looked at, and when
//! there is nothing to clean the app says nothing at all.

use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

/// The one thing that decides whether a leftover adapter may be removed: a
/// connection that has claimed the tunnel, and the removal, cannot both be in
/// flight.
///
/// A plain flag could not do this. The sweep read the flag, found it clear, and
/// then spent a second in the removal while the connect claimed the tunnel and
/// the core created the adapter underneath it: the check and the destructive
/// step were two separate moments, so the sweep removed a live adapter at
/// 14:30:30 on the user's machine. Holding this lock across the removal makes
/// the two moments one: either the sweep finishes before the claim and removes
/// only what was already there, or the claim lands first and the sweep stands
/// down. There is no order in which both can be true.
#[derive(Default)]
pub struct Gate(Mutex<bool>);

impl Gate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(false)))
    }

    /// A connection is starting. Waits only while a sweep is in the middle of a
    /// removal, which is exactly the case where starting before it finishes is
    /// what breaks the tunnel.
    pub fn claim(&self) {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *g = true;
    }

    /// Read under the same lock as the removal. The Windows sweep and the tests
    /// use these two; a lib built without them has no caller, which is why the
    /// attribute is here rather than a warning in every build.
    #[allow(dead_code)]
    fn claimed(&self) -> bool {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Take the lock for the whole check-and-remove. The guard is held for as
    /// long as the removal takes, on purpose.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn lock(&self) -> std::sync::MutexGuard<'_, bool> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What a cleanup run found and did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    pub cores: usize,
    pub adapter: bool,
    /// a connection had already started, so the sweep left the adapter alone
    pub stood_down: bool,
}

impl Cleaned {
    pub fn nothing(&self) -> bool {
        self.cores == 0 && !self.adapter && !self.stood_down
    }

    /// The one line the log gets, or nothing when nothing was found. A silent
    /// start is the normal case and must stay silent.
    pub fn line(&self) -> Option<String> {
        if self.nothing() {
            return None;
        }
        let mut parts = Vec::new();
        if self.cores > 0 {
            parts.push(format!(
                "Stopped {} core process{} left behind by an earlier run.",
                self.cores,
                if self.cores == 1 { "" } else { "es" }
            ));
        }
        if self.adapter {
            parts.push("Removed the tunnel adapter an earlier run left behind.".to_string());
        }
        if self.stood_down {
            parts.push(
                "A connection had already started, so the startup sweep left the tunnel adapter alone."
                    .to_string(),
            );
        }
        Some(parts.join(" "))
    }
}

/// Look for our own leftovers in the background and report only what was
/// actually cleaned. Runs on its own thread so nothing about the window waits
/// for PowerShell, and is only ever called when this process is the one
/// instance: if another copy is running, its core is not stale and must not be
/// touched.
/// `session` is set the moment a connection starts. This sweep exists for a run
/// that died, and a run that is connecting is not that: removing the adapter it
/// has just created kills the tunnel the user is waiting for. That is exactly
/// what happened at 18:09:17 on the user's machine, so the flag is checked
/// immediately before the destructive step and again by the caller's line.
pub fn begin(
    exe_dir: &std::path::Path,
    tun: &str,
    #[cfg_attr(not(windows), allow(unused_variables))] gate: Arc<Gate>,
) -> Receiver<Cleaned> {
    let (tx, rx) = channel();
    let dir = exe_dir.to_string_lossy().to_string();
    let tun = tun.to_string();
    std::thread::spawn(move || {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut done = Cleaned::default();
        #[cfg(windows)]
        {
            if let Ok((cores, _left)) = crate::netfix::kill_stray_cores(&dir, std::process::id()) {
                done.cores = cores;
            }
            // The adapter only goes once no core of ours is still holding it,
            // and never once a connection of this run has claimed the tunnel.
            // The lock is held across the removal so a connect that starts
            // while the sweep is working waits for it instead of losing the
            // adapter it has just created.
            {
                let claimed = gate.lock();
                if *claimed {
                    done.stood_down = true;
                } else if let Ok(found) = crate::netfix::clear_tunnel_adapter(&tun) {
                    done.adapter = found;
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&dir, &tun);
        }
        let _ = tx.send(done);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole point of the gate: a connect cannot claim the tunnel while a
    /// removal is in flight, and a removal cannot start once the tunnel is
    /// claimed. This is the check-then-act race that removed a live adapter at
    /// 14:30:30 on his machine, written as a test.
    #[test]
    fn a_claim_cannot_land_inside_a_removal() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let g = Gate::new();
        // the sweep, holding the gate for the length of its removal
        let held = g.lock();
        let done = Arc::new(AtomicBool::new(false));
        let g2 = g.clone();
        let d2 = done.clone();
        let t = std::thread::spawn(move || {
            g2.claim();
            d2.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(
            !done.load(Ordering::SeqCst),
            "the connect claimed the tunnel while a removal was in flight"
        );
        drop(held);
        t.join().unwrap();
        assert!(done.load(Ordering::SeqCst));
        assert!(g.claimed());
    }

    #[test]
    fn nothing_found_says_nothing() {
        assert_eq!(Cleaned::default().line(), None);
        assert!(Cleaned::default().nothing());
    }

    #[test]
    fn a_stopped_core_is_one_sentence() {
        let c = Cleaned { cores: 1, adapter: false, stood_down: false };
        assert_eq!(
            c.line().as_deref(),
            Some("Stopped 1 core process left behind by an earlier run.")
        );
        let c = Cleaned { cores: 2, adapter: false, stood_down: false };
        assert_eq!(
            c.line().as_deref(),
            Some("Stopped 2 core processes left behind by an earlier run.")
        );
    }

    #[test]
    fn the_adapter_alone_is_worth_saying() {
        let c = Cleaned { cores: 0, adapter: true, stood_down: false };
        assert_eq!(
            c.line().as_deref(),
            Some("Removed the tunnel adapter an earlier run left behind.")
        );
    }

    #[test]
    fn standing_down_is_said_in_its_own_words() {
        let c = Cleaned { cores: 0, adapter: false, stood_down: true };
        assert!(!c.nothing());
        let l = c.line().expect("a line");
        assert!(l.contains("A connection had already started"), "{l}");
        assert!(!l.contains("Removed the tunnel adapter"), "{l}");
    }

    #[test]
    fn both_are_one_line_not_two() {
        let c = Cleaned { cores: 1, adapter: true, stood_down: false };
        let l = c.line().unwrap();
        assert!(l.contains("core process"));
        assert!(l.contains("tunnel adapter"));
        assert!(!l.contains('\n'));
    }
}
