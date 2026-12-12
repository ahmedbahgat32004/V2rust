//! Two small pieces of the traffic accounting that are worth testing on their
//! own: how an unnamed socket is labelled, and how the bytes the connection
//! table could not explain are worked out.

/// How a row is labelled when the process behind a socket cannot be named.
///
/// A socket with pid 0 belongs to no process: Windows reports pid 0 for sockets
/// it has already torn down. Those all go under one "Other" row, so the list
/// never shows a program called "pid 0". Anything else says plainly that the
/// name is unknown and keeps the pid, which is still useful in a report.
pub fn display_name(pid: u32, resolved: Option<&str>) -> String {
    match resolved.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None if pid == 0 => "Other".to_string(),
        None => format!("Unknown program (pid {pid})"),
    }
}

/// What the connection table could not explain.
///
/// The core's own totals are the truth for a session; the per-program rows
/// explain them. The difference is bytes from connections that opened and
/// closed between two readings, and it is reported as "Other" rather than
/// dropped, so the rows always add up to the total the user sees.
pub fn residual(total: (u64, u64), seen: (u64, u64)) -> (u64, u64) {
    (
        total.0.saturating_sub(seen.0),
        total.1.saturating_sub(seen.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_with_no_process_is_other_not_pid_zero() {
        assert_eq!(display_name(0, None), "Other");
        assert_eq!(display_name(0, Some("")), "Other");
        assert_eq!(display_name(0, Some("   ")), "Other");
        assert!(!display_name(0, None).contains("pid"));
    }

    #[test]
    fn an_unnamed_process_says_so_and_keeps_the_pid() {
        assert_eq!(display_name(4212, None), "Unknown program (pid 4212)");
    }

    #[test]
    fn a_named_process_is_its_name() {
        assert_eq!(display_name(4212, Some("chrome")), "chrome");
        assert_eq!(display_name(4, Some(" System ")), "System");
    }

    #[test]
    fn the_residual_is_what_the_rows_could_not_explain() {
        assert_eq!(residual((1000, 40), (900, 40)), (100, 0));
        assert_eq!(residual((1000, 40), (1000, 40)), (0, 0));
        // a reading that saw more than the totals never produces a negative
        assert_eq!(residual((10, 10), (50, 10)), (0, 0));
    }

    #[test]
    fn the_rows_plus_the_residual_are_the_total() {
        let total = (8_388_608u64, 40_960u64);
        let seen = (7_900_000u64, 40_960u64);
        let (dn, up) = residual(total, seen);
        assert_eq!(seen.0 + dn, total.0);
        assert_eq!(seen.1 + up, total.1);
    }
}
