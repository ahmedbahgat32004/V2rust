//! Which adapter the core's outbound dial leaves by, named in the config.
//!
//! `route.auto_detect_interface` already binds the outbound to the interface the
//! core detected, and his own bundle shows it running ("network: updated default
//! interface Wi-Fi, index 15"). What it does not do is let us choose the adapter,
//! say which one was chosen, or notice when the choice was wrong. NetMod does
//! the same thing explicitly and prints it; this module is that half.
//!
//! The field is `bind_interface`, and the core honours it per dial by name. That
//! was measured, not assumed: with the pinned 1.14.9 core, a direct outbound
//! bound to `eth0` reached 1.1.1.1:443, bound to `lo` it failed with no route,
//! and bound to a name that does not exist it failed every dial with
//! `dial tcp 1.1.1.1:443: route ip+net : no such network interface`.
//!
//! That last line is why the name written into the config is verified against
//! the adapter list read in the same breath: a wrong name fails every dial,
//! while no name at all fails exactly the way today does.

/// One adapter, as Windows names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub index: u32,
    pub name: String,
    /// the interface is up
    pub up: bool,
    /// a software loopback adapter, which is never the one to bind
    pub loopback: bool,
}

/// The adapter a packet to this address would leave by, as an index.
#[cfg(windows)]
pub fn best_index(ip: std::net::Ipv4Addr) -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::GetBestInterface;
    // GetBestInterface takes the destination in network order
    let mut best: u32 = 0;
    let rc = unsafe { GetBestInterface(u32::from_ne_bytes(ip.octets()), &mut best) };
    if rc != 0 || best == 0 {
        None
    } else {
        Some(best)
    }
}

#[cfg(not(windows))]
pub fn best_index(_ip: std::net::Ipv4Addr) -> Option<u32> {
    None
}

/// Every adapter on this machine.
#[cfg(windows)]
pub fn adapters() -> Vec<Adapter> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    let mut out = Vec::new();
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return out;
        }
        let count = (*table).NumEntries as usize;
        let rows = (*table).Table.as_ptr();
        for i in 0..count {
            let row = &*rows.add(i);
            let alias = &row.Alias;
            let len = alias.iter().position(|&c| c == 0).unwrap_or(alias.len());
            out.push(Adapter {
                index: row.InterfaceIndex,
                name: String::from_utf16_lossy(&alias[..len]),
                up: row.OperStatus == 1, // IfOperStatusUp
                loopback: row.Type == IF_TYPE_SOFTWARE_LOOPBACK,
            });
        }
        FreeMibTable(table as *const core::ffi::c_void);
    }
    out
}

#[cfg(not(windows))]
pub fn adapters() -> Vec<Adapter> {
    Vec::new()
}

/// The adapter to bind to, or nothing.
///
/// Nothing is a real answer and the safe one: a name that does not resolve in
/// the core fails every dial, while no name leaves the core's own detection
/// doing what it does today. So the index has to be in the list we just read,
/// the adapter has to be up, it must not be loopback, and it must not be the
/// tunnel's own adapter - binding the outbound to the tunnel would send the
/// handshake into the tunnel it is building.
pub fn choose(list: &[Adapter], index: Option<u32>, tunnel_name: &str) -> Option<Adapter> {
    let index = index?;
    let a = list.iter().find(|a| a.index == index)?;
    if !a.up || a.loopback || a.name.eq_ignore_ascii_case(tunnel_name) {
        return None;
    }
    Some(a.clone())
}

/// What the log says about the choice, either way.
///
/// The failing case carries the whole list, because a bundle from a machine
/// where the choice failed has to say why: which adapters existed, which index
/// the default route pointed at, and which of them were up.
pub fn line(chosen: Option<&Adapter>, list: &[Adapter], index: Option<u32>) -> String {
    match chosen {
        Some(a) => format!(
            "outbound bound to {} (index {}) for this session: the dial to the server cannot be taken into the tunnel it is building.",
            a.name, a.index
        ),
        None => {
            let seen = if list.is_empty() {
                "no adapters were readable".to_string()
            } else {
                list.iter()
                    .map(|a| {
                        format!(
                            "{} (index {}, {}, {})",
                            a.name,
                            a.index,
                            if a.up { "up" } else { "down" },
                            if a.loopback { "loopback" } else { "not loopback" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            format!(
                "could not name the interface for the dial, so the core's own detection is used: {}; the default route points at {}.",
                seen,
                match index {
                    Some(i) => format!("index {i}"),
                    None => "nothing readable".to_string(),
                }
            )
        }
    }
}

/// Detect the adapter for this server address, and the line to log.
///
/// Returns the name to write into the config (empty when nothing should be
/// written) and the sentence for the log, which names the adapter or the whole
/// list it could not choose from.
pub fn detect(server_ip: std::net::Ipv4Addr, tunnel_name: &str) -> (String, String) {
    let list = adapters();
    let index = best_index(server_ip);
    let chosen = choose(&list, index, tunnel_name);
    let text = line(chosen.as_ref(), &list, index);
    (chosen.map(|a| a.name).unwrap_or_default(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wifi() -> Adapter {
        Adapter { index: 15, name: "Wi-Fi".into(), up: true, loopback: false }
    }
    fn tun() -> Adapter {
        Adapter { index: 40, name: "V2RayRust".into(), up: true, loopback: false }
    }
    fn loopback() -> Adapter {
        Adapter { index: 1, name: "Loopback Pseudo-Interface 1".into(), up: true, loopback: true }
    }
    fn down() -> Adapter {
        Adapter { index: 22, name: "Ethernet 2".into(), up: false, loopback: false }
    }

    /// The four ways a name is not to be written, and the one way it is.
    #[test]
    fn only_an_adapter_that_is_up_physical_and_not_the_tunnel_is_named() {
        let list = vec![loopback(), wifi(), down(), tun()];
        assert_eq!(choose(&list, Some(15), "V2RayRust"), Some(wifi()), "the default route's adapter");
        assert_eq!(choose(&list, Some(40), "V2RayRust"), None, "never the tunnel's own adapter");
        assert_eq!(choose(&list, Some(1), "V2RayRust"), None, "never loopback");
        assert_eq!(choose(&list, Some(22), "V2RayRust"), None, "never a down adapter");
        assert_eq!(choose(&list, Some(99), "V2RayRust"), None, "never an index that is not there");
        assert_eq!(choose(&list, None, "V2RayRust"), None, "nothing readable is nothing to bind");
        // and the tunnel is recognised by name, in any case
        let upper = Adapter { name: "V2RAYRUST".into(), ..tun() };
        assert_eq!(choose(&[upper], Some(40), "V2RayRust"), None);
    }

    /// The line has to be usable from a bundle either way: which adapter, or
    /// which ones existed when none could be chosen.
    #[test]
    fn the_line_names_the_adapter_or_the_whole_list() {
        let list = vec![loopback(), wifi(), down(), tun()];
        let good = line(choose(&list, Some(15), "V2RayRust").as_ref(), &list, Some(15));
        assert!(good.contains("outbound bound to Wi-Fi (index 15)"), "{good}");
        let bad = line(None, &list, Some(99));
        assert!(bad.contains("could not name the interface"), "{bad}");
        assert!(bad.contains("Wi-Fi (index 15, up, not loopback)"), "{bad}");
        assert!(bad.contains("V2RayRust (index 40, up, not loopback)"), "{bad}");
        assert!(bad.contains("Ethernet 2 (index 22, down, not loopback)"), "{bad}");
        assert!(bad.contains("the default route points at index 99"), "{bad}");
        let empty = line(None, &[], None);
        assert!(empty.contains("no adapters were readable"), "{empty}");
        assert!(empty.contains("the default route points at nothing readable"), "{empty}");
    }
}
