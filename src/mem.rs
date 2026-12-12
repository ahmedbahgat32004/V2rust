//! What the app is holding, in numbers.
//!
//! The CPU side of the report says what we spend; this says what we keep. Both
//! halves are needed to answer "why is this program heavy": a process can sit at
//! 0% and still be holding eighty megabytes it does not need.
//!
//! The buffers named here are the ones this app owns and chooses the size of:
//! the log the window shows, the server list, the traffic snapshot, and the
//! config text that was written for the core. Everything else is egui, the
//! fonts and the allocator, which we do not get to size.

/// The four buffers we own, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffers {
    pub log: usize,
    pub servers: usize,
    pub traffic: usize,
    pub config: usize,
}

impl Buffers {
    pub fn total(&self) -> usize {
        self.log + self.servers + self.traffic + self.config
    }
}

/// The bytes a log's lines take, which is the number that matters: a cap of two
/// thousand lines means nothing if each line is a kilobyte.
pub fn log_bytes(lines: &[String]) -> usize {
    lines.iter().map(|l| l.len()).sum()
}

/// A rough but honest size for a server list: the characters it actually holds,
/// not a struct size that would be padded and counted twice.
pub fn servers_bytes(servers: &[crate::link::Server]) -> usize {
    servers
        .iter()
        .map(|s| {
            s.name.len()
                + s.address.len()
                + s.uuid.len()
                + s.password.len()
                + s.raw.len()
                + s.path.len()
                + s.host.len()
                + s.sni.len()
                + s.alpn.len()
                + 128
        })
        .sum()
}

/// The line for the ten-second report. Megabytes with one decimal, because that
/// is the unit Task Manager shows and the two should be comparable at a glance.
/// The line, with the glyph atlas when the caller could read it: the atlas is
/// the one thing this app asks the framework to hold that can be megabytes, so
/// it is what says whether a private working set is ours or the driver's.
pub fn line(
    buffers: &Buffers,
    process: Option<(u64, u64)>,
    atlas: Option<(u32, u32, usize)>,
) -> String {
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let kb = |b: usize| b as f64 / 1024.0;
    let head = match process {
        Some((ws, private)) => format!(
            "working set {:.1} MB, private {:.1} MB",
            mb(ws),
            mb(private)
        ),
        None => "working set unknown".to_string(),
    };
    let tex = match atlas {
        Some((w, h, n)) => format!(
            "; glyph atlas {w}x{h} ({:.1} MB), {} texture{}",
            (w as f64 * h as f64 * 4.0) / (1024.0 * 1024.0),
            n,
            if n == 1 { "" } else { "s" }
        ),
        None => String::new(),
    };
    format!(
        "mem: {head}; buffers: log {:.0} KB, servers {:.0} KB, traffic {:.0} KB, config {:.0} KB ({} KB together){tex}",
        kb(buffers.log),
        kb(buffers.servers),
        kb(buffers.traffic),
        kb(buffers.config),
        kb(buffers.total())
    )
}

/// This process's working set and private bytes.
#[cfg(windows)]
pub fn process() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut c = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS>();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) == 0 {
            return None;
        }
        Some((c.WorkingSetSize as u64, c.PagefileUsage as u64))
    }
}

#[cfg(not(windows))]
pub fn process() -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffers_add_up_and_the_line_says_so() {
        let b = Buffers {
            log: 400 * 1024,
            servers: 12 * 1024,
            traffic: 3 * 1024,
            config: 9 * 1024,
        };
        assert_eq!(b.total(), 424 * 1024);
        let l = line(&b, Some((80 * 1024 * 1024, 70 * 1024 * 1024)), None);
        assert!(l.contains("working set 80.0 MB"), "{l}");
        assert!(l.contains("private 70.0 MB"), "{l}");
        assert!(l.contains("log 400 KB"), "{l}");
        assert!(l.contains("424 KB together"), "{l}");
    }

    #[test]
    fn a_log_is_measured_by_its_lines_not_its_count() {
        let lines = vec!["x".repeat(1000), "y".repeat(1000)];
        assert_eq!(log_bytes(&lines), 2000);
    }

    #[test]
    fn a_process_that_cannot_be_asked_says_unknown_rather_than_zero() {
        let l = line(&Buffers::default(), None, None);
        assert!(l.contains("unknown"), "{l}");
    }

    /// The atlas is the only thing we ask the framework to hold that can be
    /// megabytes, so the line has to carry it: without it, a private working set
    /// of 44.8 MB against a 30 KB payload has no answer in it.
    #[test]
    fn the_glyph_atlas_is_on_the_line_and_only_when_it_was_read() {
        let b = Buffers::default();
        let l = line(&b, None, Some((2048, 1024, 7)));
        assert!(l.contains("glyph atlas 2048x1024"), "{l}");
        assert!(l.contains("8.0 MB"), "{l}");
        assert!(l.contains("7 textures"), "{l}");
        let one = line(&b, None, Some((1024, 1024, 1)));
        assert!(one.contains("1 texture"), "{one}");
        assert!(!one.contains("1 textures"), "{one}");
        let none = line(&b, None, None);
        assert!(!none.contains("glyph atlas"), "{none}");
    }
}
