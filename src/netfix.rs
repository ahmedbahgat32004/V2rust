//! Network cleanup: remove the tunnel routes and DNS, and put the Windows
//! proxy settings back. This is the safety net, so it uses PowerShell with an
//! encoded command (no quoting problems) and never touches the physical adapter.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

/// The sentence a person reads, in the language the window is in: every failure
/// this module reports is what he sees when the network repair does not work.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn encode_ps(script: &str) -> String {
    // -EncodedCommand wants base64 of UTF-16LE
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    base64_encode(&utf16)
}

fn base64_encode(data: &[u8]) -> String {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    STANDARD.encode(data)
}

fn run_ps(script: &str) -> Result<String, String> {
    let out = Command::new(crate::sysbin::exe("powershell"))
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-EncodedCommand")
        .arg(encode_ps(script))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| sayf("could not run PowerShell: {}", &[&e]))?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(s.trim().to_string())
}

fn cleanup_script(tun: &str, reset_proxy: bool) -> String {
    let tun = crate::psscript::quote(tun);
    let mut s = format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $n={tun}\n\
         Get-NetRoute -InterfaceAlias $n -ErrorAction SilentlyContinue | Remove-NetRoute -Confirm:$false -ErrorAction SilentlyContinue\n\
         Set-DnsClientServerAddress -InterfaceAlias $n -ResetServerAddresses -ErrorAction SilentlyContinue\n\
         Get-NetAdapter -IncludeHidden -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like \"$n*\" }} | ForEach-Object {{ Disable-NetAdapter -Name $_.Name -Confirm:$false -ErrorAction SilentlyContinue; Remove-NetAdapter -Name $_.Name -Confirm:$false -IncludeHidden -ErrorAction SilentlyContinue }}\n"
    );
    if reset_proxy {
        s.push_str(
            "netsh winhttp reset proxy | Out-Null\n\
             $p='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings'\n\
             Set-ItemProperty -Path $p -Name ProxyEnable -Value 0 -ErrorAction SilentlyContinue\n",
        );
    }
    s.push_str("Write-Output 'ok'\n");
    s
}

/// Delete the tunnel adapter's routes in this process, with no PowerShell.
///
/// This is the hot path: it runs on every disconnect and every rollback, and a
/// PowerShell start costs most of a second on a machine that is already busy.
/// The IP Helper table is read once, every row belonging to the tunnel's own
/// adapter is deleted, and the count comes back. The adapter itself and the DNS
/// reset still go through PowerShell, because nothing in-process does those
/// safely - they are the cold path, and they only matter after a crash.
///
/// Returns how many routes were removed. A failure here is not fatal: the
/// caller falls back to the full PowerShell cleanup.
#[cfg(windows)]
pub fn cleanup_routes_direct(tun: &str) -> Result<usize, String> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        DeleteIpForwardEntry2, FreeMibTable, GetIpForwardTable2,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH;
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;
    unsafe {
        let alias = wide(tun);
        let mut luid: NET_LUID_LH = std::mem::zeroed();
        let rc = windows_sys::Win32::NetworkManagement::IpHelper::ConvertInterfaceAliasToLuid(
            alias.as_ptr(),
            &mut luid,
        );
        if rc != 0 {
            return Err(say("the tunnel adapter is not there"));
        }
        let mut table: *mut windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_TABLE2 =
            std::ptr::null_mut();
        let rc = GetIpForwardTable2(AF_UNSPEC, &mut table);
        if rc != 0 || table.is_null() {
            return Err(sayf("the route table could not be read (0x{})", &[&format!("{rc:08x}")]));
        }
        let mut removed = 0usize;
        let n = (*table).NumEntries as usize;
        let rows = std::ptr::addr_of!((*table).Table) as *const
            windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2;
        for i in 0..n {
            let row = &*rows.add(i);
            if row.InterfaceLuid.Value == luid.Value && DeleteIpForwardEntry2(row) == 0 {
                removed += 1;
            }
        }
        FreeMibTable(table as *const core::ffi::c_void);
        Ok(removed)
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(not(windows))]
pub fn cleanup_routes_direct(_tun: &str) -> Result<usize, String> {
    Err("Windows only".into())
}

/// Same cleanup, but fire-and-forget: used on exit and on rollback so the
/// window never waits on PowerShell.
pub fn cleanup_tunnel_detached(tun: &str) {
    // the routes go first, in this process, so a rollback does not wait for a
    // PowerShell start. The full cleanup still runs after it, for the adapter
    // and the DNS entries.
    let _ = cleanup_routes_direct(tun);
    let _ = Command::new(crate::sysbin::exe("powershell"))
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-EncodedCommand")
        .arg(encode_ps(&cleanup_script(tun, false)))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Remove the tunnel's routes and DNS entries. Safe to run at any time.
pub fn cleanup_tunnel(tun: &str) -> Result<(), String> {
    let out = run_ps(&cleanup_script(tun, false))?;
    if out.contains("ok") {
        Ok(())
    } else {
        Err(out)
    }
}

/// The full recovery used by the "Restore my network" button and the .bat file.
pub fn restore_network(tun: &str) -> Result<String, String> {
    run_ps(&cleanup_script(tun, true))
}

/// Remove a leftover tunnel adapter and its routes before a connect.
///
/// A run that was killed leaves the wintun adapter behind, and the next start
/// fails with "configure tun interface: Cannot create a file when that file
/// already exists". This clears the adapter and the state it left, and says
/// whether anything was actually found.
pub fn clear_tunnel_adapter(tun: &str) -> Result<bool, String> {
    let tun = crate::psscript::quote(tun);
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $n={tun}\n\
         $found=0\n\
         Get-NetAdapter -IncludeHidden -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like \"$n*\" }} | ForEach-Object {{ $found=1; Disable-NetAdapter -Name $_.Name -Confirm:$false -ErrorAction SilentlyContinue; Remove-NetAdapter -Name $_.Name -Confirm:$false -IncludeHidden -ErrorAction SilentlyContinue }}\n\
         Get-NetRoute -InterfaceAlias $n -ErrorAction SilentlyContinue | Remove-NetRoute -Confirm:$false -ErrorAction SilentlyContinue\n\
         Set-DnsClientServerAddress -InterfaceAlias $n -ResetServerAddresses -ErrorAction SilentlyContinue\n\
         Write-Output \"found=$found\"\n"
    );
    let out = run_ps(&script)?;
    if !out.contains("found=") {
        return Err(out);
    }
    Ok(out.contains("found=1"))
}

/// The same repair, run elevated. This is what the "Repair network" button
/// does: one UAC prompt, then the adapter and every trace of the tunnel are
/// removed, whether or not this process is running as administrator.
pub fn repair_elevated(tun: &str) -> Result<(), String> {
    let inner = cleanup_script(tun, true);
    let enc = encode_ps(&inner);
    // the outer PowerShell only asks Windows to start the elevated one
    let script = format!(
        "Start-Process -FilePath 'powershell' -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand','{enc}'"
    );
    let out = run_ps(&script)?;
    if out.to_ascii_lowercase().contains("canceled") || out.contains("0x800704C7") {
        return Err(say("the elevation prompt was cancelled"));
    }
    if out.is_empty() {
        Ok(())
    } else {
        // Start-Process says nothing on success; anything here is a real error
        Err(out)
    }
}

/// Is a tunnel adapter still on this machine? Used to explain a failure.
pub fn tunnel_adapter_present(tun: &str) -> bool {
    let tun = crate::psscript::quote(tun);
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $n={tun}\n\
         if (Get-NetAdapter -IncludeHidden -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like \"$n*\" }}) {{ 'yes' }} else {{ 'no' }}\n"
    );
    match run_ps(&script) {
        Ok(s) => s.contains("yes"),
        Err(_) => false,
    }
}

/// Does a default route still exist? Used to confirm recovery worked.
pub fn has_default_route() -> bool {
    let script = "if (Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue) { 'yes' } else { 'no' }\n";
    match run_ps(script) {
        Ok(s) => s.contains("yes"),
        Err(_) => true,
    }
}

/// Stop a core that this app left behind. Only a process whose image sits in
/// this app's own folder is touched: another VPN client's sing-box is none of
/// our business, and anything we cannot prove is ours is left alone and
/// reported.
///
/// Three guards, because stopping the wrong process is how a working session
/// gets killed. The process must not be this one. Its image must sit in our own
/// folder. And it must have started before this app did, so a core this session
/// starts while the check is still running can never be the one that is
/// stopped. Returns how many were stopped, and what was left alone.
pub fn kill_stray_cores(our_dir: &str, our_pid: u32) -> Result<(usize, Vec<String>), String> {
    let dir = our_dir.trim_end_matches('\\');
    // the folder is a path the user chose, and it may hold an apostrophe:
    // this script runs elevated, so it goes in as a quoted literal
    let dir_q = crate::psscript::quote(dir);
    // `$me` is this process. It matches the same image name and the same
    // folder, so without this line the app would stop itself.
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'\n\
         $dir={dir_q}\n\
         $me={our_pid}\n\
         $left=@()\n\
         $killed=0\n\
         $mine=(Get-Process -Id $me -ErrorAction SilentlyContinue).StartTime\n\
         Get-Process -Name 'sing-box','V2RayRust','xray' -ErrorAction SilentlyContinue | ForEach-Object {{\n\
           $p=$_\n\
           if ($p.Id -eq $me) {{ return }}\n\
           $path=$p.Path\n\
           if (-not $path -or -not $path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase)) {{\n\
             $left += (\"$($p.ProcessName):$($p.Id)\")\n\
             return\n\
           }}\n\
           if ($mine -and $p.StartTime -and $p.StartTime -ge $mine) {{ return }}\n\
           Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue\n\
           $killed++\n\
         }}\n\
         'killed=' + $killed + ' left=' + ($left -join ',')\n"
    );
    let out = run_ps(&script)?;
    let killed = out
        .split("killed=")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse::<usize>().ok())
        .ok_or_else(|| out.clone())?;
    let left: Vec<String> = out
        .split("left=")
        .nth(1)
        .map(|rest| {
            rest.trim()
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    Ok((killed, left))
}
