//! The stop's answer channel, and the rule that closes it.
//!
//! A stop runs its teardown on a worker and answers on a channel the frame
//! polls. More than one worker can be in flight - a cancel the bring-up
//! outran, a failure that arrives while a stop is still finishing - so each
//! worker gets its own channel and the frame watches all of them. A worker's
//! channel closes when that worker is gone, whether it answered or died, which
//! is what makes "no answer and no worker" visible at all.
//!
//! The rule matters because `connect` reads this as its gate: while a teardown
//! is still finishing, a connect would race it for the proxy and the adapter, so
//! it is refused with a sentence. It used to be one shared channel, opened on
//! the first stop and kept open by the app's own sender so a second worker could
//! answer on it. The receiving end only closed when it saw the sending end drop,
//! which never happened, so the channel stayed open for the life of the process
//! and every connect after the first stop was refused. This type is that rule in
//! one place, with its own tests, instead of bookkeeping spread over a frame
//! body.

use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

/// What the frame found when it asked for an answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer<T> {
    /// No worker has answered yet. One or more may still be running.
    Empty,
    /// A worker answered. Its answer is here, and the frame does what it says.
    Done(T),
    /// A worker ended without answering, so the machine may be half released.
    /// That is said rather than assumed away.
    Lost,
}

/// Every teardown worker that has been started and has not answered.
pub struct Answers<T> {
    open: Vec<Receiver<T>>,
}

impl<T: Send + 'static> Default for Answers<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + 'static> Answers<T> {
    pub fn new() -> Self {
        Self { open: Vec::new() }
    }

    /// Hand a worker its own sending end. The receiving end stays here, so a
    /// worker that dies without sending is seen as a closed channel rather than
    /// as silence that never ends.
    pub fn start(&mut self) -> Sender<T> {
        let (tx, rx) = channel();
        self.open.push(rx);
        tx
    }

    /// Whether a teardown is still finishing. This is the gate a connect reads.
    pub fn busy(&self) -> bool {
        !self.open.is_empty()
    }

    /// How many workers have been started and not answered.
    pub fn live(&self) -> usize {
        self.open.len()
    }

    /// The frame's poll: one answer per call, oldest channel first.
    pub fn poll(&mut self) -> Answer<T> {
        let mut i = 0;
        while i < self.open.len() {
            match self.open[i].try_recv() {
                Ok(v) => {
                    self.open.remove(i);
                    return Answer::Done(v);
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    // the worker is gone and it never sent: its teardown did not
                    // finish, or it finished in a way that lost the answer
                    self.open.remove(i);
                    return Answer::Lost;
                }
            }
        }
        Answer::Empty
    }

    /// Take every receiving end, for the quit path that drains them before
    /// exiting. Nothing is left open afterwards.
    pub fn take_all(&mut self) -> Vec<Receiver<T>> {
        std::mem::take(&mut self.open)
    }
}
