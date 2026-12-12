//! Waiting for a network that is not up yet.
//!
//! A window that starts with Windows can be running before the machine has a
//! default route: the Run key fires, the Scheduled Task fires, and DHCP is still
//! negotiating. The app used to connect on its very first frame regardless, so a
//! cold boot handed the core a name it could not resolve and let it fail at it.
//!
//! What it waits for is the condition, not a number: a default route, and the
//! server's name answering (an address needs only the route). A warm start finds
//! both true on the first check and waits for nothing at all, which is why this
//! is not a sleep with a number in it.
//!
//! The budget is a bound, not a plan: after it, the app connects anyway and says
//! so, because a network that never comes up is a thing to report, not a thing
//! to hide behind a spinner.

use std::net::{IpAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

/// How long the launch path will wait before it gives up and connects anyway.
pub const BUDGET: Duration = Duration::from_secs(20);

/// Whether the machine has a route out.
///
/// A UDP socket that is connected and never sent to makes the stack choose the
/// source address it would use, and an unspecified answer means it has none -
/// which is the whole question, asked without touching the network.
pub fn has_route() -> bool {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("1.1.1.1:80")?;
            s.local_addr()
        })
        .map(|a| !a.ip().is_unspecified())
        .unwrap_or(false)
}

/// Whether an address still has to be looked up before it can be dialled.
pub fn needs_lookup(addr: &str) -> bool {
    addr.trim().parse::<IpAddr>().is_err()
}

/// Wait for the network, up to `budget`. `Ok` carries how long it took, so the
/// log can say a cold boot cost four seconds instead of leaving it to guesswork.
pub fn wait_until_ready(addr: &str, budget: Duration) -> Result<Duration, String> {
    let start = Instant::now();
    let name = needs_lookup(addr);
    loop {
        if has_route() {
            let ready = if name {
                (addr.trim(), 0u16)
                    .to_socket_addrs()
                    .map(|mut a| a.next().is_some())
                    .unwrap_or(false)
            } else {
                true
            };
            if ready {
                return Ok(start.elapsed());
            }
        }
        if start.elapsed() >= budget {
            return Err(if name {
                format!(
                    "no default route or no answer for {} after {} s",
                    addr.trim(),
                    budget.as_secs()
                )
            } else {
                format!("no default route after {} s", budget.as_secs())
            });
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_not_a_name_and_a_name_is_not_an_address() {
        assert!(!needs_lookup("1.2.3.4"));
        assert!(!needs_lookup(" 2001:db8::1 "));
        assert!(needs_lookup("nl1.example.com"));
        assert!(needs_lookup(""));
    }

    #[test]
    fn a_budget_that_is_already_spent_fails_with_the_address_in_the_message() {
        // a name that cannot resolve, and no time to wait for it
        let e = wait_until_ready("nothing.invalid.example", Duration::ZERO).unwrap_err();
        assert!(e.contains("nothing.invalid.example"), "{e}");
        assert!(e.contains("0 s"), "{e}");
    }

    #[test]
    fn an_address_only_needs_a_route() {
        // an address never triggers a lookup, so the only thing that can hold it
        // up is the route: with one it is ready at once, without one the message
        // names the route and not the address
        if has_route() {
            assert!(wait_until_ready("203.0.113.9", Duration::ZERO).is_ok());
        } else {
            let e = wait_until_ready("203.0.113.9", Duration::ZERO).unwrap_err();
            assert!(e.contains("no default route"), "{e}");
            assert!(!e.contains("203.0.113.9"), "{e}");
        }
    }
}
