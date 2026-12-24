//! The installer, checked where it can be checked without Windows.
//!
//! `dist/v2rayrust.iss` is compiled by ISCC on the Windows runner, which is the
//! only place it can be compiled. What this suite holds is the part that would
//! rot silently: the file list, the two start-with-Windows names it has to clean
//! up, the admin-only install, and the promise that uninstalling does not take
//! his servers with it. Each of those is read out of the source that owns it
//! rather than retyped, so the installer cannot drift away from the app.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    let p: PathBuf = root().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn iss() -> String {
    read("dist/v2rayrust.iss").replace("\r\n", "\n")
}

/// The same script with Inno's own defines filled in. The script names the app
/// and the exe through `{#AppName}` and `{#AppExe}`, so a check for the literal
/// file name has to read what ISCC would read.
fn iss_named() -> String {
    iss().replace("{#AppExe}", "V2RayRust.exe").replace("{#AppName}", "V2RayRust")
}

/// A constant's value out of a source file: `pub const NAME: &str = "value";`
fn constant(source: &str, name: &str) -> String {
    let needle = format!("pub const {name}:");
    let line = source
        .lines()
        .find(|l| l.trim_start().starts_with(&needle))
        .unwrap_or_else(|| panic!("{name} is not a constant in the source any more"));
    let first = line.find('"').expect("a quoted value");
    let rest = &line[first + 1..];
    let end = rest.find('"').expect("a closing quote");
    rest[..end].to_string()
}

/// Every file the package carries, from the manifest that lists them. The source
/// archive is not one of them: it is a copy of the tree, not a file to install.
fn packaged_files() -> Vec<String> {
    let mut out = Vec::new();
    for line in read("dist/PACKAGE-FILES.txt").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let path = line.split_whitespace().next().unwrap_or("");
        out.push(path.to_string());
    }
    out
}

/// The installer carries the program, the core, and everything the zip carries
/// beside them. A file the zip has and the installer does not is a person whose
/// install is missing a licence or the network fix.
#[test]
fn the_installer_carries_every_file_the_zip_carries() {
    let iss = iss_named();
    let mut missing: Vec<String> = Vec::new();
    for path in packaged_files() {
        // the script itself is in the manifest because the manifest covers the
        // folder; it is the thing doing the carrying, not a file to carry
        if path.ends_with(".iss") {
            continue;
        }
        let name = Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path)
            .to_string();
        // the manifest names the licences one by one; the script carries them
        // with a wildcard, which is the same set
        let covered = if name.starts_with("LICENSE-") {
            iss.contains("LICENSE-*.txt")
        } else {
            iss.contains(&format!("\\{name}\""))
        };
        if !covered {
            missing.push(path);
        }
    }
    assert!(
        missing.is_empty(),
        "the installer does not carry these files the package has: {missing:#?}"
    );
    for name in [
        "V2RayRust.exe",
        "sing-box.exe",
        "wintun.dll",
        "NOTICE.txt",
        "Fix-Network.bat",
        "README.txt",
        "SOURCE-COMMIT.txt",
    ] {
        assert!(
            iss.contains(&format!("\\{name}\"")),
            "the installer does not carry {name}"
        );
    }
}

/// The hole the installer exists to close: the zip version left a Run entry and a
/// logon task pointing at a folder the user can write to. Their names are the
/// app's own, read here out of `src/autostart.rs` so a rename cannot leave the
/// cleanup behind.
#[test]
fn the_installer_removes_the_zip_eras_start_with_windows_entries() {
    let autostart = read("src/autostart.rs");
    let run_key = constant(&autostart, "RUN_KEY");
    let value = constant(&autostart, "VALUE");
    let task = constant(&autostart, "TASK");
    let iss = iss_named();

    // the Run value: the key's path after the hive, and the value's name
    let subkey = run_key
        .split_once("\\Software\\")
        .map(|(_, rest)| format!("Software\\{rest}"))
        .unwrap_or_else(|| panic!("RUN_KEY is not a path under a hive any more: {run_key}"));
    assert!(
        iss.contains(&format!("Root: HKCU; Subkey: \"{subkey}\"")),
        "the installer does not delete the Run entry the zip version wrote ({subkey})"
    );
    assert!(
        iss.contains(&format!("ValueName: \"{value}\"")),
        "the installer does not name the Run value {value:?}"
    );
    assert!(
        iss.contains("deletevalue"),
        "the Run entry is named but never deleted"
    );

    // the logon task, deleted by the same name the app creates it with. The
    // delete lives in [Code] because schtasks answers "cannot find the task" on a
    // machine that never had one, and that exit code must not fail an install.
    let code = &iss[iss.find("[Code]").expect("no [Code] section")..];
    assert!(code.contains("schtasks.exe"), "the logon task is never removed");
    assert!(
        code.contains(&format!("/Delete /TN \"{task}\" /F")),
        "no schtasks delete names the task {task:?}"
    );
    assert!(
        code.contains("CurStepChanged") && code.contains("ssPostInstall"),
        "the task is not removed on install"
    );
    assert!(
        code.contains("CurUninstallStepChanged") && code.contains("usUninstall"),
        "the task is not removed on uninstall"
    );
    // and the install must not be able to fail on it: the exit code is taken and
    // thrown away, never checked
    assert!(
        code.contains("ResultCode") && !code.contains("if ResultCode"),
        "the delete's exit code is checked, so a machine without the task fails the install"
    );
}

/// Per-machine, admin, into Program Files: that is the security property. A
/// per-user install would land in a folder the user can write to again, and the
/// installer would have changed nothing.
#[test]
fn the_installer_is_machine_wide_and_needs_admin() {
    let iss = iss();
    for want in [
        "PrivilegesRequired=admin",
        "DefaultDirName={autopf}\\V2RayRust",
        "ArchitecturesInstallIn64BitMode=x64compatible",
    ] {
        assert!(iss.contains(want), "the installer does not say {want:?}");
    }
    // a fixed AppId is what makes a second install an upgrade in place
    let id = iss
        .lines()
        .find(|l| l.starts_with("AppId="))
        .expect("no AppId: a second install would appear beside the first");
    assert!(
        id.matches('-').count() >= 4,
        "the AppId is not a fixed GUID: {id:?}"
    );
    // and the icon is the app's own, from the file that exists
    assert!(
        iss.contains("SetupIconFile=..\\res\\icon.ico"),
        "the installer does not carry the app's icon"
    );
    assert!(
        root().join("res/icon.ico").is_file(),
        "res/icon.ico is gone, so the installer would ship without an icon"
    );
}

/// His servers, settings and traffic history are not a component of the install.
/// Uninstalling removes the program and says so in the question it asks first.
#[test]
fn uninstalling_does_not_touch_his_data() {
    let iss = iss();
    let mut section = String::new();
    let mut inside = false;
    for line in iss.lines() {
        if line.starts_with('[') {
            inside = line.trim() == "[UninstallDelete]";
            continue;
        }
        if inside {
            section.push_str(line);
            section.push('\n');
        }
    }
    assert!(
        section.contains("{app}"),
        "the uninstaller does not remove the program it installed: {section:?}"
    );
    for forbidden in ["{appdata}", "{userappdata}", "{localappdata}", "V2RayRust\\state"] {
        assert!(
            !section.contains(forbidden),
            "the uninstaller deletes {forbidden}, which is where his data lives"
        );
    }
    let confirm = iss
        .lines()
        .find(|l| l.starts_with("ConfirmUninstall="))
        .expect("the uninstall question is the default one, which reads as removing his servers too");
    assert!(
        confirm.contains("%APPDATA%\\V2RayRust"),
        "the uninstall question does not say where his data stays: {confirm:?}"
    );
    assert!(
        confirm.contains("not touched"),
        "the uninstall question does not promise to leave his data alone: {confirm:?}"
    );
}

/// Setup refuses to run while the app is running: a copy that is up holds the exe
/// and, with a tunnel, the adapter and the firewall session.
#[test]
fn setup_refuses_while_the_app_is_running() {
    let iss = iss();
    assert!(
        iss.contains("function InitializeSetup(): Boolean;"),
        "setup does not ask anything before it starts replacing files"
    );
    assert!(
        iss.contains("tasklist.exe") && iss.contains("IMAGENAME eq {#AppExe}"),
        "setup does not look for a running copy of the app"
    );
    let code = &iss[iss.find("[Code]").expect("no [Code] section")..];
    assert!(
        code.contains("Result := False;"),
        "the running-copy check never refuses"
    );
    assert!(
        code.contains("Quit it first"),
        "the refusal does not say what to do"
    );
}
