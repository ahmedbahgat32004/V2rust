//! A link on the clipboard, without leaving a copy of it in clipboard history
//! or on another machine.
//!
//! A share link is the server's address, its transport and its key in one line,
//! and the app puts it on the clipboard so the user can paste it somewhere. The
//! ordinary clipboard is not where that should stop: Windows 10 and 11 keep a
//! history of what was copied, and with cloud clipboard switched on that history
//! follows the account to other machines. So the copy is made in one clipboard
//! session that also sets the two formats Windows reads to decide what may go
//! into the history and what may be uploaded:
//!
//!   * `CanIncludeInClipboardHistory` set to a zero DWORD keeps the item out of
//!     the local history, which is the list Win+V opens.
//!   * `CanUploadToCloudClipboard` set to a zero DWORD keeps it from being sent
//!     to the account's other machines.
//!
//! Both formats have to be set while the clipboard is open and being filled, so
//! the copy is done here rather than handed to the framework's own text copy.
//! If the clipboard is held by another program, or anything in the session
//! fails, the caller copies the ordinary way: a share that does not copy is
//! worse than a share that is in the history.

/// The format Windows reads to decide whether the item may be kept in the
/// clipboard history.
pub const HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";

/// The format Windows reads to decide whether the item may go to the cloud
/// clipboard.
pub const CLOUD_FORMAT: &str = "CanUploadToCloudClipboard";

/// The two formats, in the order they are set.
pub fn formats() -> [&'static str; 2] {
    [HISTORY_FORMAT, CLOUD_FORMAT]
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    /// `CF_UNICODETEXT`, the format the pasting program reads.
    const CF_UNICODETEXT: u32 = 13;

    /// Hand the system a block of `bytes` zeros, or a UTF-16 string.
    fn block(bytes: &[u8]) -> Result<HGLOBAL, String> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if h.is_null() {
                return Err("no memory for the clipboard".to_string());
            }
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err("the clipboard block could not be written".to_string());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            GlobalUnlock(h);
            Ok(h)
        }
    }

    fn zero_dword() -> Result<HGLOBAL, String> {
        block(&[0u8; 4])
    }

    pub fn copy(text: &str) -> Result<(), String> {
        // another program can hold the clipboard for the length of its own
        // paste, so the open is tried a few times before giving up
        let mut opened = false;
        for _ in 0..5 {
            if unsafe { OpenClipboard(0) } != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !opened {
            return Err("another program is holding the clipboard".to_string());
        }
        let r = unsafe { fill(text) };
        unsafe { CloseClipboard() };
        r
    }

    unsafe fn fill(text: &str) -> Result<(), String> {
        if EmptyClipboard() == 0 {
            return Err("the clipboard could not be emptied".to_string());
        }
        // the two decisions go in first, so the item is already marked as
        // private when the text arrives
        for name in formats() {
            let w: Vec<u16> = std::ffi::OsStr::new(name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let fmt = RegisterClipboardFormatW(w.as_ptr());
            if fmt == 0 {
                return Err(format!("Windows does not know the format {name}"));
            }
            let h = zero_dword()?;
            if SetClipboardData(fmt, h as HANDLE) == 0 {
                return Err(format!("the format {name} was not taken"));
            }
        }
        let mut utf16: Vec<u16> = text.encode_utf16().collect();
        utf16.push(0);
        let bytes: Vec<u8> = utf16.iter().flat_map(|u| u.to_ne_bytes()).collect();
        let h = block(&bytes)?;
        if SetClipboardData(CF_UNICODETEXT, h as HANDLE) == 0 {
            return Err("the text was not taken".to_string());
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::copy;

/// Off Windows there is no clipboard to keep a copy out of, and nothing calls
/// this: the window is Windows-only. It is here so the library still builds and
/// its tests still run on the machine that builds the release.
#[cfg(not(windows))]
pub fn copy(_text: &str) -> Result<(), String> {
    Err("there is no clipboard on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two names are the operating system's, not ours: a typo here is a
    /// link that sits in the clipboard history and syncs to the account's other
    /// machines while the app reports that it did not.
    #[test]
    fn the_formats_are_the_names_windows_reads() {
        assert_eq!(formats(), ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]);
    }
}
