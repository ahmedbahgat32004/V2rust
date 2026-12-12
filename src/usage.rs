//! Real byte counters for the tunnel, straight from the OS interface table.
//!
//! These are the counters Windows keeps on the adapter itself, so they are the
//! bytes that actually crossed the tunnel, not an estimate. Reading them costs
//! one call and no extra process.

#[cfg(windows)]
pub fn read_tunnel(tun: &str) -> Option<(u64, u64)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetIfTable2, MIB_IF_TABLE2,
    };
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let count = (*table).NumEntries as usize;
        let rows = (*table).Table.as_ptr();
        let want: Vec<u16> = tun.encode_utf16().collect();
        let mut found = None;
        for i in 0..count {
            let row = &*rows.add(i);
            let alias = &row.Alias;
            let len = alias
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(alias.len());
            if len == want.len() && alias[..len] == want[..] {
                found = Some((row.InOctets, row.OutOctets));
                break;
            }
        }
        FreeMibTable(table as *const core::ffi::c_void);
        found
    }
}

#[cfg(not(windows))]
pub fn read_tunnel(_tun: &str) -> Option<(u64, u64)> {
    None
}

/// "12.4 MB"
pub fn fmt_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    let f = n as f64;
    if f < KB {
        format!("{n} B")
    } else if f < KB * KB {
        format!("{:.1} KB", f / KB)
    } else if f < KB * KB * KB {
        format!("{:.1} MB", f / (KB * KB))
    } else {
        format!("{:.2} GB", f / (KB * KB * KB))
    }
}

/// "00:12:34"
/// Compact form for the rail, where the column is 60 px wide.
pub fn fmt_short(n: u64) -> String {
    const KB: f64 = 1024.0;
    let f = n as f64;
    if f < KB {
        format!("{n}B")
    } else if f < KB * KB {
        format!("{:.1}K", f / KB)
    } else if f < KB * KB * KB {
        format!("{:.2}M", f / (KB * KB))
    } else {
        format!("{:.2}G", f / (KB * KB * KB))
    }
}

pub fn fmt_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_read_sensibly() {
        assert_eq!(fmt_bytes(0), "0 B");
        assert_eq!(fmt_bytes(999), "999 B");
        assert_eq!(fmt_bytes(1024), "1.0 KB");
        assert_eq!(fmt_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(fmt_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
    }

    #[test]
    fn duration_is_clock_shaped() {
        assert_eq!(fmt_duration(0), "00:00:00");
        assert_eq!(fmt_duration(61), "00:01:01");
        assert_eq!(fmt_duration(3661), "01:01:01");
        assert_eq!(fmt_duration(360000), "100:00:00");
    }
}

/// Does the tunnel adapter own the default route right now?
///
/// This is the moment the tunnel is actually carrying traffic: Windows will
/// send an unrouted packet into the adapter, not out of the physical one. It is
/// stronger than "the adapter exists", which is true as soon as the interface is
/// created, before any route is installed, and true for a leftover adapter from
/// an earlier run.
#[cfg(windows)]
pub fn tunnel_owns_default_route(tun: &str) -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetBestInterface, GetIfTable2, MIB_IF_TABLE2,
    };
    unsafe {
        let mut best: u32 = 0;
        // 0.0.0.0 has no route of its own: the best route to it is the default
        // route, and its interface index is the answer we want
        if GetBestInterface(0, &mut best) != 0 || best == 0 {
            return false;
        }
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return false;
        }
        let count = (*table).NumEntries as usize;
        let rows = (*table).Table.as_ptr();
        let want: Vec<u16> = tun.encode_utf16().collect();
        let mut owns = false;
        for i in 0..count {
            let row = &*rows.add(i);
            let alias = &row.Alias;
            let len = alias.iter().position(|&c| c == 0).unwrap_or(alias.len());
            if len == want.len() && alias[..len] == want[..] {
                owns = row.InterfaceIndex == best;
                break;
            }
        }
        FreeMibTable(table as *const core::ffi::c_void);
        owns
    }
}

#[cfg(not(windows))]
pub fn tunnel_owns_default_route(_tun: &str) -> bool {
    false
}
