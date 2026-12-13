//! One instance at a time.
//!
//! The first launch owns a loopback port. A second launch cannot bind it, asks
//! the running app to come forward, and leaves, so there is never a second
//! window or a second tray icon. If the port is held by some other program the
//! app still starts: refusing to run is worse than a second window, so the
//! hand-shake has to be answered in our own words before we stand down.
//!
//! The port is a fixed number, so any process on the machine can open it and
//! say "show", which brought the window to the front. No data and no action
//! left the app, but a window somebody else moved is still theirs to move, so
//! the hand-shake now carries a key that lives in the app's own data folder.
//! Windows keeps that folder to this user, so another user's process cannot
//! read the key - and a process running as this user can read everything the
//! key would protect anyway, which is why the key is not a password and is not
//! treated as one.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Fixed so both launches agree without any shared file.
pub const PORT: u16 = 47311;

/// The key both launches agree on, inside the app's data folder.
pub const KEY_FILE: &str = "instance.key";

const ANSWER: &[u8] = b"ok\n";

/// How long the key is, in hex characters.
const KEY_LEN: usize = 32;

/// The hand-shake a launch sends, with the key when there is one.
fn ask_line(key: Option<&str>) -> Vec<u8> {
    match key {
        Some(k) => format!("show {k}\n").into_bytes(),
        None => b"show\n".to_vec(),
    }
}

/// The key from the data folder, or one made now and kept there. `None` when
/// the system will not provide random bytes and there is no key yet: the
/// hand-shake then runs without one and the caller says so in the log, because
/// a key built from the clock is the first thing anyone guessing knows.
pub fn key(dir: &Path) -> Option<String> {
    let path = dir.join(KEY_FILE);
    if let Ok(t) = std::fs::read_to_string(&path) {
        let k = t.trim();
        if k.len() == KEY_LEN && k.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(k.to_string());
        }
    }
    let mut raw = [0u8; KEY_LEN / 2];
    if !crate::secret::random_bytes(&mut raw) {
        return None;
    }
    let k: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&path, &k);
    Some(k)
}

/// What happened when this launch tried to take the port.
pub enum Claim {
    /// Nobody else has it: this is the one instance, and it owns the listener.
    First(TcpListener),
    /// A running V2RayRust answered the hand-shake and is coming forward.
    AlreadyRunning,
    /// Something that is not us holds the port. Run anyway.
    Taken,
}

pub fn claim(port: u16, key: Option<&str>) -> Claim {
    match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => Claim::First(l),
        Err(_) => {
            if ask(port, key) {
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
pub fn ask(port: u16, key: Option<&str>) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else {
        return false;
    };
    let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = s.set_read_timeout(Some(Duration::from_millis(900)));
    if s.write_all(&ask_line(key)).and_then(|_| s.flush()).is_err() {
        return false;
    }
    let mut buf = [0u8; 16];
    let got = s.read(&mut buf).unwrap_or(0);
    &buf[..got] == ANSWER
}

/// Answer hand-shakes for as long as the app runs. `on_show` is called for
/// every real request, on this thread; it must be quick and thread-safe.
pub fn serve(listener: TcpListener, key: Option<&str>, on_show: impl Fn() + Send + 'static) {
    let want = ask_line(key);
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 64];
            let got = s.read(&mut buf).unwrap_or(0);
            // the whole line, key included: a stranger that knows the port can
            // guess "show", and the key is the part it cannot guess
            if got > 0 && got == want.len() && buf[..got] == want[..] {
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

    const KEY: &str = "0123456789abcdef0123456789abcdef";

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
        match claim(port, Some(KEY)) {
            Claim::First(_l) => {}
            _ => panic!("nothing was listening, so this launch should own the port"),
        }
    }

    #[test]
    fn a_second_launch_finds_the_running_one() {
        let port = free_port();
        let Claim::First(listener) = claim(port, Some(KEY)) else {
            panic!("the first claim must own the port");
        };
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        serve(listener, Some(KEY), move || {
            h.fetch_add(1, Ordering::SeqCst);
        });
        // give the thread a moment to start accepting
        std::thread::sleep(Duration::from_millis(80));
        assert!(ask(port, Some(KEY)), "a running instance answers the hand-shake");
        assert!(matches!(claim(port, Some(KEY)), Claim::AlreadyRunning));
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
        assert!(!ask(port, Some(KEY)), "silence is not a V2RayRust answer");
        assert!(matches!(claim(port, Some(KEY)), Claim::Taken), "so the app starts normally");
    }

    /// The finding this closes: knowing the port is not enough. A hand-shake
    /// without the key, or with the wrong one, gets no answer and does not
    /// bring the window forward.
    #[test]
    fn a_handshake_without_the_key_gets_nothing() {
        let port = free_port();
        let Claim::First(listener) = claim(port, Some(KEY)) else {
            panic!("the first claim must own the port");
        };
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        serve(listener, Some(KEY), move || {
            h.fetch_add(1, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(80));
        assert!(!ask(port, None), "no key, no answer");
        assert!(
            !ask(port, Some("ffffffffffffffffffffffffffffffff")),
            "a wrong key is no key"
        );
        assert!(ask(port, Some(KEY)), "and the key the app made is answered");
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hits.load(Ordering::SeqCst), 1, "only the real one moved the window");
    }

    /// A key already in the data folder is the one used, so two launches agree
    /// without either of them making a new one. A damaged key file is not
    /// trusted: it is replaced, or - on a build with no system generator -
    /// there is no key at all and the caller is told.
    #[test]
    fn an_existing_key_is_reused_and_a_damaged_one_is_not() {
        let d = std::env::temp_dir().join(format!("v2r-instance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(KEY_FILE), KEY).unwrap();
        assert_eq!(key(&d), Some(KEY.to_string()));
        std::fs::write(d.join(KEY_FILE), "not a key").unwrap();
        let got = key(&d);
        assert_ne!(got.as_deref(), Some("not a key"));
        if let Some(k) = got {
            assert_eq!(k.len(), KEY_LEN);
            assert!(k.chars().all(|c| c.is_ascii_hexdigit()));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nothing_listening_means_no_answer() {
        assert!(!ask(free_port(), Some(KEY)));
    }
}
