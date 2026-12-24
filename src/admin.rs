//! Administrator detection and relaunch. VPN mode needs it.

use std::ffi::c_void;
use std::ptr;

const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ELEVATION: u32 = 20;

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: isize, access: u32, token: *mut isize) -> i32;
    fn GetTokenInformation(token: isize, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        operation: *const u16,
        file: *const u16,
        params: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Is this process running as administrator?
pub fn is_elevated() -> bool {
    unsafe {
        let mut token: isize = 0;
        // -1 is the pseudo handle for the current process
        if OpenProcessToken(-1, TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut ret: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION,
            &mut elevated as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
            &mut ret,
        );
        CloseHandle(token);
        ok != 0 && elevated == 1
    }
}

/// Start a second copy of ourselves with the UAC prompt.
/// The argument the app hands the copy it starts, so that copy knows it is a
/// relaunch and waits for this one to let go of the port.
pub const RELAUNCH_FLAG: &str = "--relaunched";

pub fn relaunch_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_w = wide(&exe.display().to_string());
    let verb = wide("runas");
    // The flag is the difference between "a second copy" and "the copy that
    // replaces this one": the old code slept 250 ms and left, and pressing the
    // button could leave him with no window at all.
    let params = wide(RELAUNCH_FLAG);
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            exe_w.as_ptr(),
            params.as_ptr(),
            ptr::null(),
            1,
        )
    };
    if rc as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Windows refused to elevate this app (code {rc}). Right-click V2RayRust.exe and choose \"Run as administrator\"."
        ))
    }
}
