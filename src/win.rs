//! The one Win32 call the app makes outside of system-proxy and route work:
//! bringing its own window back to the front. Done straight against the OS
//! window, so a tray click still works when the app is hidden and no frame is
//! being painted.

/// Show, un-minimise and focus the main window. Safe to call from any thread.
pub fn show_main_window() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, FindWindowW, IsZoomed, SetForegroundWindow, ShowWindow, SW_RESTORE,
            SW_SHOW,
        };
        let title: Vec<u16> = "V2RayRust\0".encode_utf16().collect();
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            // SW_RESTORE also un-maximises, so a maximised window hidden to the
            // tray would come back as a normal one. A zoomed window only needs
            // to be shown.
            if IsZoomed(hwnd) == 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            ShowWindow(hwnd, SW_SHOW);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
        }
    }
}

/// Is any part of this rectangle on a monitor that exists right now?
///
/// A saved window position can point at a screen that is no longer plugged in,
/// which would open the app somewhere the user cannot see it. Three points are
/// enough: a monitor is a rectangle, so a window overlapping one contains at
/// least one of its corners, its centre, or a point just inside the edge.
pub fn on_a_monitor(x: f32, y: f32, w: f32, h: f32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
        let pts = [
            (x + 4.0, y + 4.0),
            (x + w / 2.0, y + h / 2.0),
            (x + w - 4.0, y + 24.0),
        ];
        for (px, py) in pts {
            let p = POINT {
                x: px as i32,
                y: py as i32,
            };
            if MonitorFromPoint(p, MONITOR_DEFAULTTONULL) != 0 {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, w, h);
        true
    }
}

/// A plain message box, for the one place the app has no window to talk in:
/// the end of a `--selftest` run, where the result must not depend on the user
/// finding a log file first.
pub fn message_box(title: &str, text: &str) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let b: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(0, b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONINFORMATION);
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text);
    }
}
