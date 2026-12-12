//! One instance at a time.
//!
//! The first launch owns a loopback port. A second launch cannot bind it, asks
//! the running app to come forward, and leaves, so there is never a second
//! window or a second tray icon. If the port is held by some other program the
//! app still starts: refusing to run is worse than a second window, so the
//! hand-shake has to be answered in our own words before we stand down.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

/// Fixed so both launches agree without any shared file.
pub const PORT: u16 = 47311;

const ASK: &[u8] = b"show\n";
const ANSWER: &[u8] = b"ok\n";

/// What happened when this launch tried to take the port.
pub enum Claim {
    /// Nobody else has it: this is the one instance, and it owns the listener.
    First(TcpListener),
    /// A running V2RayRust answered the hand-shake and is coming forward.
    AlreadyRunning,
    /// Something that is not us holds the port. Run anyway.
    Taken,
}

pub fn claim(port: u16) -> Claim {
    match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => Claim::First(l),
        Err(_) => {
            if ask(port) {
                Claim::AlreadyRunning
            } else {
                Claim::Taken
            }
        }
    }
}

/// Ask whoever holds the port to come forward. True only when a V2RayRust
/// instance answered; a bare TCP connect is not enough, because any other
/// program can hold the port.
pub fn ask(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else {
        return false;
    };
    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = s.set_read_timeout(Some(Duration::from_millis(900)));
    if s.write_all(ASK).and_then(|_| s.flush()).is_err() {
        return false;
    }
    let mut buf = [0u8; 16];
    let got = s.read(&mut buf).unwrap_or(0);
    &buf[..got] == ANSWER
}

/// Answer hand-shakes for as long as the app runs. `on_show` is called for
/// every real request, on this thread; it must be quick and thread-safe.
pub fn serve(listener: TcpListener, on_show: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 16];
            let got = s.read(&mut buf).unwrap_or(0);
            if got > 0 && buf[..got].starts_with(b"show") {
                let _ = s.write_all(ANSWER);
                let _ = s.flush();
                on_show();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A port nobody is using right now.
    fn free_port() -> u16 {
        TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .expect("a free port")
    }

    #[test]
    fn the_first_launch_owns_the_port() {
        let port = free_port();
        match claim(port) {
            Claim::First(_l) => {}
            _ => panic!("nothing was listening, so this launch should own the port"),
        }
    }

    #[test]
    fn a_second_launch_finds_the_running_one() {
        let port = free_port();
        let Claim::First(listener) = claim(port) else {
            panic!("the first claim must own the port");
        };
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        serve(listener, move || {
            h.fetch_add(1, Ordering::SeqCst);
        });
        // give the thread a moment to start accepting
        std::thread::sleep(Duration::from_millis(80));
        assert!(ask(port), "a running instance answers the hand-shake");
        assert!(matches!(claim(port), Claim::AlreadyRunning));
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hits.load(Ordering::SeqCst), 2, "each request asks for the window once");
    }

    #[test]
    fn a_stranger_on_the_port_does_not_stop_the_app() {
        let port = free_port();
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind");
        // a program that accepts and says nothing at all
        std::thread::spawn(move || {
            for _s in listener.incoming().flatten() {
                std::thread::sleep(Duration::from_millis(400));
            }
        });
        std::thread::sleep(Duration::from_millis(80));
        assert!(!ask(port), "silence is not a V2RayRust answer");
        assert!(matches!(claim(port), Claim::Taken), "so the app starts normally");
    }

    #[test]
    fn nothing_listening_means_no_answer() {
        assert!(!ask(free_port()));
    }
}
