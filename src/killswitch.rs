//! The kill switch: while it is on and a VPN session is up, nothing leaves the
//! physical adapter except what the tunnel itself needs.
//!
//! Why the Windows Filtering Platform and not firewall rules: a firewall block
//! rule beats an allow rule, so "block everything except the server" cannot be
//! written with rules - the server gets blocked too and the connection never
//! comes up. WFP can express it (block, then permit by weight), and it has the
//! property this feature needs most: the filters belong to a *dynamic* session,
//! so they are removed by the kernel the moment this process ends, including a
//! kill or a crash. A crashed app therefore cannot leave the machine offline.
//!
//! What is here: `plan` is the whole decision, as data, and it is tested. The
//! `wfp` module below only turns that plan into calls, so the part that can be
//! wrong about policy is not the part that is unsafe.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// One thing the tunnel needs to be allowed while everything else is blocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Permit {
    /// the server's own address and port: without this the tunnel cannot dial
    Server,
    /// loopback, so the core's own SOCKS and stats ports keep working
    Loopback,
    /// traffic whose source is the tunnel's own address: it is already inside
    /// the tunnel, so blocking it would block the whole point of the switch.
    /// Without this permit the blanket block stops every connection an app
    /// makes, because the authorisation happens before the route is chosen and
    /// the packet is on its way into the tunnel when it is judged.
    Tunnel,
    /// the local network: a printer, a NAS, the router
    Lan,
    /// DHCP, so the machine keeps its lease while the tunnel is up
    Dhcp,
    /// multicast and mDNS (224.0.0.0/4 and ff00::/8 on UDP 5353): a Chromecast,
    /// a printer, local discovery. Now that the switch really arms, without
    /// this permit it stops them and reads as the app breaking the network.
    Multicast,
    /// the core's own process, by the path of its exe.
    ///
    /// This is the permit that makes the switch safe to turn on. Permitting the
    /// server by address and port assumes the core dials exactly that address on
    /// exactly that port, over exactly that protocol, from a session that was
    /// authorised after the filters went on - and every one of those assumptions
    /// has failed in the field: a rotating CDN address, a second address from a
    /// second lookup, a QUIC flow, a socket that existed before the switch. A
    /// user turned the switch on and the tunnel's own socket was aborted by the
    /// host a second later, then every dial timed out, with sixteen filters that
    /// all looked right.
    ///
    /// The core *is* the tunnel. Permitting it by app id is what "nothing leaves
    /// except the tunnel" actually means, and it cannot be defeated by an
    /// address the core chooses for itself.
    ///
    /// What this permit did NOT do: cure the run that started all this. The user
    /// then reported a failure with the switch off from the start - no arm line
    /// at all - so the switch was never the whole cause of that session, and the
    /// failure came back at the handshake with the far end closing the
    /// connection. This is hardening: a permit built from an address and a port
    /// cannot cover a rotating CDN address or a socket that predates the arming,
    /// and the switch must never be able to kill the tunnel it is guarding.
    Core,
}

/// Everything the switch will do, decided here and nowhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub server: Option<(IpAddr, u16)>,
    /// The path of the core's exe, which is permitted by app id. The switch is
    /// armed with this even when the server is a name that has not been resolved
    /// yet, because the permit does not depend on the address.
    pub core: Option<String>,
    /// The address of the DoH endpoint the core will dial for its own lookups.
    /// Named here because the packet layer has no app id: a permit by path
    /// cannot be repeated there, and the tunnel's own DNS is the one flow that
    /// must never be held back.
    pub doh: Option<IpAddr>,
    /// Plain resolver addresses the core may send queries to, on port 53.
    pub dns: Vec<IpAddr>,
    pub permits: Vec<Permit>,
}

/// The plan for one session. `server` is the address the core will actually
/// dial, which is the resolved address, not the name in the link.
pub fn plan(server: Option<(IpAddr, u16)>) -> Plan {
    plan_with_core(server, None)
}

/// The plan for a real session: the server address the core will dial, and the
/// path of the core itself.
pub fn plan_with_core(server: Option<(IpAddr, u16)>, core: Option<String>) -> Plan {
    plan_full(server, core, None, Vec::new())
}

/// The whole plan, including the two addresses the core dials before the
/// tunnel can carry anything: its DoH endpoint and, if the resolver is a plain
/// one, that resolver.
pub fn plan_full(
    server: Option<(IpAddr, u16)>,
    core: Option<String>,
    doh: Option<IpAddr>,
    dns: Vec<IpAddr>,
) -> Plan {
    Plan {
        server,
        core,
        doh,
        dns,
        permits: vec![
            Permit::Server,
            Permit::Core,
            Permit::Loopback,
            Permit::Tunnel,
            Permit::Lan,
            Permit::Dhcp,
            Permit::Multicast,
        ],
    }
}

/// A kill switch with no server address would block the tunnel's own dial and
/// leave the user offline with the switch on: it is never armed without one.
///
/// Unless the core itself is permitted. That permit is the one that makes the
/// switch safe - it is the tunnel's own process, by app id, so it cannot be
/// defeated by the address the core chooses for itself - and a server given as a
/// name has no address to permit at this point at all.
pub fn can_arm(p: &Plan) -> bool {
    p.server.is_some() || p.core.is_some()
}

/// The same rule, as the refusal `arm` gives, kept out of the Windows-only code
/// so it can be tested where there is no firewall to ask.
///
/// This exists because the two rules disagreed: `can_arm` allowed a plan whose
/// only permit is the core, and `arm` refused that same plan with "no server
/// address to permit". Every server configured by name therefore reached the
/// window as a banner saying Windows had refused the filters, when Windows had
/// never been asked - the switch was simply never armed for those servers.
pub fn may_arm(p: &Plan) -> Result<(), String> {
    if p.server.is_none() && p.core.is_none() {
        return Err(
            "no server address and no core to permit: blocking everything would also block the tunnel's own dial, so the kill switch was not armed"
                .to_string(),
        );
    }
    Ok(())
}

/// The line the log gets when the filters go on or off, so a bug is visible
/// rather than silent.
pub fn line(on: bool, filters: usize) -> String {
    if on {
        format!("Kill switch on: {filters} filter(s) block everything except the tunnel.")
    } else {
        format!("Kill switch off: {filters} filter(s) removed.")
    }
}

/// The WFP session the filters live in is dynamic, which is what makes a crash
/// release them: the kernel tears the session down with the process. Pinned as a
/// constant so a test can assert it without a Windows build.
pub const SESSION_IS_DYNAMIC: bool = true;

/// What happened when the switch was asked to arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// filters are in force
    Armed(usize),
    /// the server's address is not one that can be permitted, so blocking
    /// everything would also block the tunnel's own dial
    NoAddress,
    /// Windows would not take it
    Refused(String),
}

/// Ask for the plan to be armed, from what the app knows: the address the core
/// will dial, and its port. A name that was never resolved cannot be permitted.
pub fn arm_for(addr: &str, port: u16) -> Outcome {
    arm_for_core(addr, port, None)
}

/// Arm the switch for a session whose core is this exe.
///
/// The address may be a name: the core permit does not depend on it, so a
/// server that has not been resolved - or that resolves to a different address
/// on the next lookup - can no longer leave the switch unarmed.
pub fn arm_for_core(addr: &str, port: u16, core: Option<&std::path::Path>) -> Outcome {
    arm_for_core_full(addr, port, core, None, &[])
}

/// The resolver addresses the packet layer has to permit.
///
/// Two sources, and the second one is the fix: what the settings say (a plain
/// resolver, or the pair typed in the DNS fields), and what this machine's adapters
/// are actually configured to use. The local-resolver permit only covers the private
/// ranges, which was right while the app's own DNS was DoH: the only port-53 traffic
/// on the wire then was a query to a resolver on the LAN. Since 1.223 the default
/// resolver is the machine's own, so a machine whose adapter carries 8.8.8.8 sends
/// its queries to a public address, and the packet layer dropped them while the
/// switch was armed. His 1.217 bundle has the switch armed and the lookups failing.
pub fn dns_to_permit(settings: &[IpAddr], adapter: &[IpAddr]) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = Vec::new();
    for ip in settings.iter().chain(adapter.iter()) {
        // loopback and the unspecified address are never a resolver on the wire:
        // one is already permitted by the loopback permit, the other is not an
        // address anything can be sent to
        if ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        if !out.contains(ip) {
            out.push(*ip);
        }
    }
    out
}

/// Parse the resolver list Windows keeps for an adapter: `8.8.8.8 8.8.4.4`,
/// `1.1.1.1,1.0.0.1`, either family, spaces or commas. Anything that is not an
/// address is dropped rather than guessed at.
pub fn parse_dns_list(text: &str) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = Vec::new();
    for part in text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Ok(ip) = part.parse::<IpAddr>() {
            if !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

/// The DNS servers this machine's adapters are configured to use.
///
/// Read from the registry rather than asked of the API: the two values below are
/// exactly what the adapter hands to a resolver, they are the ones a person edits
/// when they type 8.8.8.8 into the adapter, and reading them needs no unsafe code
/// and no elevation.
#[cfg(windows)]
pub fn system_dns_servers() -> Vec<IpAddr> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    let mut out: Vec<IpAddr> = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for root in [
        "SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces",
        "SYSTEM\\CurrentControlSet\\Services\\Tcpip6\\Parameters\\Interfaces",
    ] {
        let Ok(ifaces) = hklm.open_subkey_with_flags(root, KEY_READ) else {
            continue;
        };
        for name in ifaces.enum_keys().flatten() {
            let Ok(iface) = ifaces.open_subkey_with_flags(&name, KEY_READ) else {
                continue;
            };
            // NameServer is what was set by hand, DhcpNameServer what the network
            // handed over; both can be present, and the machine may use either
            for value in ["NameServer", "DhcpNameServer"] {
                if let Ok(text) = iface.get_value::<String, _>(value) {
                    for ip in parse_dns_list(&text) {
                        if !out.contains(&ip) {
                            out.push(ip);
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn system_dns_servers() -> Vec<IpAddr> {
    Vec::new()
}

/// The resolver addresses the last armed plan permitted, kept so the diagnostics
/// can say them rather than describe them.
static LAST_DNS: std::sync::Mutex<Vec<IpAddr>> = std::sync::Mutex::new(Vec::new());

pub fn last_dns_permits() -> Vec<IpAddr> {
    LAST_DNS
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

/// The line the bundle carries: which resolver addresses went through with the
/// switch on, so the next bundle answers "was DNS allowed out" without a guess.
pub fn dns_line() -> String {
    let d = last_dns_permits();
    if d.is_empty() {
        "nothing outside the local network: port 53 to the private ranges and link-local only"
            .to_string()
    } else {
        let list: Vec<String> = d.iter().map(|ip| format!("{ip}:53")).collect();
        format!("{} (UDP and TCP)", list.join(", "))
    }
}

/// The same, for a real session: `doh` is the address the core's own DNS goes
/// to, and `dns` the plain resolver it may ask. Both are known before the core
/// starts, which is the only moment they can be named.
/// The address of the tunnel's own DoH endpoint, kept from the last session.
/// The window can turn the switch on with no session in hand, and the packet
/// layer has no app id: without this, arming by hand would hold back the DNS of
/// a tunnel that is already running.
static LAST_DOH: std::sync::Mutex<Option<IpAddr>> = std::sync::Mutex::new(None);

/// Whether the last arm covered the session with one layer only, which the
/// window has to say out loud: a switch that is on and covers new connections
/// but not the ones already open is a smaller promise than the page makes.
static LAST_ONE_LAYER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The answer for the window, from the plan the last arm really used.
pub fn last_was_one_layer() -> bool {
    LAST_ONE_LAYER.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn arm_for_core_full(
    addr: &str,
    port: u16,
    core: Option<&std::path::Path>,
    doh: Option<IpAddr>,
    dns: &[IpAddr],
) -> Outcome {
    let ip = addr.trim().parse::<std::net::IpAddr>().ok();
    let doh = match doh {
        Some(ip) => {
            if let Ok(mut g) = LAST_DOH.lock() {
                *g = Some(ip);
            }
            Some(ip)
        }
        None => LAST_DOH.lock().ok().and_then(|g| *g),
    };
    let p = plan_full(
        ip.map(|ip| (ip, port)),
        core.map(|c| c.to_string_lossy().to_string()),
        doh,
        dns.to_vec(),
    );
    if let Ok(mut g) = LAST_DNS.lock() {
        *g = p.dns.clone();
    }
    if !can_arm(&p) {
        return Outcome::NoAddress;
    }
    LAST_ONE_LAYER.store(!packet_layer_covers(&p), std::sync::atomic::Ordering::Relaxed);
    match arm(&p) {
        Ok(n) => Outcome::Armed(n),
        Err(e) => Outcome::Refused(e),
    }
}

/// The one line the log gets for an attempt, in the existing voice.
pub fn arm_line(o: &Outcome) -> String {
    match o {
        Outcome::Armed(n) => line(true, *n),
        Outcome::NoAddress => crate::lang::tr(
            "warning: the kill switch was not armed: the server address is not one this app can allow through, so blocking everything would also block the tunnel.",
        )
        .to_string(),
        Outcome::Refused(e) => crate::lang::trf(
            "warning: the kill switch could not be armed: {}. The tunnel still runs, but nothing is blocked if it drops.",
            &[&e],
        ),
    }
}

/// The sentence for the window, because a switch that is on and not in force is
/// worse than one that is off: the user has to be told, not only the log.
///
/// The last sentence is the one that matters for a connect that fails after
/// this: the switch's own filters are what the tunnel's lookups go through, so
/// a server that suddenly cannot be reached with the switch on is the switch
/// refusing them, not the server being down.
pub fn failure_sentence(why: &str) -> String {
    crate::lang::trf(
        "The kill switch is on but Windows would not accept its filters ({}), so nothing is being blocked. The tunnel itself is fine; if it drops, traffic is not held back. If connecting fails from here, read it as the switch refusing, not as the server being unreachable. The exact message is in the log.",
        &[&why],
    )
}

/// The addresses the tunnel adapter itself carries, which is the source a
/// connection takes once the machine routes it into the tunnel. Taken from the
/// same constants the config is built from, so the switch and the core cannot
/// disagree about them.
pub fn tunnel_sources() -> Vec<(IpAddr, u8)> {
    let mut out = Vec::new();
    for a in [crate::vpn::TUN_ADDRESS, crate::vpn::TUN6_ADDRESS] {
        let host = a.split('/').next().unwrap_or("").trim();
        if let Ok(ip) = host.parse::<IpAddr>() {
            out.push((ip, if ip.is_ipv6() { 128 } else { 32 }));
        }
    }
    out
}

/// The IPv4 ranges that count as the local network. Since 1.163 they are used
/// for one thing: name resolution against the local resolver, on UDP and TCP 53.
pub const LAN4: [(Ipv4Addr, Ipv4Addr); 3] = [
    (Ipv4Addr::new(10, 0, 0, 0), Ipv4Addr::new(10, 255, 255, 255)),
    (Ipv4Addr::new(172, 16, 0, 0), Ipv4Addr::new(172, 31, 255, 255)),
    (Ipv4Addr::new(192, 168, 0, 0), Ipv4Addr::new(192, 168, 255, 255)),
];

/// and the IPv6 one: unique local addresses, fc00::/7
pub const LAN6: (Ipv6Addr, Ipv6Addr) = (
    Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0),
    Ipv6Addr::new(0xfdff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff),
);

/// One condition of one filter, as data, so the plan can be counted, compared
/// and tested without a firewall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    /// a remote address and its prefix length
    Addr(IpAddr, u8),
    /// the path of an exe, as the firewall's app id
    App(String),
    /// the local address a connection leaves with, and its prefix length
    LocalAddr(IpAddr, u8),
    Port(u16),
    /// 6 is TCP, 17 is UDP
    Proto(u8),
}

/// One filter, as data: what it is called, which family it belongs to, whether
/// it permits or blocks, its weight, and what it matches on.
///
/// `arm` adds exactly this list and returns its length, so the number the log
/// reports and the plan cannot disagree. The count used to be a hand-kept sum
/// beside the real code, and it claimed twelve filters for a plan that could
/// never be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: &'static str,
    pub v6: bool,
    /// The packet layer instead of the authorisation layer. The authorisation
    /// layer only sees a connection when it is opened, so anything already open
    /// when the switch goes on keeps going; the packet layer sees every packet
    /// of every flow, which is what closes that.
    pub transport: bool,
    pub permit: bool,
    pub weight: u8,
    pub conds: Vec<Cond>,
}

const W_BLOCK: u8 = 1;
const W_PERMIT: u8 = 15;
const TCP: u8 = 6;
const UDP: u8 = 17;

/// The two filters that let the core reach the server it dials: TCP and UDP, on
/// the family the address actually is. A v6 server used to abort the whole arm
/// here, because the v4 address was taken before the family was looked at, so
/// the v6 permit was unreachable code.
fn server_filters(ip: IpAddr, port: u16, out: &mut Vec<Filter>) {
    let v6 = ip.is_ipv6();
    let prefix = if v6 { 128 } else { 32 };
    for (proto, name) in [
        (TCP, if v6 { "permit the server, TCP (IPv6)" } else { "permit the server, TCP (IPv4)" }),
        (UDP, if v6 { "permit the server, UDP (IPv6)" } else { "permit the server, UDP (IPv4)" }),
    ] {
        out.push(Filter {
            name,
            v6,
            permit: true,
            transport: false,
            weight: W_PERMIT,
            conds: vec![Cond::Addr(ip, prefix), Cond::Port(port), Cond::Proto(proto)],
        });
    }
}

/// The filters a plan becomes, in the order they are added. This is the only
/// place the shape of the switch is decided.
pub fn filters_for(p: &Plan) -> Vec<Filter> {
    let ale = ale_filters(p);
    let mut out = ale.clone();
    out.extend(transport_filters(p, &ale));
    out
}

/// The authorisation layer: the filters that decide about a connection when it
/// is opened.
fn ale_filters(p: &Plan) -> Vec<Filter> {
    let mut out = vec![
        Filter {
            name: "block every connection (IPv4)",
            v6: false,
            permit: false,
            transport: false,
            weight: W_BLOCK,
            conds: vec![],
        },
        Filter {
            name: "block every connection (IPv6)",
            v6: true,
            permit: false,
            transport: false,
            weight: W_BLOCK,
            conds: vec![],
        },
    ];
    for permit in &p.permits {
        match permit {
            Permit::Server => {
                if let Some((ip, port)) = p.server {
                    server_filters(ip, port, &mut out);
                }
            }
            Permit::Core => {
                if let Some(path) = &p.core {
                    // one per layer: an app id matches on both, and the layers
                    // are separate filters
                    for v6 in [false, true] {
                        out.push(Filter {
                            name: if v6 {
                                "permit the core itself (IPv6)"
                            } else {
                                "permit the core itself (IPv4)"
                            },
                            v6,
                            permit: true,
                            transport: false,
                            weight: W_PERMIT,
                            conds: vec![Cond::App(path.clone())],
                        });
                    }
                }
            }
            Permit::Loopback => {
                // The address, not the loopback flag: the flag is not set on
                // the authorisation layer for every loopback connection, and
                // the app's own stats fetch to 127.0.0.1 timed out with the
                // switch on because of it. 127.0.0.0/8 is loopback in full.
                out.push(Filter {
                    name: "permit loopback (IPv4)",
                    v6: false,
                    permit: true,
                    transport: false,
                    weight: W_PERMIT,
                    conds: vec![Cond::Addr(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 0)), 8)],
                });
                out.push(Filter {
                    name: "permit loopback (IPv6)",
                    v6: true,
                    permit: true,
                    transport: false,
                    weight: W_PERMIT,
                    conds: vec![Cond::Addr(IpAddr::V6(Ipv6Addr::LOCALHOST), 128)],
                });
            }
            Permit::Tunnel => {
                for (ip, prefix) in tunnel_sources() {
                    out.push(Filter {
                        name: if ip.is_ipv6() {
                            "permit traffic inside the tunnel (IPv6)"
                        } else {
                            "permit traffic inside the tunnel (IPv4)"
                        },
                        v6: ip.is_ipv6(),
                        permit: true,
                        transport: false,
                        weight: W_PERMIT,
                        conds: vec![Cond::LocalAddr(ip, prefix)],
                    });
                }
            }
            Permit::Lan => {
                // Narrowed to what this app actually needs on the local network:
                // name resolution against the local resolver, and the link-local
                // range a device answers on before it has an address. The old
                // permit was any port, any protocol, to every private range,
                // which is a hole the size of the LAN: a printer, a camera, a
                // neighbour's router all reachable with the switch on. DHCP has
                // its own permit above, and multicast has its own below.
                for (lo, hi) in LAN4 {
                    for proto in [UDP, TCP] {
                        out.push(Filter {
                            name: "permit the local resolver",
                            v6: false,
                            permit: true,
                            transport: false,
                            weight: W_PERMIT,
                            conds: vec![
                                Cond::Addr(IpAddr::V4(lo), mask_prefix(lo, hi)),
                                Cond::Proto(proto),
                                Cond::Port(53),
                            ],
                        });
                    }
                }
                // link-local: 169.254/16 and fe80::/10, where a device answers
                // before it has been given an address
                out.push(Filter {
                    name: "permit link-local (IPv4)",
                    v6: false,
                    permit: true,
                    transport: false,
                    weight: W_PERMIT,
                    conds: vec![Cond::Addr(IpAddr::V4(Ipv4Addr::new(169, 254, 0, 0)), 16)],
                });
                out.push(Filter {
                    name: "permit link-local (IPv6)",
                    v6: true,
                    permit: true,
                    transport: false,
                    weight: W_PERMIT,
                    conds: vec![Cond::Addr(IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0)), 10)],
                });
            }
            Permit::Dhcp => {
                for port in [67u16, 68u16] {
                    out.push(Filter {
                        name: "permit DHCP",
                        v6: false,
                        permit: true,
                        transport: false,
                        weight: W_PERMIT,
                        conds: vec![Cond::Proto(UDP), Cond::Port(port)],
                    });
                }
            }
            Permit::Multicast => {
                for (ip, prefix) in [
                    (IpAddr::V4(Ipv4Addr::new(224, 0, 0, 0)), 4u8),
                    (IpAddr::V6(Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0)), 8u8),
                ] {
                    out.push(Filter {
                        name: "permit multicast and mDNS",
                        v6: ip.is_ipv6(),
                        permit: true,
                        transport: false,
                        weight: W_PERMIT,
                        conds: vec![Cond::Addr(ip, prefix), Cond::Proto(UDP), Cond::Port(5353)],
                    });
                }
            }
        }
    }
    out
}


/// Whether the packet layer can cover this session at all.
///
/// It cannot when the plan has no server address: the block at that layer would
/// drop the core's own dial to a server it has to resolve itself, and the tunnel
/// would never come up. Nothing at the packet layer knows the process, so there
/// is nothing there to permit it by. The authorisation layer still arms, because
/// it permits the core by path, and the window says which of the two is
/// covering the session.
pub fn packet_layer_covers(p: &Plan) -> bool {
    p.server.is_some()
}

/// The same rule, asked with what the window holds: the address as configured.
pub fn packet_layer_covers_addr(addr: &str) -> bool {
    addr.trim().parse::<std::net::IpAddr>().is_ok()
}

/// The sentence for the window when only one layer is covering the session.
pub fn one_layer_line() -> String {
    crate::lang::tr(
        "The switch is covering new connections only this session: the server's address could not be resolved in advance, so the packet layer is not armed and a connection that was already open is not held back.",
    )
    .to_string()
}

/// Whether the filters are in force, answered without the lock an arming holds.
///
/// The window asks this every frame. `is_armed` used to take the same mutex that
/// `arm` holds for its whole duration - opening the engine, adding every filter -
/// so a frame that arrived during an arm waited for it, which is a second of a
/// frozen window on the one path that runs while he is moving networks.
///
/// The answer comes from this flag instead: written by the thread that arms, read
/// without a lock. It must never say "not armed" while the filters are in force,
/// because the switch's own state line would then lie - so a failed re-arm keeps
/// it true, since the previous session is still exactly what is in the firewall.
#[derive(Debug, Default)]
pub struct ArmedFlag {
    on: std::sync::atomic::AtomicBool,
}

impl ArmedFlag {
    pub const fn new() -> Self {
        Self {
            on: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Called by the arming thread only, after the firewall has answered.
    pub fn set(&self, on: bool) {
        self.on.store(on, std::sync::atomic::Ordering::SeqCst);
    }

    /// The last answer the arming thread gave. Never blocks.
    pub fn armed(&self) -> bool {
        self.on.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What the frame's answer becomes after an arm attempt.
///
/// `Ok` means the filters are in: true. A failure with no previous session means
/// nothing is in the firewall, so the answer is false - that is the first arm
/// failing, and saying "armed" there would be the lie in the other direction.
/// A failure with a previous session means that session is still exactly what is
/// in force (`arm_replacing` never closes it before the new plan is complete), so
/// the answer is left alone: it stays true, and the switch's state line keeps
/// telling the truth while the old permits are the ones working.
pub fn flag_after_arm(result: &Result<usize, String>, had_old: bool) -> Option<bool> {
    match result {
        Ok(_) => Some(true),
        Err(_) if had_old => None,
        Err(_) => Some(false),
    }
}

/// One firewall, and the filter ids this app holds in it.
///
/// The handle and the ids live together because they are one thing: the filters
/// are only ours while the engine that holds them is open, and a state that
/// remembers a count without the handle is a state that can say "armed" about a
/// firewall it can no longer reach.
pub struct Held<S, I> {
    pub fw: S,
    pub ids: I,
}

/// Put a new plan's filters in a firewall that already holds the old plan's, in
/// an order that cannot leave the machine unguarded.
///
/// 1.234 opened a second session for the new plan and closed the old one. That
/// is the shape this replaces, and it was wrong in a way nothing here could see:
/// every filter goes in one fixed sublayer, the second session's add answered
/// FWP_E_ALREADY_EXISTS and was tolerated, so the sublayer stayed owned by the
/// old session - and closing a dynamic session deletes what it added, sublayer
/// and filters together. The new plan's filters went with it, the count and the
/// plan stayed, and the row read armed over a firewall with nothing in it.
///
/// So there is one engine for the process lifetime. Its new filters are added,
/// they are checked to be really in, and only then do the old ids go. A failure
/// anywhere before that leaves the old ids exactly in force and the handle held,
/// because `held` is borrowed, not taken.
pub fn swap_plan<S, I>(
    held: &mut Held<S, I>,
    add: impl Fn(&S) -> Result<I, String>,
    present: impl Fn(&S, &I) -> Result<bool, String>,
    remove: impl Fn(&S, &I),
) -> Result<(), String> {
    // the old ids are untouched by this, whatever it does
    let new = add(&held.fw)?;
    match present(&held.fw, &new) {
        Ok(true) => {}
        Ok(false) => {
            // the firewall did not keep what it said it took: take the rest of
            // this attempt out and leave the previous plan exactly as it was
            remove(&held.fw, &new);
            return Err(
                "the firewall accepted the new filters but is not holding them, so the previous plan was left in force"
                    .to_string(),
            );
        }
        Err(e) => {
            remove(&held.fw, &new);
            return Err(e);
        }
    }
    // every new filter is in the firewall: only now do the old ones go
    remove(&held.fw, &held.ids);
    held.ids = new;
    Ok(())
}

/// Add every item, and on a failure part-way take out the ones this attempt
/// added. A half-applied plan left in the firewall is a machine blocked by
/// accident, which is the one thing this module exists to avoid.
pub fn add_all<T>(
    items: &[T],
    mut add_one: impl FnMut(&T) -> Result<u64, String>,
    remove: impl Fn(u64),
) -> Result<Vec<u64>, String> {
    let mut ids = Vec::with_capacity(items.len());
    for it in items {
        match add_one(it) {
            Ok(id) => ids.push(id),
            Err(e) => {
                for id in &ids {
                    remove(*id);
                }
                return Err(e);
            }
        }
    }
    Ok(ids)
}

/// Whether arming has to replace what is already there. A second session can be
/// pointed at a different server while the first is still holding, and the
/// filters name one address: returning the old set would keep permitting the old
/// server and drop the new one.
pub fn arm_replaces(old: &Plan, new: &Plan) -> bool {
    old != new
}

/// The same switch, one layer down.
///
/// The authorisation layer only sees a connection when it is opened, so a
/// connection that was already open when the switch went on keeps going until
/// it closes - the one hole a switch like this has always had. The packet layer
/// sees every packet of every flow, so a filter there covers those too.
///
/// Nothing at that layer knows which process sent a packet: an app id is an
/// authorisation-layer condition and Windows has no equivalent there. So every
/// permit that names an address gets a twin, and the permits that are a path
/// do not - which is why the two addresses the core dials before the tunnel
/// carries anything, its DoH endpoint and its plain resolver, are named in the
/// plan by address instead.
fn transport_filters(p: &Plan, ale: &[Filter]) -> Vec<Filter> {
    if !packet_layer_covers(p) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (v6, name) in [
        (false, "block every packet (IPv4)"),
        (true, "block every packet (IPv6)"),
    ] {
        out.push(Filter {
            name,
            v6,
            transport: true,
            permit: false,
            weight: W_BLOCK,
            conds: vec![],
        });
    }
    for f in ale {
        // the two blocks: a filter with no conditions is already here in its
        // packet form, and adding it twice would only inflate the count
        if f.conds.is_empty() {
            continue;
        }
        // an app id cannot be a condition at this layer
        if f.conds.iter().any(|c| matches!(c, Cond::App(_))) {
            continue;
        }
        out.push(Filter {
            transport: true,
            ..f.clone()
        });
    }
    if let Some(ip) = p.doh {
        out.push(Filter {
            name: "permit the tunnel's own DNS (DoH)",
            v6: ip.is_ipv6(),
            transport: true,
            permit: true,
            weight: W_PERMIT,
            conds: vec![
                Cond::Addr(ip, if ip.is_ipv6() { 128 } else { 32 }),
                Cond::Port(443),
                Cond::Proto(TCP),
            ],
        });
    }
    for ip in &p.dns {
        for proto in [UDP, TCP] {
            out.push(Filter {
                name: "permit the tunnel's own resolver",
                v6: ip.is_ipv6(),
                transport: true,
                permit: true,
                weight: W_PERMIT,
                conds: vec![
                    Cond::Addr(*ip, if ip.is_ipv6() { 128 } else { 32 }),
                    Cond::Port(53),
                    Cond::Proto(proto),
                ],
            });
        }
    }
    out
}

/// The prefix length of a range: `10.0.0.0`-`10.255.255.255` is /8.
pub fn mask_prefix(lo: Ipv4Addr, hi: Ipv4Addr) -> u8 {
    // the bits the two ends share: the leading zeros of what differs
    let differ = u32::from(lo) ^ u32::from(hi);
    differ.leading_zeros() as u8
}

/// The mask for a prefix length, as an address, which is what WFP wants.
pub fn mask4(prefix: u8) -> Ipv4Addr {
    let bits = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32)) };
    Ipv4Addr::from(bits)
}

#[cfg(windows)]
pub use wfp::{arm, disarm, is_armed, sweep};

#[cfg(not(windows))]
pub fn arm(_p: &Plan) -> Result<usize, String> {
    Err("the kill switch is a Windows feature".into())
}
#[cfg(not(windows))]
pub fn disarm() -> Result<usize, String> {
    Ok(0)
}
#[cfg(not(windows))]
pub fn is_armed() -> bool {
    false
}
#[cfg(not(windows))]
pub fn sweep() -> usize {
    0
}

#[cfg(windows)]
mod wfp {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;

    /// Our own sublayer, so everything this app adds can be named, counted and
    /// (if it ever had to be) removed as one thing.
    const SUBLAYER: GUID = GUID::from_u128(0x7f3c1a52_9d64_4c0b_9a11_5b0c6a2e8d31);
    const NAME: &str = "V2RayRust kill switch";
    /// RPC_C_AUTHN_WINNT: the local machine's own authentication, which is all
    /// a local firewall session needs.
    const RPC_C_AUTHN_WINNT: u32 = 10;
    /// FWP_E_ALREADY_EXISTS: the sublayer is already there, which only happens
    /// when this same process armed twice.
    const FWP_E_ALREADY_EXISTS: u32 = 0x8032_0009;
    /// FWP_E_NULL_DISPLAY_NAME: the filter had no name, so Windows would not
    /// take it. Named here because it is the one that made the switch a no-op.
    const FWP_E_NULL_DISPLAY_NAME: u32 = 0x8032_0023;

    struct State {
        engine: HANDLE,
        /// The ids of the filters this plan put in the engine, in the order they
        /// were added. The count the log reports is this length.
        ids: Vec<u64>,
        plan: Plan,
    }
    unsafe impl Send for State {}

    static STATE: Mutex<Option<State>> = Mutex::new(None);
    /// The frame's answer, written only by the thread that arms.
    static ARMED: ArmedFlag = ArmedFlag::new();

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }






    /// Anything whose pointer ends up inside a condition has to outlive the
    /// call that uses it, so it is collected here and passed along.
    #[allow(dead_code)] // the boxes are held for their pointers, not read
    enum Keep {
        M4(Box<FWP_V4_ADDR_AND_MASK>),
        M6(Box<FWP_V6_ADDR_AND_MASK>),
        /// the wide path an app-id condition points at, and the blob that
        /// points at the path: both have to outlive the call
        App(Box<FWP_BYTE_BLOB>, Vec<u16>),
    }

    /// An app id is the exe's full path as a byte blob of UTF-16, terminator
    /// included. The pointer inside the blob points into the vector we keep.
    fn cond_app(path: &str, keep: &mut Vec<Keep>) -> FWPM_FILTER_CONDITION0 {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut blob: Box<FWP_BYTE_BLOB> = Box::new(FWP_BYTE_BLOB {
            size: (wide.len() * 2) as u32,
            data: std::ptr::null_mut(),
        });
        blob.data = wide.as_ptr() as *mut u8;
        let mut k: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
        k.fieldKey = FWPM_CONDITION_ALE_APP_ID;
        k.matchType = FWP_MATCH_EQUAL;
        k.conditionValue.r#type = FWP_BYTE_BLOB_TYPE;
        keep.push(Keep::App(blob, wide));
        // the blob is the last thing pushed, and it owns the pointer we take
        if let Some(Keep::App(b, _)) = keep.last() {
            let ptr: *mut FWP_BYTE_BLOB = &**b as *const FWP_BYTE_BLOB as *mut FWP_BYTE_BLOB;
            k.conditionValue.Anonymous.byteBlob = ptr;
        }
        k
    }

    fn cond_u8(field: GUID, match_type: i32, n: u8) -> FWPM_FILTER_CONDITION0 {
        FWPM_FILTER_CONDITION0 {
            fieldKey: field,
            matchType: match_type,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_UINT8,
                Anonymous: FWP_CONDITION_VALUE0_0 { uint8: n },
            },
        }
    }

    fn cond_u16(field: GUID, match_type: i32, n: u16) -> FWPM_FILTER_CONDITION0 {
        FWPM_FILTER_CONDITION0 {
            fieldKey: field,
            matchType: match_type,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_UINT16,
                Anonymous: FWP_CONDITION_VALUE0_0 { uint16: n },
            },
        }
    }


    fn cond_addr4(addr: Ipv4Addr, mask: Ipv4Addr) -> (FWPM_FILTER_CONDITION0, Keep) {
        let mut m = Box::new(FWP_V4_ADDR_AND_MASK {
            addr: u32::from_be_bytes(addr.octets()),
            mask: u32::from_be_bytes(mask.octets()),
        });
        let ptr = &mut *m as *mut FWP_V4_ADDR_AND_MASK;
        let c = FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
            matchType: FWP_MATCH_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_V4_ADDR_MASK,
                Anonymous: FWP_CONDITION_VALUE0_0 { v4AddrMask: ptr },
            },
        };
        (c, Keep::M4(m))
    }

    fn cond_addr6(addr: Ipv6Addr, prefix: u8) -> (FWPM_FILTER_CONDITION0, Keep) {
        let mut m = Box::new(FWP_V6_ADDR_AND_MASK {
            addr: addr.octets(),
            prefixLength: prefix,
        });
        let ptr = &mut *m as *mut FWP_V6_ADDR_AND_MASK;
        let c = FWPM_FILTER_CONDITION0 {
            fieldKey: FWPM_CONDITION_IP_REMOTE_ADDRESS,
            matchType: FWP_MATCH_EQUAL,
            conditionValue: FWP_CONDITION_VALUE0 {
                r#type: FWP_V6_ADDR_MASK,
                Anonymous: FWP_CONDITION_VALUE0_0 { v6AddrMask: ptr },
            },
        };
        (c, Keep::M6(m))
    }

 
 
    fn weight(n: u8) -> FWP_VALUE0 {
        FWP_VALUE0 {
            r#type: FWP_UINT8,
            Anonymous: FWP_VALUE0_0 { uint8: n },
        }
    }

    /// Turn the plan's conditions into the structs WFP wants, keeping every
    /// pointer they carry alive for the call that uses them.
    fn wfp_conds(conds: &[Cond], keep: &mut Vec<Keep>) -> Vec<FWPM_FILTER_CONDITION0> {
        let mut out = Vec::new();
        for c in conds {
            match c {
                Cond::Addr(IpAddr::V4(a), prefix) => {
                    let (k, kp) = cond_addr4(*a, mask4(*prefix));
                    keep.push(kp);
                    out.push(k);
                }
                Cond::Addr(IpAddr::V6(a), prefix) => {
                    let (k, kp) = cond_addr6(*a, *prefix);
                    keep.push(kp);
                    out.push(k);
                }
                Cond::App(path) => out.push(cond_app(path, keep)),
                Cond::Port(n) => {
                    out.push(cond_u16(FWPM_CONDITION_IP_REMOTE_PORT, FWP_MATCH_EQUAL, *n))
                }
                Cond::Proto(n) => {
                    out.push(cond_u8(FWPM_CONDITION_IP_PROTOCOL, FWP_MATCH_EQUAL, *n))
                }
                Cond::LocalAddr(IpAddr::V4(a), prefix) => {
                    let (mut k, kp) = cond_addr4(*a, mask4(*prefix));
                    k.fieldKey = FWPM_CONDITION_IP_LOCAL_ADDRESS;
                    keep.push(kp);
                    out.push(k);
                }
                Cond::LocalAddr(IpAddr::V6(a), prefix) => {
                    let (mut k, kp) = cond_addr6(*a, *prefix);
                    k.fieldKey = FWPM_CONDITION_IP_LOCAL_ADDRESS;
                    keep.push(kp);
                    out.push(k);
                }
            }
        }
        out
    }

    /// One filter. `conds` and `keep` are borrowed for the call only, which is
    /// all WFP needs: it copies what it is given.
    unsafe fn add(
        engine: HANDLE,
        layer: GUID,
        action: u32,
        w: u8,
        conds: &mut [FWPM_FILTER_CONDITION0],
        _keep: &[Keep],
        label: &str,
    ) -> Result<u64, String> {
        // A filter with no display name is refused outright: FWP_E_NULL_DISPLAY_NAME,
        // 0x80320023, which is what every arm of the switch returned until this
        // was set. The name is also what makes the filters readable in
        // wf.msc while the tunnel is up.
        let mut name = wide(label);
        let mut desc = wide(&format!("{NAME}: {label}"));
        let mut f: FWPM_FILTER0 = std::mem::zeroed();
        f.layerKey = layer;
        f.subLayerKey = SUBLAYER;
        f.weight = weight(w);
        f.action.r#type = action;
        f.numFilterConditions = conds.len() as u32;
        f.filterCondition = conds.as_mut_ptr();
        f.displayData.name = name.as_mut_ptr();
        f.displayData.description = desc.as_mut_ptr();
        let mut id: u64 = 0;
        let rc = FwpmFilterAdd0(engine, &f, std::ptr::null_mut(), &mut id);
        if rc != 0 {
            return Err(format!(
                "the firewall refused a filter ({label}, 0x{rc:08x}{})",
                if rc == FWP_E_NULL_DISPLAY_NAME {
                    ": FWP_E_NULL_DISPLAY_NAME"
                } else {
                    ""
                }
            ));
        }
        Ok(id)
    }

    /// Arm the plan in the one engine this process holds for its lifetime.
    ///
    /// The first arm opens the engine and the sublayer. Every later one adds the
    /// new plan's filters to the same engine and deletes the old ids only after
    /// the last add succeeded and every new id was read back. There is never a
    /// second session, so there is no sublayer-ownership question and no close
    /// that can take the new filters with it.
    pub fn arm(p: &Plan) -> Result<usize, String> {
        may_arm(p)?;
        let mut guard = STATE.lock().map_err(|_| "kill switch state".to_string())?;
        match guard.as_mut() {
            Some(s) => {
                if !arm_replaces(&s.plan, p) {
                    return Ok(s.ids.len());
                }
                let had_old = !s.ids.is_empty();
                let mut held = Held {
                    fw: s.engine,
                    ids: std::mem::take(&mut s.ids),
                };
                let done = swap_plan(
                    &mut held,
                    |engine| add_plan(*engine, p),
                    |engine, ids| all_present(*engine, ids),
                    |engine, ids| remove_ids(*engine, ids),
                );
                match done {
                    Ok(()) => {
                        s.ids = held.ids;
                        s.plan = p.clone();
                        ARMED.set(true);
                        Ok(s.ids.len())
                    }
                    Err(e) => {
                        // the handle was never let go and the old ids were never
                        // touched: they go back exactly where they were
                        s.ids = held.ids;
                        // and before the row keeps saying armed, the old plan is
                        // read back: a switch may only claim what is provably in
                        if all_present(s.engine, &s.ids).unwrap_or(false) {
                            if let Some(on) = flag_after_arm(&Err(e.clone()), had_old) {
                                ARMED.set(on);
                            }
                            Err(e)
                        } else {
                            ARMED.set(false);
                            Err(format!(
                                "{e}; and the filters that were in force before are not in the firewall either, so the switch is off"
                            ))
                        }
                    }
                }
            }
            None => {
                let engine = open_engine()?;
                let mut held = Held {
                    fw: engine,
                    ids: Vec::new(),
                };
                let done = swap_plan(
                    &mut held,
                    |engine| add_plan(*engine, p),
                    |engine, ids| all_present(*engine, ids),
                    |engine, ids| remove_ids(*engine, ids),
                );
                match done {
                    Ok(()) => {
                        let n = held.ids.len();
                        *guard = Some(State {
                            engine,
                            ids: held.ids,
                            plan: p.clone(),
                        });
                        ARMED.set(true);
                        Ok(n)
                    }
                    Err(e) => {
                        // nothing else is in this engine, so closing it takes
                        // whatever this attempt added
                        unsafe {
                            FwpmEngineClose0(engine);
                        }
                        ARMED.set(false);
                        Err(e)
                    }
                }
            }
        }
    }

    /// The dynamic session and the sublayer the filters go in. Opened once per
    /// process, closed once, and never while it holds filters.
    fn open_engine() -> Result<HANDLE, String> {
        let mut name = wide(NAME);
        unsafe {
            let mut engine: HANDLE = 0;
            let mut session: FWPM_SESSION0 = std::mem::zeroed();
            session.flags = FWPM_SESSION_FLAG_DYNAMIC;
            session.txnWaitTimeoutInMSec = 5000;
            session.displayData.name = name.as_mut_ptr();
            let rc = FwpmEngineOpen0(
                std::ptr::null(),
                RPC_C_AUTHN_WINNT,
                std::ptr::null(),
                &session,
                &mut engine,
            );
            if rc != 0 || engine == 0 {
                return Err(format!("the firewall engine refused the session (0x{rc:08x})"));
            }
            let mut sl: FWPM_SUBLAYER0 = std::mem::zeroed();
            sl.subLayerKey = SUBLAYER;
            sl.displayData.name = name.as_mut_ptr();
            sl.weight = 0x8000;
            let rc = FwpmSubLayerAdd0(engine, &sl, std::ptr::null_mut());
            // already there is only possible if something else left it behind,
            // and it is ours either way
            if rc != 0 && rc != FWP_E_ALREADY_EXISTS {
                FwpmEngineClose0(engine);
                return Err(format!("the firewall refused the sublayer (0x{rc:08x})"));
            }
            Ok(engine)
        }
    }

    /// Every filter the plan asks for, added to the engine. The ids come back so
    /// they can be read back and, later, deleted one by one; a failure part-way
    /// takes out what this attempt added.
    fn add_plan(engine: HANDLE, p: &Plan) -> Result<Vec<u64>, String> {
        let filters = filters_for(p);
        add_all(
            &filters,
            |f| {
                let mut keep = Vec::new();
                let mut conds = wfp_conds(&f.conds, &mut keep);
                let layer = match (f.transport, f.v6) {
                    (false, false) => FWPM_LAYER_ALE_AUTH_CONNECT_V4,
                    (false, true) => FWPM_LAYER_ALE_AUTH_CONNECT_V6,
                    (true, false) => FWPM_LAYER_OUTBOUND_TRANSPORT_V4,
                    (true, true) => FWPM_LAYER_OUTBOUND_TRANSPORT_V6,
                };
                let action = if f.permit { FWP_ACTION_PERMIT } else { FWP_ACTION_BLOCK };
                unsafe { add(engine, layer, action, f.weight, &mut conds, &keep, f.name) }
            },
            |id| unsafe {
                FwpmFilterDeleteById0(engine, id);
            },
        )
    }

    fn remove_ids(engine: HANDLE, ids: &[u64]) {
        for id in ids {
            unsafe {
                FwpmFilterDeleteById0(engine, *id);
            }
        }
    }

    /// Whether every one of these ids is really in the firewall. This is the
    /// proof the row rests on: an add that answered zero is a claim, and 1.234
    /// showed how far a claim can be from what the firewall holds.
    fn all_present(engine: HANDLE, ids: &[u64]) -> Result<bool, String> {
        for id in ids {
            let mut f: *mut FWPM_FILTER0 = std::ptr::null_mut();
            let rc = unsafe { FwpmFilterGetById0(engine, *id, &mut f) };
            if rc != 0 {
                return Ok(false);
            }
            if !f.is_null() {
                let mut p: *mut std::ffi::c_void = f as *mut std::ffi::c_void;
                unsafe {
                    FwpmFreeMemory0(&mut p);
                }
            }
        }
        Ok(true)
    }

    /// Close the session. Everything it added goes with it, which is the whole
    /// safety story of this module: there is nothing left to clean up later.
    pub fn disarm() -> Result<usize, String> {
        let mut guard = STATE.lock().map_err(|_| "kill switch state".to_string())?;
        ARMED.set(false);
        if let Some(s) = guard.take() {
            let n = s.ids.len();
            unsafe {
                FwpmEngineClose0(s.engine);
            }
            Ok(n)
        } else {
            Ok(0)
        }
    }

    pub fn is_armed() -> bool {
        // No lock: the window asks this every frame, and the lock is held for the
        // whole of an arm. ARMED is written by the arming thread after the
        // firewall answered, and a failed re-arm leaves it true because the
        // previous session is still exactly what is in force.
        ARMED.armed()
    }

    /// Defensive sweep at start: a dynamic session cannot outlive its process, and
/// it refuses to run while this process holds a session of its own,
    /// so there should never be anything to remove. This deletes our sublayer by
    /// key anyway, in case an older build ever added one persistently.
    pub fn sweep() -> usize {
        // A sweep exists for the leftovers of a dead process. If this process
        // holds a session, the sublayer is the live switch and deleting it would
        // silently disarm the user: that becomes fatal the day a second process
        // exists, which is what Service mode is.
        if is_armed() {
            return 0;
        }
        unsafe {
            let mut engine: HANDLE = 0;
            let mut name = wide(NAME);
            let mut session: FWPM_SESSION0 = std::mem::zeroed();
            session.flags = FWPM_SESSION_FLAG_DYNAMIC;
            session.txnWaitTimeoutInMSec = 2000;
            session.displayData.name = name.as_mut_ptr();
            let rc = FwpmEngineOpen0(
                std::ptr::null(),
                RPC_C_AUTHN_WINNT,
                std::ptr::null(),
                &session,
                &mut engine,
            );
            if rc != 0 || engine == 0 {
                return 0;
            }
            let rc = FwpmSubLayerDeleteByKey0(engine, &SUBLAYER);
            FwpmEngineClose0(engine);
            if rc == 0 {
                1
            } else {
                0
            }
        }
    }
}

#[cfg(test)]
mod swap_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A firewall with the property that broke 1.234: a filter lives in the
    /// session that added it, closing a session deletes everything it added, and
    /// the sublayer is one object with one owner - so closing the session that
    /// added the sublayer takes the sublayer and every filter in it, whoever put
    /// them there.
    #[derive(Default)]
    struct Fw {
        next: u32,
        /// session id -> the filters it added, by id and name
        sessions: Vec<(u32, Vec<(u64, String)>)>,
        sublayer_owner: Option<u32>,
        /// the number of adds to accept before answering an error
        fail_after: Option<usize>,
        adds: usize,
        /// the ids the engine handed back, by name
        ids: Vec<(u64, String)>,
        next_id: u64,
    }

    impl Fw {
        fn open(&mut self) -> u32 {
            self.next += 1;
            let id = self.next;
            self.sessions.push((id, Vec::new()));
            if self.sublayer_owner.is_none() {
                self.sublayer_owner = Some(id);
            }
            id
        }

        fn add(&mut self, session: u32, name: &str) -> Result<u64, String> {
            if let Some(n) = self.fail_after {
                if self.adds >= n {
                    return Err("the firewall refused a filter".to_string());
                }
            }
            self.adds += 1;
            self.next_id += 1;
            let id = self.next_id;
            if let Some((_, v)) = self.sessions.iter_mut().find(|(s, _)| *s == session) {
                v.push((id, name.to_string()));
            }
            self.ids.push((id, name.to_string()));
            Ok(id)
        }

        fn remove(&mut self, id: u64) {
            // by id, never by name: two plans can hold a filter of the same name
            for (_, v) in self.sessions.iter_mut() {
                v.retain(|(i, _)| *i != id);
            }
            self.ids.retain(|(i, _)| *i != id);
        }

        fn close(&mut self, session: u32) {
            self.sessions.retain(|(s, _)| *s != session);
            if self.sublayer_owner == Some(session) {
                // the sublayer goes, and everything in it goes with it
                self.sublayer_owner = None;
                for (_, v) in self.sessions.iter_mut() {
                    v.clear();
                }
            }
        }

        /// What the machine is actually enforcing right now.
        fn enforcing(&self) -> Vec<String> {
            if self.sublayer_owner.is_none() {
                return Vec::new();
            }
            let mut out: Vec<String> = self
                .sessions
                .iter()
                .flat_map(|(_, v)| v.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>())
                .collect();
            out.sort();
            out
        }
    }

    fn fw() -> Rc<RefCell<Fw>> {
        Rc::new(RefCell::new(Fw::default()))
    }

    fn two() -> Vec<&'static str> {
        vec!["permit the tunnel", "block the rest"]
    }

    fn three() -> Vec<&'static str> {
        vec!["permit the tunnel", "permit the new resolver", "block the rest"]
    }

    /// The defect Reviewer B named, in a firewall that has the property: a second
    /// session cannot own the sublayer that is already there, and closing the
    /// first one deletes the filters the second one just added. This is the shape
    /// 1.234 shipped, and this case is why the one-engine shape exists.
    #[test]
    fn two_sessions_under_one_sublayer_lose_every_filter() {
        let f = fw();
        let s1 = f.borrow_mut().open();
        for n in two() {
            f.borrow_mut().add(s1, n).unwrap();
        }
        // the second arm: its own session, the same sublayer, the add tolerated
        let s2 = f.borrow_mut().open();
        for n in three() {
            f.borrow_mut().add(s2, n).unwrap();
        }
        assert_eq!(f.borrow().enforcing().len(), 5, "both plans are in for a moment");
        // and then the old session is closed, as arm_replacing did
        f.borrow_mut().close(s1);
        assert!(
            f.borrow().enforcing().is_empty(),
            "the fake firewall lost the property this test exists for"
        );
    }

    /// The same re-arm through the one-engine swap: the new plan is in, the old
    /// ids are gone, one session was ever opened, and no close can take them.
    #[test]
    fn a_re_arm_leaves_the_new_plan_enforcing_in_one_engine() {
        let f = fw();
        let engine = f.borrow_mut().open();
        let mut held = Held { fw: engine, ids: Vec::new() };
        let old = two();
        swap_plan(
            &mut held,
            |e| {
                add_all(
                    &old,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            |_, _| Ok(true),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        )
        .expect("the first arm");
        assert_eq!(held.ids.len(), 2);

        let new = three();
        swap_plan(
            &mut held,
            |e| {
                add_all(
                    &new,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            |_, ids| Ok(!ids.is_empty()),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        )
        .expect("the re-arm");
        assert_eq!(held.ids.len(), 3);
        let mut want = three();
        want.sort();
        assert_eq!(f.borrow().enforcing(), want, "the new plan is what is enforcing");
        assert_eq!(f.borrow().sessions.len(), 1, "a second session was opened");
    }

    /// A re-arm whose add fails leaves the previous plan exactly in force, and
    /// the handle is still held: nothing was closed and nothing was taken out.
    #[test]
    fn a_failed_re_arm_leaves_the_old_plan_enforcing_and_the_handle_held() {
        let f = fw();
        let engine = f.borrow_mut().open();
        let old = two();
        let mut held = Held { fw: engine, ids: Vec::new() };
        swap_plan(
            &mut held,
            |e| {
                add_all(
                    &old,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            |_, _| Ok(true),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        )
        .expect("the first arm");
        let before = f.borrow().enforcing();

        f.borrow_mut().fail_after = Some(0);
        let new = three();
        let r = swap_plan(
            &mut held,
            |e| {
                add_all(
                    &new,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            |_, _| Ok(true),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        );
        assert!(r.is_err(), "a refused add must not be reported as armed");
        assert_eq!(f.borrow().enforcing(), before, "the old plan is still in force");
        assert_eq!(held.ids.len(), 2, "the ids of the plan in force are still held");
        assert!(f.borrow().sublayer_owner.is_some(), "the sublayer was closed");
    }

    /// A plan that half adds takes its own half out: the machine is never left
    /// blocked by a plan nobody finished.
    #[test]
    fn a_half_added_plan_removes_what_it_added() {
        let f = fw();
        let s = f.borrow_mut().open();
        f.borrow_mut().fail_after = Some(2);
        let items = three();
        let r = add_all(
            &items,
            |name| f.borrow_mut().add(s, name),
            |id| f.borrow_mut().remove(id),
        );
        assert!(r.is_err());
        assert!(
            f.borrow().enforcing().is_empty(),
            "a plan that failed part-way left filters behind"
        );
    }

    /// If the firewall takes the new filters and is not holding them, the old
    /// plan stays and the answer is an error: the row goes off rather than on.
    #[test]
    fn a_swap_the_firewall_did_not_keep_never_removes_the_old_plan() {
        let f = fw();
        let engine = f.borrow_mut().open();
        let old = two();
        let mut held = Held { fw: engine, ids: Vec::new() };
        swap_plan(
            &mut held,
            |e| {
                add_all(
                    &old,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            |_, _| Ok(true),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        )
        .expect("the first arm");
        let before = f.borrow().enforcing();

        let new = three();
        let r = swap_plan(
            &mut held,
            |e| {
                add_all(
                    &new,
                    |name| f.borrow_mut().add(*e, name),
                    |id| f.borrow_mut().remove(id),
                )
            },
            // the firewall answered zero to every add and is holding none of them
            |_, _| Ok(false),
            |_, ids| {
                for id in ids {
                    f.borrow_mut().remove(*id);
                }
            },
        );
        assert!(r.is_err(), "a swap the firewall did not keep was reported as armed");
        assert_eq!(f.borrow().enforcing(), before, "the old plan must still be in force");
        assert_eq!(held.ids.len(), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_could_not_be_pinned_arms_one_layer_only() {
        // the packet layer has nothing to permit the core's own dial with, so it
        // is not armed at all rather than blocking the tunnel it guards
        let named = plan_with_core(None, Some("C:\\apps\\core.exe".to_string()));
        assert!(!packet_layer_covers(&named));
        assert!(filters_for(&named).iter().all(|f| !f.transport));
        // and the authorisation layer still arms, because it permits the core by
        // path: the session is covered, just by one layer
        assert!(filters_for(&named).iter().any(|f| f.permit && !f.transport));
        assert!(may_arm(&named).is_ok());

        let pinned = plan_with_core(Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 8443)), None);
        assert!(packet_layer_covers(&pinned));
        assert!(filters_for(&pinned).iter().any(|f| f.transport));
        assert!(!packet_layer_covers_addr("a-name.example"));
        assert!(packet_layer_covers_addr("192.0.2.7"));
    }

    #[test]
    fn a_second_session_on_another_server_replaces_the_filters() {
        let core = Some("C:\\apps\\core.exe".to_string());
        let a = plan_with_core(Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 8443)), core.clone());
        let b = plan_with_core(Some((IpAddr::V4(Ipv4Addr::new(198, 51, 100, 9)), 443)), core.clone());
        assert!(arm_replaces(&a, &b), "a different server must replace the filters");
        assert!(!arm_replaces(&a, &a.clone()), "the same plan is already armed");
        // the two plans really do name different addresses at both layers
        for p in [&a, &b] {
            let addr = p.server.unwrap().0;
            assert!(filters_for(p).iter().filter(|f| f.transport).any(|f| f.conds.contains(&Cond::Addr(addr, 32))));
        }
    }

    /// The authorisation layer alone, which is what most of these tests are
    /// about: the packet layer is the same permits again, and its own tests are
    /// the three that ask for it by name.
    fn ale(p: &Plan) -> Vec<Filter> {
        filters_for(p).into_iter().filter(|f| !f.transport).collect()
    }

    #[test]
    fn every_address_permit_has_a_packet_twin() {
        let p = plan_full(
            Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 8443)),
            Some("C:\\apps\\core.exe".to_string()),
            Some(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))),
            vec![IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9))],
        );
        let fs = filters_for(&p);
        for f in fs.iter().filter(|f| !f.transport && !f.conds.is_empty()) {
            if f.conds.iter().any(|c| matches!(c, Cond::App(_))) {
                // a path cannot be a condition at the packet layer, so this one
                // is named by address there instead (the DoH and resolver tests)
                assert!(
                    !fs.iter().any(|t| t.transport && t.conds == f.conds),
                    "{} put an app id on the packet layer",
                    f.name
                );
                continue;
            }
            assert!(
                fs.iter().any(|t| t.transport
                    && t.conds == f.conds
                    && t.permit == f.permit
                    && t.v6 == f.v6
                    && t.weight == f.weight),
                "{} has no twin at the packet layer, so a flow opened before the switch went on would still go out",
                f.name
            );
        }
    }

    #[test]
    fn the_packet_layer_blocks_both_families_and_names_no_app() {
        let fs = filters_for(&plan_with_core(
            Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 8443)),
            Some("C:\\apps\\core.exe".to_string()),
        ));
        for v6 in [false, true] {
            assert!(
                fs.iter().any(|f| f.transport && f.v6 == v6 && !f.permit && f.conds.is_empty()),
                "the packet layer has no block for {}",
                if v6 { "IPv6" } else { "IPv4" }
            );
        }
        assert!(!fs
            .iter()
            .any(|f| f.transport && f.conds.iter().any(|c| matches!(c, Cond::App(_)))));
    }

    #[test]
    fn the_tunnels_own_lookups_are_named_by_address() {
        let doh = IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1));
        let dns = IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9));
        let fs = filters_for(&plan_full(
            Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 8443)),
            Some("C:\\apps\\core.exe".to_string()),
            Some(doh),
            vec![dns],
        ));
        assert!(
            fs.iter().any(|f| f.transport
                && f.permit
                && f.conds.contains(&Cond::Addr(doh, 32))
                && f.conds.contains(&Cond::Port(443))),
            "the core's DoH endpoint is not permitted at the packet layer, so the tunnel could not resolve anything"
        );
        for proto in [UDP, TCP] {
            assert!(
                fs.iter().any(|f| f.transport
                    && f.permit
                    && f.conds.contains(&Cond::Addr(dns, 32))
                    && f.conds.contains(&Cond::Port(53))
                    && f.conds.contains(&Cond::Proto(proto))),
                "the core's plain resolver is not permitted at the packet layer"
            );
        }
    }

    /// The bug that reached a user: the switch armed for a hostname server,
    /// sixteen filters, and the tunnel's own socket was aborted by the host a
    /// second later. The permits were all address-and-port, and the core dials
    /// what it likes.
    #[test]
    fn the_core_itself_is_permitted_whatever_address_it_dials() {
        let core = "C:\\Program Files\\V2RayRust\\sing-box.exe".to_string();
        let p = plan_with_core(None, Some(core.clone()));
        assert!(can_arm(&p), "a core is enough to arm: the permit is the process");
        let f = ale(&p);
        let core_permits: Vec<&Filter> = f
            .iter()
            .filter(|x| x.conds == vec![Cond::App(core.clone())])
            .collect();
        assert_eq!(core_permits.len(), 2, "one per layer");
        for c in &core_permits {
            assert!(c.permit);
            assert_eq!(c.weight, W_PERMIT);
            // and no address, port or protocol condition to go stale
            assert_eq!(c.conds.len(), 1);
        }
        assert!(core_permits.iter().any(|c| !c.v6) && core_permits.iter().any(|c| c.v6));
    }

    #[test]
    fn a_name_that_resolves_differently_on_the_next_lookup_still_arms() {
        // the same plan shape for two different addresses of one name, and for
        // no address at all: the core permit is identical in all three
        let core = "C:\\apps\\sing-box.exe".to_string();
        let a = plan_with_core(Some((IpAddr::V4(Ipv4Addr::new(172, 67, 69, 52)), 80)), Some(core.clone()));
        let b = plan_with_core(Some((IpAddr::V4(Ipv4Addr::new(104, 26, 14, 217)), 80)), Some(core.clone()));
        let c = plan_with_core(None, Some(core));
        for p in [a, b, c] {
            assert!(can_arm(&p));
            assert!(ale(&p).iter().any(|f| f.permit && f.conds == vec![Cond::App(p.core.clone().unwrap())]));
        }
    }

    /// The rule `can_arm` allows and the rule `arm` applies have to be the same
    /// rule. They were not: a plan whose only permit was the core passed
    /// `can_arm` and was refused by `arm`, so every server given as a name got a
    /// banner saying Windows had refused filters it was never given.
    #[test]
    fn the_two_rules_agree_on_what_may_be_armed() {
        let core = Some("C:\\apps\\sing-box.exe".to_string());
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let cases = [
            (plan_with_core(Some((ip, 443)), core.clone()), true),
            (plan_with_core(None, core.clone()), true),
            (plan_with_core(Some((ip, 443)), None), true),
            (plan_with_core(None, None), false),
        ];
        for (p, allowed) in cases {
            assert_eq!(can_arm(&p), allowed, "{:?}", p);
            assert_eq!(may_arm(&p).is_ok(), allowed, "{:?}", p);
        }
        // and the refusal says what is missing rather than naming a server
        let e = may_arm(&plan(None)).unwrap_err();
        assert!(e.contains("no server address") && e.contains("no core"), "{e}");
    }

    #[test]
    fn a_hostname_with_no_core_is_still_refused() {
        // nothing to permit and no address to permit: arming would block the
        // tunnel's own dial, so it does not happen
        assert!(!can_arm(&plan(None)));
    }

    #[test]
    fn the_plan_permits_the_server_first_and_nothing_else_outside_the_tunnel() {
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let p = plan(Some((ip, 443)));
        assert_eq!(p.server, Some((ip, 443)));
        assert_eq!(p.permits[0], Permit::Server);
        assert!(can_arm(&p));
        // loopback, traffic already inside the tunnel, the local network, DHCP
        // and multicast are the only other ways out
        for permit in [
            Permit::Loopback,
            Permit::Tunnel,
            Permit::Lan,
            Permit::Dhcp,
            Permit::Multicast,
        ] {
            assert!(p.permits.contains(&permit));
        }
        // the two blocks, the server on TCP and UDP, loopback on both families,
        // the tunnel's own two addresses, six local-resolver permits (three
        // ranges, UDP and TCP on 53), two link-local ranges, DHCP twice, and
        // mDNS on both families. The LAN permit was four filters of any port and
        // any protocol until 1.163 and is eight narrower ones now, which is the
        // only reason this number moved.
        assert_eq!(ale(&p).len(), 20);
    }

    /// The paired run on his machine: with the switch off the per-app fetch
    /// reached 127.0.0.1 and the address lookup went through the tunnel; with
    /// it on, both failed. Two permits were missing or wrong.
    #[test]
    fn loopback_and_the_tunnel_itself_are_permitted_by_address() {
        let p = plan(Some((IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), 443)));
        let f = ale(&p);
        // loopback by address, both families: the flags-based condition did not
        // match the app's own fetch to its clash API
        let lo4 = f
            .iter()
            .find(|x| x.name == "permit loopback (IPv4)")
            .expect("a loopback permit");
        assert_eq!(lo4.conds, vec![Cond::Addr(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 0)), 8)]);
        let lo6 = f
            .iter()
            .find(|x| x.name == "permit loopback (IPv6)")
            .expect("a loopback permit");
        assert_eq!(lo6.conds, vec![Cond::Addr(IpAddr::V6(Ipv6Addr::LOCALHOST), 128)]);
        // and traffic already inside the tunnel, by the address it leaves with
        let tun = tunnel_sources();
        assert_eq!(tun.len(), 2, "both families of the tunnel address");
        for (ip, prefix) in tun.iter().copied() {
            let got = f
                .iter()
                .find(|x| x.conds == vec![Cond::LocalAddr(ip, prefix)])
                .unwrap_or_else(|| panic!("no permit for the tunnel's own address {ip}"));
            assert!(got.permit, "{ip}");
        }
        assert_eq!(tun[0].0, IpAddr::V4(Ipv4Addr::new(172, 19, 0, 1)));
        assert_eq!(tun[1].0, "fdfe:dcba:9876::1".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn a_plan_with_no_address_is_never_armed() {
        let p = plan(None);
        assert!(!can_arm(&p), "without the server the tunnel's own dial would be blocked");
        // four fewer than an armed plan: the server's TCP and UDP and its two
        // families, and the same narrowed LAN permit as above
        assert_eq!(ale(&p).len(), 18);
    }

    /// Item 8 of the 1.66 brief: with the switch really arming, discovery has
    /// to keep working or the user reads it as the app breaking his network.
    fn server_filter_names(p: &Plan) -> Vec<&'static str> {
        ale(p)
            .into_iter()
            .filter(|f| f.name.starts_with("permit the server"))
            .map(|f| f.name)
            .collect()
    }

    /// Item 4: a v4 server gets v4 permits, TCP and UDP, and nothing v6.
    #[test]
    fn a_v4_server_is_permitted_on_v4_only() {
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let p = plan(Some((ip, 443)));
        let names = server_filter_names(&p);
        assert_eq!(
            names,
            vec!["permit the server, TCP (IPv4)", "permit the server, UDP (IPv4)"]
        );
        for f in ale(&p) {
            if f.name.starts_with("permit the server") {
                assert!(!f.v6, "{} is a v6 filter for a v4 server", f.name);
                assert_eq!(f.conds[0], Cond::Addr(ip, 32));
                assert_eq!(f.conds[1], Cond::Port(443));
            }
        }
    }

    /// The bug item 4 names: a v6 server used to abort the whole arm because the
    /// v4 address was taken first, so the v6 permit was unreachable and there
    /// was no v6 UDP permit at all. Both must exist now.
    #[test]
    fn a_v6_server_is_permitted_on_v6_with_tcp_and_udp() {
        let ip: IpAddr = "2001:db8::1".parse().unwrap();
        let p = plan(Some((ip, 443)));
        let names = server_filter_names(&p);
        assert_eq!(
            names,
            vec!["permit the server, TCP (IPv6)", "permit the server, UDP (IPv6)"],
            "a v6 server needs both, and neither is a v4 filter"
        );
        let v6_udp = ale(&p)
            .into_iter()
            .find(|f| f.name == "permit the server, UDP (IPv6)")
            .expect("the UDP permit exists");
        assert!(v6_udp.v6 && v6_udp.permit);
        assert_eq!(v6_udp.conds[0], Cond::Addr(ip, 128));
        assert_eq!(v6_udp.conds[2], Cond::Proto(17));
    }

    /// No address, no server permit, and the plan is never armed: a switch that
    /// blocks the tunnel's own dial is worse than none.
    #[test]
    fn a_plan_without_a_server_has_no_server_filter_and_is_not_armed() {
        let p = plan(None);
        assert!(server_filter_names(&p).is_empty());
        assert!(!can_arm(&p));
        // the block is still there, so the plan is not empty by accident
        assert!(ale(&p).iter().any(|f| !f.permit));
    }

    /// Every filter the plan makes has a name, which is what Windows refused
    /// the whole switch for in 1.65.
    #[test]
    fn every_filter_carries_a_name_and_a_weight() {
        for p in [plan(None), plan(Some(("203.0.113.9".parse().unwrap(), 443))), plan(Some(("2001:db8::1".parse().unwrap(), 443)))] {
            let filters = ale(&p);
            assert!(!filters.is_empty());
            for f in &filters {
                assert!(!f.name.is_empty(), "a filter without a name is refused by Windows");
                assert!(f.weight > 0, "{} has no weight", f.name);
                if f.permit {
                    assert!(f.weight > W_BLOCK, "a permit must weigh more than the block");
                }
            }
            // and the number the log reports is the list's length, by
            // construction: arm returns filters.len()
            assert_eq!(filters.len(), ale(&p).len());
        }
    }

    #[test]
    fn the_masks_match_the_ranges_they_stand_for() {
        for (lo, hi, want) in [
            (LAN4[0].0, LAN4[0].1, 8u8),
            (LAN4[1].0, LAN4[1].1, 12),
            (LAN4[2].0, LAN4[2].1, 16),
        ] {
            assert_eq!(mask_prefix(lo, hi), want, "{lo}-{hi}");
        }
        assert_eq!(mask4(4), Ipv4Addr::new(240, 0, 0, 0));
        assert_eq!(mask4(32), Ipv4Addr::new(255, 255, 255, 255));
        assert_eq!(mask4(0), Ipv4Addr::UNSPECIFIED);
    }

    #[test]
    fn multicast_and_mdns_are_permitted_on_both_families() {
        let p = plan(Some(("203.0.113.9".parse().unwrap(), 443)));
        assert!(p.permits.contains(&Permit::Multicast));
        // 224.0.0.0/4 and ff00::/8 on UDP 5353: one filter per family, and two
        // blocks plus the server's TCP and UDP make six in all
        let only = Plan {
            doh: None,
            dns: Vec::new(),
            server: Some(("203.0.113.9".parse().unwrap(), 443)),
            core: None,
            permits: vec![Permit::Server, Permit::Multicast],
        };
        assert_eq!(ale(&only).len(), 6);
        let v6 = plan(Some(("2001:db8::1".parse().unwrap(), 443)));
        assert!(v6.permits.contains(&Permit::Multicast));
    }

    #[test]
    fn the_lan_ranges_are_the_private_ones_and_do_not_include_the_internet() {
        let internet: Ipv4Addr = "203.0.113.9".parse().unwrap();
        for (lo, hi) in LAN4 {
            assert!(u32::from(lo) <= u32::from(hi));
            assert!(
                !(u32::from(lo)..=u32::from(hi)).contains(&u32::from(internet)),
                "{lo}-{hi} must not cover the public address"
            );
        }
        assert_eq!(LAN6.0.octets()[0], 0xfc);
        assert_eq!(LAN6.1.octets()[0], 0xfd);
    }

/// The local-network permit, pinned. It used to be any port and any protocol
    /// on every private range, which let the whole LAN through with the switch
    /// on. What this app actually needs there is the local resolver on 53 and the
    /// link-local range a device answers on before it has an address; DHCP and
    /// mDNS have their own permits and are not repeated here.
    /// An adapter resolver that is a public address is permitted while armed.
    ///
    /// This is the shape that could not work before: the local-resolver permit
    /// covers port 53 to the private ranges only, so a machine whose adapter says
    /// 8.8.8.8 had its queries dropped with the switch on - which is what his 1.217
    /// bundle shows, armed and failing to resolve.
    #[test]
    fn a_public_adapter_resolver_is_permitted_while_armed() {
        let adapter = parse_dns_list("8.8.8.8 8.8.4.4");
        assert_eq!(adapter.len(), 2);
        let p = plan_full(
            Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 443)),
            None,
            None,
            dns_to_permit(&[], &adapter),
        );
        let fs = filters_for(&p);
        for proto in [UDP, TCP] {
            assert!(
                fs.iter().any(|f| {
                    f.permit
                        && f.conds.contains(&Cond::Addr(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 32))
                        && f.conds.contains(&Cond::Port(53))
                        && f.conds.contains(&Cond::Proto(proto))
                }),
                "8.8.8.8:53 was not permitted on proto {proto}: {fs:#?}"
            );
        }
    }

    /// Without the adapter's list the permit is not there, which is exactly what
    /// the old code did: the same plan, the same filters, and 8.8.8.8 blocked.
    #[test]
    fn without_the_adapters_list_a_public_resolver_is_not_permitted() {
        let p = plan_full(
            Some((IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 443)),
            None,
            None,
            dns_to_permit(&[], &[]),
        );
        let fs = filters_for(&p);
        assert!(
            !fs.iter().any(|f| f.permit
                && f.conds.contains(&Cond::Addr(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 32))
                && f.conds.contains(&Cond::Port(53))),
            "the private-range permit alone must not be read as covering 8.8.8.8"
        );
    }

    /// The parser takes what Windows writes and nothing it does not understand.
    #[test]
    fn the_adapter_list_is_parsed_and_nothing_else_is_guessed() {
        assert_eq!(
            parse_dns_list("8.8.8.8 8.8.4.4"),
            vec![
                IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
                IpAddr::V4(Ipv4Addr::new(8, 8, 4, 4))
            ]
        );
        assert_eq!(
            parse_dns_list("1.1.1.1,1.0.0.1"),
            vec![
                IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
                IpAddr::V4(Ipv4Addr::new(1, 0, 0, 1))
            ]
        );
        assert_eq!(parse_dns_list(""), Vec::<IpAddr>::new());
        assert_eq!(parse_dns_list("not-an-address"), Vec::<IpAddr>::new());
        assert_eq!(
            parse_dns_list("2606:4700:4700::1111"),
            vec![IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111))]
        );
        // loopback and the unspecified address are never permitted as resolvers
        assert!(dns_to_permit(&[], &parse_dns_list("127.0.0.1 0.0.0.0")).is_empty());
    }

    #[test]
    fn the_local_network_permit_is_dns_and_link_local_only() {
        let p = plan(Some((IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), 443)));
        let lan: Vec<_> = ale(&p)
            .into_iter()
            .filter(|f| f.name.contains("local resolver") || f.name.contains("link-local"))
            .collect();
        assert_eq!(lan.len(), 8, "six resolver permits and two link-local ones");
        for f in &lan {
            assert!(f.permit, "{}", f.name);
            if f.name.contains("local resolver") {
                assert!(
                    f.conds.contains(&Cond::Port(53)),
                    "a private range is permitted without the resolver port: {}",
                    f.name
                );
                let has_proto = f.conds.iter().any(|c| matches!(c, Cond::Proto(_)));
                assert!(has_proto, "the resolver permit must name its protocol");
            } else {
                // link-local is permitted by address only, and only that range
                assert_eq!(f.conds.len(), 1, "{}", f.name);
                match &f.conds[0] {
                    Cond::Addr(IpAddr::V4(a), 16) => {
                        assert_eq!(*a, Ipv4Addr::new(169, 254, 0, 0))
                    }
                    Cond::Addr(IpAddr::V6(a), 10) => assert_eq!(a.octets()[0], 0xfe),
                    other => panic!("unexpected link-local condition {other:?}"),
                }
            }
        }
        // and no private range is permitted on any other port
        for f in ale(&p) {
            if f.name == "permit the local network" {
                panic!("the wide local-network permit is back");
            }
        }
    }

    #[test]
    fn the_log_lines_name_the_count() {
        assert!(line(true, 12).contains("12"));
        assert!(line(false, 12).contains("12"));
        assert!(line(true, 12).contains("Kill switch on"));
        assert!(line(false, 12).contains("Kill switch off"));
    }

    #[test]
    fn arming_without_an_address_is_refused_before_any_call() {
        let o = arm_for("nl1.example.com", 443);
        assert_eq!(o, Outcome::NoAddress, "an unresolved name cannot be permitted");
        assert!(arm_line(&o).starts_with("warning:"));
        assert!(arm_line(&o).contains("would also block the tunnel"));
    }

    #[test]
    fn the_refused_line_keeps_windows_words_and_says_nothing_is_blocked() {
        let o = Outcome::Refused("the firewall refused a filter (0x80320023)".to_string());
        let l = arm_line(&o);
        assert!(l.contains("0x80320023"), "{l}");
        assert!(l.contains("nothing is blocked"), "{l}");
        let s = failure_sentence("the firewall refused a filter (0x80320023)");
        assert!(s.contains("kill switch is on"), "{s}");
        assert!(s.contains("nothing is being blocked"), "{s}");
    }

    #[test]
    fn an_armed_plan_says_how_many_filters_are_in_force() {
        let o = Outcome::Armed(12);
        assert!(arm_line(&o).contains("12 filter(s)"));
        assert!(arm_line(&o).starts_with("Kill switch on"));
    }
    #[test]
    fn a_failed_rebuild_never_tells_the_frame_the_switch_is_off() {
        // armed: the filters are in
        assert_eq!(flag_after_arm(&Ok(3), false), Some(true));
        // the first arm failed: nothing is in the firewall, so the frame is told
        assert_eq!(flag_after_arm(&Err("no engine".to_string()), false), Some(false));
        // a rebuild failed with the old plan in force: the answer must not move
        assert_eq!(flag_after_arm(&Err("no engine".to_string()), true), None);
    }

    #[test]
    fn the_frame_asking_during_an_arm_gets_the_last_answer_at_once() {
        // The arm holds its lock for its whole duration - engine, every filter -
        // and the frame asks on every frame. 1.234 answered from under that lock,
        // so the frame waited for the arm: about a second of a frozen window.
        let flag = std::sync::Arc::new(ArmedFlag::new());
        flag.set(true);
        let busy = std::sync::Arc::new(std::sync::Mutex::new(()));
        let held = busy.lock().unwrap();
        let f = flag.clone();
        let b = busy.clone();
        let arm = std::thread::spawn(move || {
            let _g = b.lock().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            f.set(true);
        });
        // let the arming thread take the lock before the frame asks
        std::thread::sleep(std::time::Duration::from_millis(80));
        let at = std::time::Instant::now();
        let said = flag.armed();
        let took = at.elapsed();
        assert!(
            said,
            "the frame was told the switch was off while its filters were in force"
        );
        assert!(
            took < std::time::Duration::from_millis(50),
            "the frame waited {took:?} on an arm that was in progress"
        );
        drop(held);
        arm.join().unwrap();
    }

}

/// The arm's cost, measured on the machine that runs it.
///
/// The connect line's arm figure has never been honest: the only bundles with
/// one had the kill switch off, so it measured nothing, and the one number we
/// did have turned out to be the config check counted twice. This is how the
/// figure gets taken without waiting on a bundle from him.
///
/// It is `#[ignore]`d, so the green matrix never runs it: a runner that wedges
/// with filters still armed fails its own job, and under tag-only-on-green that
/// would block every release behind it. It is run by hand on a Windows runner
/// instead, where a wedge costs a re-run and nothing else. It was measured once,
/// at 1.209: 4 ms median over seven runs with 20 filters. The workflow that
/// dispatched it lived on main for that one run and was then removed, so no
/// routine push pays for this.
#[cfg(all(windows, test))]
mod bench {
    use super::*;

    /// Puts the machine back whatever happens, including a panic in the middle
    /// of the measurement.
    struct DisarmOnDrop;
    impl Drop for DisarmOnDrop {
        fn drop(&mut self) {
            let _ = super::disarm();
        }
    }

    fn median(v: &mut [f64]) -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        if v.is_empty() {
            return 0.0;
        }
        v[v.len() / 2]
    }

    #[test]
    #[ignore = "arms the Windows firewall: run it by hand on a Windows runner, never in the matrix"]
    fn the_arm_costs_what_it_costs() {
        if !crate::admin::is_elevated() {
            eprintln!("not elevated, so the filters cannot be armed here: no measurement");
            return;
        }
        // TEST-NET-1: a documented address that is nobody's server, so the
        // permit this writes can never let real traffic through by accident
        let mut ms: Vec<f64> = Vec::new();
        for i in 1..=7 {
            let guard = DisarmOnDrop;
            let t0 = std::time::Instant::now();
            let outcome = super::arm_for_core("192.0.2.7", 8443, None);
            let took = t0.elapsed().as_secs_f64() * 1000.0;
            match &outcome {
                Outcome::Armed(n) => {
                    eprintln!("run {i}: armed {n} filter(s) in {took:.0} ms");
                    ms.push(took);
                }
                other => eprintln!("run {i}: not armed ({other:?}), not counted"),
            }
            drop(guard);
            assert!(
                !super::is_armed(),
                "the filters are still armed after run {i}: the guard did not disarm them"
            );
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if ms.is_empty() {
            eprintln!("no run armed anything, so there is no arm cost to report");
            return;
        }
        let med = median(&mut ms);
        let lo = ms.first().copied().unwrap_or(0.0);
        let hi = ms.last().copied().unwrap_or(0.0);
        eprintln!(
            "ARM RESULT: {} run(s), median {med:.0} ms, spread {lo:.0} to {hi:.0} ms",
            ms.len()
        );
    }
}
