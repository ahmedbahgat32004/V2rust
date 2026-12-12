//! Windows system proxy (WinINet / "Internet Options") control with backup and
//! restore, so the user's own proxy settings are never lost.

use std::path::PathBuf;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

const OVERRIDE: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.2*;172.30.*;172.31.*;192.168.*;<local>";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct ProxyBackup {
    pub enable: Option<u32>,
    pub server: Option<String>,
    pub bypass: Option<String>,
}

fn key() -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(PATH, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("cannot open Internet Settings: {e}"))
}

fn read_backup(k: &RegKey) -> ProxyBackup {
    ProxyBackup {
        enable: k.get_value::<u32, _>("ProxyEnable").ok(),
        server: k.get_value::<String, _>("ProxyServer").ok(),
        bypass: k.get_value::<String, _>("ProxyOverride").ok(),
    }
}

#[link(name = "wininet")]
extern "system" {
    fn InternetSetOptionW(
        hinternet: *mut core::ffi::c_void,
        dwoption: u32,
        lpbuffer: *mut core::ffi::c_void,
        dwbufferlength: u32,
    ) -> i32;
}

fn notify_windows() {
    const INTERNET_OPTION_REFRESH: u32 = 37;
    const INTERNET_OPTION_SETTINGS_CHANGED: u32 = 39;
    unsafe {
        InternetSetOptionW(std::ptr::null_mut(), INTERNET_OPTION_SETTINGS_CHANGED, std::ptr::null_mut(), 0);
        InternetSetOptionW(std::ptr::null_mut(), INTERNET_OPTION_REFRESH, std::ptr::null_mut(), 0);
    }
}

fn marker_path() -> PathBuf {
    crate::store::data_dir().join("proxy-backup.json")
}

/// Point the Windows system proxy at our local HTTP port.
/// Returns the previous settings so they can be restored later.
pub fn enable(host_port: &str) -> Result<ProxyBackup, String> {
    let k = key()?;
    let backup = read_backup(&k);
    // persist the backup first: if we die before restoring, the next launch can
    if let Some(dir) = marker_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(txt) = serde_json::to_string_pretty(&backup) {
        let _ = std::fs::write(marker_path(), txt);
    }

    k.set_value("ProxyEnable", &1u32)
        .map_err(|e| format!("cannot enable system proxy: {e}"))?;
    k.set_value("ProxyServer", &host_port.to_string())
        .map_err(|e| format!("cannot set proxy server: {e}"))?;
    k.set_value("ProxyOverride", &OVERRIDE.to_string())
        .map_err(|e| format!("cannot set proxy bypass list: {e}"))?;
    notify_windows();
    Ok(backup)
}

/// Put the previous settings back.
pub fn restore(backup: &ProxyBackup) -> Result<(), String> {
    let k = key()?;
    match backup.enable {
        Some(v) => {
            let _ = k.set_value("ProxyEnable", &v);
        }
        None => {
            let _ = k.set_value("ProxyEnable", &0u32);
        }
    }
    if let Some(s) = &backup.server {
        let _ = k.set_value("ProxyServer", s);
    }
    if let Some(b) = &backup.bypass {
        let _ = k.set_value("ProxyOverride", b);
    }
    notify_windows();
    let _ = std::fs::remove_file(marker_path());
    Ok(())
}

/// Turn the system proxy off entirely (used when we have no backup at all).
pub fn disable() -> Result<(), String> {
    let k = key()?;
    let _ = k.set_value("ProxyEnable", &0u32);
    notify_windows();
    Ok(())
}

/// If a previous run left the proxy pointing at us, put it back.
/// Returns true when something was repaired.
pub fn repair_leftover() -> bool {
    let p = marker_path();
    if !p.exists() {
        return false;
    }
    let txt = std::fs::read_to_string(&p).unwrap_or_default();
    match serde_json::from_str::<ProxyBackup>(&txt) {
        Ok(b) => {
            let _ = restore(&b);
            true
        }
        Err(_) => {
            let _ = disable();
            let _ = std::fs::remove_file(&p);
            true
        }
    }
}
