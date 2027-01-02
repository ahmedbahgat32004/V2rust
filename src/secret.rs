//! Secrets at rest.
//!
//! The state file holds the two values that grant access to a server: the UUID
//! of a vless/vmess server and the password of a trojan or shadowsocks one. On
//! Windows both are sealed with DPAPI, under the user's own account, so the file
//! on disk is useless to anything that copies it off the machine and useless to
//! another account on the same machine.
//!
//! Two things this deliberately does not do:
//!
//! * It does not claim to seal anything on a build without DPAPI. Such a build
//!   writes `plain:v1:` and the marker says so, rather than writing a value that
//!   looks encrypted and is not. The tests run on Linux, and a marker that lies
//!   would make them worthless.
//! * It never fails to read an old value. A file written before this existed
//!   holds the secret in clear; `unseal` returns it unchanged, so the first load
//!   of his existing file cannot lose a server. The next save seals it.
//!
//! What is not sealed, and why: `pbk` (the REALITY public key) and `sid` (the
//! short id) are public identifiers that travel in the clear inside every share
//! link and every handshake. Encrypting them would protect nothing and would
//! make the file unreadable to the very tool that has to read it.

use base64::Engine;

/// The marker a DPAPI-sealed value carries.
pub const SEALED: &str = "dpapi:v1:";
/// The marker a value carries on a build with no DPAPI: not a secret at rest.
pub const PLAIN: &str = "plain:v1:";

/// Whether a state that is about to be written carries anything under the plain
/// marker, which is the question the one log line about it answers.
pub fn any_plain(st: &crate::store::AppState) -> bool {
    st.servers.iter().any(|s| {
        s.uuid.starts_with(PLAIN)
            || s.password.starts_with(PLAIN)
            || s.plugin_opts.starts_with(PLAIN)
            || s.raw.starts_with(PLAIN)
    }) || st.subs.iter().any(|s| s.url.starts_with(PLAIN))
}

/// Whether this build can seal anything at all.
pub const fn can_seal() -> bool {
    cfg!(windows)
}

/// Seal one value for the state file.
pub fn seal(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    if is_sealed(plain) {
        return plain.to_string();
    }
    match imp::seal(plain.as_bytes()) {
        Ok(bytes) => format!("{}{}", imp::MARKER, base64::engine::general_purpose::STANDARD.encode(bytes)),
        // A value that cannot be sealed is written under the plain marker
        // rather than lost: a server the user cannot connect to is worse than a
        // secret the operating system would not protect.
        Err(_) => format!("{PLAIN}{}", base64::engine::general_purpose::STANDARD.encode(plain.as_bytes())),
    }
}

/// Read one value from the state file. A value with no marker is a plaintext
/// secret from an older file and comes back exactly as it was.
pub fn unseal(stored: &str) -> String {
    if stored.is_empty() {
        return String::new();
    }
    if let Some(rest) = stored.strip_prefix(SEALED) {
        // a build without DPAPI cannot read a value DPAPI sealed, and it must
        // not pretend the decoded bytes are the secret
        if !can_seal() {
            return String::new();
        }
        if let Some(bytes) = decode(rest) {
            if let Ok(plain) = imp::unseal(&bytes) {
                return String::from_utf8_lossy(&plain).to_string();
            }
        }
        // sealed by another account or another machine: it cannot be read here,
        // and an empty value is the honest answer rather than a wrong one
        return String::new();
    }
    if let Some(rest) = stored.strip_prefix(PLAIN) {
        if let Some(bytes) = decode(rest) {
            return String::from_utf8_lossy(&bytes).to_string();
        }
        return String::new();
    }
    stored.to_string()
}

/// Whether a stored value is already sealed, so a save does not seal twice.
/// Bytes from the system's cryptographic generator. `false` when the system
/// will not provide them, and the caller must not quietly paper over that with
/// the clock: a value that guards something has to be unguessable, and time is
/// the first thing anyone guessing knows.
pub fn random_bytes(out: &mut [u8]) -> bool {
    imp::random(out)
}

pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(SEALED) || stored.starts_with(PLAIN)
}

fn decode(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        BCryptGenRandom, CryptProtectData, CryptUnprotectData, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    /// Fill the buffer from the system's cryptographic generator, which is the
    /// one source that cannot be predicted from the clock or the process id.
    pub fn random(out: &mut [u8]) -> bool {
        if out.is_empty() {
            return true;
        }
        unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                out.as_mut_ptr(),
                out.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            ) == 0
        }
    }

    pub const MARKER: &str = super::SEALED;

    fn blob(data: &[u8]) -> (CRYPT_INTEGER_BLOB, Vec<u8>) {
        // WFP/DPAPI keeps the buffer for the call only; the Vec owns it and
        // outlives the call.
        let mut owned = data.to_vec();
        let b = CRYPT_INTEGER_BLOB {
            cbData: owned.len() as u32,
            pbData: owned.as_mut_ptr(),
        };
        (b, owned)
    }

    pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let (input, _keep) = blob(plain);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            let ok = CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err("DPAPI refused to protect the value".to_string());
            }
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as *mut core::ffi::c_void);
            Ok(bytes)
        }
    }

    pub fn unseal(sealed: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let (input, _keep) = blob(sealed);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            let ok = CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err("DPAPI refused to unprotect the value".to_string());
            }
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as *mut core::ffi::c_void);
            Ok(bytes)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub const MARKER: &str = super::PLAIN;

    /// No system generator on this side of the build, and nothing here needs
    /// one: the answer is false and the caller decides what to do about it.
    pub fn random(_out: &mut [u8]) -> bool {
        false
    }

    pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }

    pub fn unseal(stored: &[u8]) -> Result<Vec<u8>, String> {
        Ok(stored.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value written by this build is marked, and reads back exactly.
    #[test]
    fn a_secret_round_trips_and_is_marked() {
        let uuid = "11111111-2222-3333-4444-555555555555";
        let stored = seal(uuid);
        assert_ne!(stored, uuid, "the file must not hold the value in clear");
        assert!(is_sealed(&stored), "{stored}");
        assert_eq!(unseal(&stored), uuid);
        // sealing twice does not double-wrap
        assert_eq!(seal(&stored), stored);
    }

    /// The migration rule: a file written before this existed holds the secret
    /// in clear, and loading it must give the value back untouched.
    #[test]
    fn a_plaintext_value_from_an_older_file_is_read_as_it_is() {
        let uuid = "11111111-2222-3333-4444-555555555555";
        assert_eq!(unseal(uuid), uuid);
        assert!(!is_sealed(uuid));
    }

    /// The marker tells the truth about the build: on a build with no DPAPI the
    /// file says `plain:v1:`, so nobody reads a test artifact as a sealed file.
    #[test]
    fn the_marker_says_whether_the_build_can_seal() {
        let stored = seal("hunter2");
        if can_seal() {
            assert!(stored.starts_with(SEALED), "{stored}");
        } else {
            assert!(stored.starts_with(PLAIN), "{stored}");
        }
    }

    /// An empty secret stays empty, and a value sealed on another machine does
    /// not come back as garbage.
    #[test]
    fn an_unreadable_secret_comes_back_empty_rather_than_wrong() {
        assert_eq!(seal(""), "");
        assert_eq!(unseal(""), "");
        assert_eq!(unseal("dpapi:v1:bm90LXJlYWwtZGFwaWFieXRlcw=="), "");
    }
}
