//! The Win32 half of `lockdir`: a folder only an administrator can write, and
//! the check that it took.
//!
//! The descriptor is built from one SDDL string, so the entries that go on the
//! folder are readable here rather than assembled a field at a time:
//!
//! `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)`
//!
//! `D:P` is a DACL marked protected, so the folder keeps exactly these entries
//! and inherits nothing from the folder above it - which is the point, because
//! the folder above it is the data folder, where the user's own settings live
//! and the user can write. `OICI` carries the two entries onto everything
//! created inside, so the config written after the lock is covered by it.
//! `SY` is SYSTEM and `BA` is the built-in Administrators group, both with `FA`,
//! file all access. Nobody else is named, so nobody else is allowed.
//!
//! Setting it and believing the return code is not enough for a control that
//! the connection depends on, so the folder is read back and the DACL is
//! checked to be present, protected, and carrying exactly the two entries that
//! were set.
//!
//! This file is the Windows part and it has never run in a test: a Linux build
//! cannot make this call, and the machine that runs it is his. What is tested
//! off Windows is the decision in `lockdir` - which mode needs the lock, and
//! what the user is told when it cannot be applied.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW,
    SetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorControl, GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
};

const SDDL_REVISION_1: u32 = 1;

/// Administrators and SYSTEM, full control, nothing inherited and nobody else.
const SDDL: &str = "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// How many entries the SDDL above names. The readback counts them, and then
/// checks which ones they are.
const ENTRIES: u16 = 2;

/// SYSTEM and the built-in Administrators group, as the readback names them.
const SYSTEM_ACE: &str = "SYSTEM";
const ADMINS_ACE: &str = "Administrators";

fn wide(s: &Path) -> Vec<u16> {
    s.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// Make `dir` writable by administrators and SYSTEM only, then check that it
/// is. An error is the sentence the log gets; the caller turns it into the
/// refusal the window shows.
pub fn lock(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} is not there to lock", dir.display()));
    }
    let sddl: Vec<u16> = SDDL.encode_utf16().chain(std::iter::once(0)).collect();
    let mut name = wide(dir);
    unsafe {
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err("could not build the folder's security descriptor".to_string());
        }
        let mut present: i32 = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut defaulted: i32 = 0;
        let ok = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
        if ok == 0 || present == 0 || dacl.is_null() {
            LocalFree(sd as *mut std::ffi::c_void);
            return Err("the security descriptor came back without a DACL".to_string());
        }
        let rc = SetNamedSecurityInfoW(
            name.as_mut_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        );
        LocalFree(sd as *mut std::ffi::c_void);
        if rc != ERROR_SUCCESS {
            return Err(format!(
                "Windows refused to change the access to {} (error {rc})",
                dir.display()
            ));
        }
    }
    check(dir)
}

/// Read the folder's DACL back and confirm it is the one that was set. A call
/// that returned success and did not take is a refusal, not a pass.
fn check(dir: &Path) -> Result<(), String> {
    let name = wide(dir);
    unsafe {
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let rc = GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        );
        if rc != ERROR_SUCCESS {
            return Err(format!(
                "the access to {} could not be read back (error {rc})",
                dir.display()
            ));
        }
        let mut control: u16 = 0;
        let mut revision: u32 = 0;
        let ctl_ok = GetSecurityDescriptorControl(sd, &mut control, &mut revision);
        let protected = ctl_ok != 0 && (control & SE_DACL_PROTECTED as u16) != 0;
        let entries = if dacl.is_null() { 0 } else { (*dacl).AceCount };
        let accounts = if dacl.is_null() {
            Vec::new()
        } else {
            ace_accounts(dacl, entries)
        };
        LocalFree(sd as *mut std::ffi::c_void);
        if !protected {
            return Err(format!(
                "{} still inherits the access of the folder above it",
                dir.display()
            ));
        }
        if entries != ENTRIES {
            return Err(format!(
                "{} has {entries} access entries instead of {ENTRIES}",
                dir.display()
            ));
        }
        // the entries have to be the two that were asked for, not two of
        // anything: a DACL with exactly two entries naming someone else would
        // pass a count and fail the point
        let mut want = vec![SYSTEM_ACE, ADMINS_ACE];
        let mut got = accounts;
        want.sort_unstable();
        got.sort_unstable();
        if got != want {
            return Err(format!(
                "{} does not name exactly SYSTEM and Administrators: {}",
                dir.display(),
                got.join(", ")
            ));
        }
    }
    Ok(())
}

/// Which accounts a DACL's entries name, read straight off each ACE's SID.
///
/// Compared numerically rather than by name: `ConvertSidToStringSidW` is not in
/// the bindings this crate carries, and the numbers are the identity anyway.
/// SYSTEM is S-1-5-18: authority 5, one sub-authority, 18. Administrators is
/// S-1-5-32-544: authority 5, two sub-authorities, 32 and 544.
fn ace_accounts(dacl: *mut ACL, count: u16) -> Vec<&'static str> {
    use windows_sys::Win32::Security::{GetAce, ACCESS_ALLOWED_ACE, ACE_HEADER, SID};
    let mut out = Vec::new();
    for i in 0..count as u32 {
        let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
        if unsafe { GetAce(dacl, i, &mut ace) } == 0 || ace.is_null() {
            out.push("unreadable");
            continue;
        }
        unsafe {
            let header = ace as *const ACE_HEADER;
            // 0 is ACCESS_ALLOWED_ACE_TYPE: anything else is not the entry the
            // SDDL above builds
            if (*header).AceType != 0 {
                out.push("not-an-allow-ace");
                continue;
            }
            let allowed = ace as *const ACCESS_ALLOWED_ACE;
            let sid = &(*allowed).SidStart as *const u32 as *const SID;
            let nt = (*sid).IdentifierAuthority.Value == [0, 0, 0, 0, 0, 5];
            let n = (*sid).SubAuthorityCount as usize;
            let subs = std::slice::from_raw_parts((*sid).SubAuthority.as_ptr(), n.min(8));
            out.push(match (nt, subs) {
                (true, [18]) => "SYSTEM",
                (true, [32, 544]) => "Administrators",
                _ => "someone else",
            });
        }
    }
    out
}
