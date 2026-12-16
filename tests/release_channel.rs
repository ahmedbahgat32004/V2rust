//! The stop's answer channel, and the connect that reads it as a gate.
//!
//! The bug this guards against: the channel used to close only when the frame
//! saw the sending end drop, and the app keeps a sender of its own so a second
//! teardown worker can answer on the open channel. The drop therefore never
//! came, the channel stayed open for the life of the process, and every connect
//! after the first stop was refused with "the last stop is still finishing".
//! These tests drive a real worker through the real channel and then ask the
//! gate the question a connect asks it.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use v2rayrust::releasechan::{Answer, Answers};

/// The gate a connect reads: `session.rs` refuses to start while a teardown is
/// still finishing. One line, and this is the state it reads.
fn connect(q: &Answers<u32>) -> Result<(), &'static str> {
    if q.busy() {
        return Err("the last stop is still finishing. Try again in a moment.");
    }
    Ok(())
}

/// Poll the way the frame body does, until the answer lands or the budget runs
/// out.
fn poll_until_done(q: &mut Answers<u32>, budget: Duration) -> u32 {
    let start = Instant::now();
    loop {
        match q.poll() {
            Answer::Done(v) => return v,
            Answer::Empty => {
                assert!(
                    start.elapsed() < budget,
                    "no answer arrived within {budget:?}"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
            Answer::Lost => panic!("a worker ended without answering"),
        }
    }
}

fn worker(q: &mut Answers<u32>, answer: u32) -> Sender<u32> {
    let tx = q.start();
    let t = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        let _ = t.send(answer);
    });
    tx
}

#[test]
fn the_connect_after_one_teardown_is_not_refused() {
    let mut q = Answers::new();
    assert_eq!(connect(&q), Ok(()), "a fresh app connects");
    let tx = worker(&mut q, 7);
    assert!(q.busy(), "a teardown that has not answered is in the way");
    assert!(connect(&q).is_err(), "a connect during a stop is refused");

    assert_eq!(poll_until_done(&mut q, Duration::from_secs(5)), 7);
    drop(tx);
    assert_eq!(
        connect(&q),
        Ok(()),
        "after the teardown answered, the next connect has to be allowed: the channel closes \
         with the last answer, not when a sender drops that this app never drops"
    );
    assert!(!q.busy());
    assert_eq!(q.live(), 0);
}

#[test]
fn two_workers_on_one_generation_close_it_with_the_second_answer() {
    let mut q = Answers::new();
    let a = worker(&mut q, 1);
    let b = worker(&mut q, 2);
    assert_eq!(q.live(), 2);

    let first = poll_until_done(&mut q, Duration::from_secs(5));
    assert!(first == 1 || first == 2);
    assert!(
        q.busy(),
        "one worker is still finishing, so the channel stays open for its answer"
    );
    assert!(connect(&q).is_err());

    let second = poll_until_done(&mut q, Duration::from_secs(5));
    assert_ne!(first, second);
    drop((a, b));
    assert_eq!(connect(&q), Ok(()), "both answered, so the stop is over");
}

#[test]
fn a_worker_that_dies_without_answering_is_reported_and_the_channel_closes() {
    let mut q = Answers::new();
    let tx = q.start();
    drop(tx);
    assert_eq!(
        q.poll(),
        Answer::Lost,
        "a worker that ended without answering is reported, not waited on forever"
    );
    assert_eq!(connect(&q), Ok(()), "a dead worker does not block the next connect");
}

#[test]
fn a_finished_generation_does_not_leak_into_the_next_one() {
    let mut q = Answers::new();
    let tx = worker(&mut q, 9);
    assert_eq!(poll_until_done(&mut q, Duration::from_secs(5)), 9);
    drop(tx);

    // the next stop opens its own channel
    let tx2 = q.start();
    assert!(q.busy(), "a new teardown opens a new channel");
    assert!(connect(&q).is_err());
    tx2.send(10).unwrap();
    assert_eq!(poll_until_done(&mut q, Duration::from_secs(5)), 10);
    assert_eq!(connect(&q), Ok(()));
}

#[test]
fn the_quit_path_can_take_the_receiver_and_nothing_is_left_open() {
    let mut q = Answers::new();
    let _tx = q.start();
    assert_eq!(q.take_all().len(), 1, "the quit path drains the channel");
    assert!(!q.busy(), "and nothing is left behind");
    assert_eq!(connect(&q), Ok(()));
}
