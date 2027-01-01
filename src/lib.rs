//! Core logic for a small sing-box client for Windows.
//!
//! This crate holds everything that is not the GUI: link parsing, the config
//! the core runs, server storage and subscription decoding. It builds and tests on
//! any platform; the Windows-only pieces (process control, system proxy,
//! WinHTTP download) are behind `cfg(windows)`.

/// The log every thread writes to: one queue, shared, so a line from a
/// background thread lands in the same order the window shows.
///
/// It carries a count of every line ever pushed, because a queue that is capped
/// at 2000 cannot tell its reader whether a line arrived or a line arrived and
/// one left: the length is the same either way, and so is the last line when two
/// lines read alike. With the count, a reader that has already worked out the
/// rows knows exactly which lines are new and how many left the front, and pays
/// for those alone. Everything that used to reach into the queue still does:
/// this derefs to the deque it holds.
#[derive(Default)]
pub struct LogLines {
    pub lines: std::collections::VecDeque<String>,
    /// how many lines have been pushed since the process started
    pub pushed: u64,
}

impl std::ops::Deref for LogLines {
    type Target = std::collections::VecDeque<String>;
    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}

impl std::ops::DerefMut for LogLines {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.lines
    }
}

pub type Logs = std::sync::Arc<std::sync::Mutex<LogLines>>;

pub mod accounting;
pub mod anim;
pub mod arabic;
pub mod autostart;
pub mod resume;
pub mod worker_gate;
pub mod bind;
pub mod cert;
pub mod cfgfile;
pub mod checkcache;
pub mod chart;
pub mod coreinstall;
pub mod corepath;
pub mod cpuprof;
pub mod cost;
pub mod crash;
pub mod dials;
pub mod frames;
pub mod gaps;
pub mod diag;
pub mod diagbundle;
pub mod dayfile;
pub mod delay;
pub mod editor;
pub mod fields;
pub mod design;
pub mod fonts;
pub mod hashfile;
pub mod dns;
pub mod preflight;
pub mod scrub;
pub mod icons;
pub mod instance;
#[cfg(feature = "pages")]
pub mod page;
pub mod ipread;
pub mod killswitch;
pub mod lang;
pub mod link;
pub mod lockdir;
pub mod locked;
pub mod logrows;
pub mod mem;
pub mod privclip;
pub mod preview;
pub mod probe;

pub mod psscript;
pub mod programicon;
pub mod qr;
pub mod refcache;
pub mod releasechan;
pub mod render;
pub mod settings_search;
pub mod snapkeep;

pub mod store;
pub mod sub;
pub mod svcpipe;
pub mod svcserve;
pub mod svcwire;
pub mod subprofile;
pub mod muxfb;
#[cfg(windows)]
pub mod net;

#[cfg(windows)]
pub mod admin;
#[cfg(windows)]
pub mod core_proc;
pub mod coresrc;
pub mod ksstate;
#[cfg(windows)]
pub mod sysbin;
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
pub mod flow;
pub mod layout;
pub mod profiles;
pub mod sentences;
pub mod session_state;
pub mod teardown;
pub mod update;
pub mod theme;
pub mod usage;
pub mod vpn;
pub mod wakes;

pub const APP_NAME: &str = "V2RayRust";
