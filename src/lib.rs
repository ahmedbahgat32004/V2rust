//! Core logic for a small sing-box client for Windows.
//!
//! This crate holds everything that is not the GUI: link parsing, the config
//! the core runs, server storage and subscription decoding. It builds and tests on
//! any platform; the Windows-only pieces (process control, system proxy,
//! WinHTTP download) are behind `cfg(windows)`.

/// The log every thread writes to: one queue, shared, so a line from a
/// background thread lands in the same order the window shows.
pub type Logs = std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>;

pub mod accounting;
pub mod anim;
pub mod arabic;
pub mod autostart;
pub mod cfgfile;
pub mod checkcache;
pub mod chart;
pub mod coreinstall;
pub mod corepath;
pub mod cpuprof;
pub mod cost;
pub mod crash;
pub mod diag;
pub mod diagbundle;
pub mod dayfile;
pub mod delay;
pub mod fields;
pub mod framegate;
pub mod design;
pub mod dns;
pub mod icons;
pub mod instance;
pub mod killswitch;
pub mod lang;
pub mod link;
pub mod lockdir;
pub mod locked;
pub mod logrows;
pub mod mem;
pub mod privclip;
pub mod probe;

/// Temporary: a deliberate unused binding, to prove the clippy ratchet fails a
/// job when the count goes above the pin. Removed in the commit that follows.
pub fn clippy_gate_probe() -> u32 {
    let unused_for_the_gate = 41u32;
    7
}
pub mod repaint;

pub mod psscript;
pub mod programicon;
pub mod qr;
pub mod refcache;
pub mod render;
pub mod settings_search;
pub mod snapkeep;

pub mod store;
pub mod sub;
pub mod svcpipe;
pub mod svcserve;
pub mod svcwire;
pub mod subprofile;
#[cfg(windows)]
pub mod net;

#[cfg(windows)]
pub mod admin;
#[cfg(windows)]
pub mod core_proc;
#[cfg(windows)]
pub mod folder_guard;
#[cfg(windows)]
pub mod netfix;
pub mod netwait;
#[cfg(windows)]
pub mod sysproxy;
pub mod scrollbar;
pub mod secret;
pub mod select;
pub mod sha256;
pub mod share;
pub mod startup;
pub mod stats;
pub mod status;
pub mod teardown;
pub mod update;
pub mod theme;
pub mod usage;
pub mod vpn;
pub mod wakes;

pub const APP_NAME: &str = "V2RayRust";
