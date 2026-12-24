//! Starting with Windows, and connecting on launch.
//!
//! Both are off until the user turns them on, and both say what they will do
//! before they do it. Nothing here is automatic: the app never adds itself to
//! a startup list without a switch being flipped, and it never connects to
//! anything at launch unless that switch is on.
//!
//! The two mechanisms are not interchangeable. A Run entry under the user's own
//! hive starts the app as the user, so a VPN-mode start still needs the
//! administrator rights the tunnel cannot be built without, and Windows asks
//! for them at sign-in. A scheduled task created with `/rl highest` starts it
//! already elevated, which is the only way to get a VPN session at sign-in
//! without a prompt, and creating that task needs elevation itself. So an
//! unelevated copy registers the Run entry and says, in the window, that the
//! prompt will still come.
//!
//! What to run is decided by pure functions below and checked by tests on any
//! platform; the `#[cfg(windows)]` part only spawns the programs.

/// Where a Run entry for this app lives.
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
/// The Run value's name.
pub const VALUE: &str = "V2RayRust";
/// The scheduled task's name.
pub const TASK: &str = "V2RayRust";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// HKCU\...\Run: starts as the user, no elevation.
    RunKey,
    /// A logon task created with highest privileges: starts elevated.
    Task,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: Kind,
    pub exe: String,
}

/// Which mechanism this copy can actually set up, and therefore which one it
/// should offer. `vpn_mode` is the mode the app would start in; `elevated` is
/// whether this process already holds administrator rights.
pub fn plan(vpn_mode: bool, elevated: bool, exe: &str) -> Plan {
    if vpn_mode && elevated {
        Plan { kind: Kind::Task, exe: exe.to_string() }
    } else {
        Plan { kind: Kind::RunKey, exe: exe.to_string() }
    }
}

/// The one sentence shown under the switch, so nobody has to guess what was
/// registered or why a prompt may still appear.
pub fn note(vpn_mode: bool, plan: &Plan) -> &'static str {
    match plan.kind {
        Kind::Task => crate::lang::tr(
            "Starts with Windows through a scheduled task that runs as administrator, so VPN mode comes up without a UAC prompt.",
        ),
        Kind::RunKey if vpn_mode => crate::lang::tr(
            "Starts with Windows from your account's Run key. Windows starts it as you, so VPN mode will not connect until you press the administrator button; turn this on from a copy running as administrator to get a scheduled task instead.",
        ),
        Kind::RunKey => crate::lang::tr(
            "Starts with Windows from your account's Run key. Proxy mode needs no administrator rights.",
        ),
    }
}

/// One program to run, with its exact arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub program: &'static str,
    pub args: Vec<String>,
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// The exe path as a command line value: quoted, because it usually contains a
/// space and an unquoted path would be split into two arguments.
pub fn quoted(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// Exactly what is run to make this plan live, in order. The other mechanism is
/// removed first so only one of them can ever be registered: two entries would
/// start the app twice.
pub fn install_steps(plan: &Plan) -> Vec<Step> {
    let other = match plan.kind {
        Kind::RunKey => Step {
            program: "schtasks",
            args: s(&["/delete", "/tn", TASK, "/f"]),
        },
        Kind::Task => Step {
            program: "reg",
            args: s(&["delete", RUN_KEY, "/v", VALUE, "/f"]),
        },
    };
    let chosen = match plan.kind {
        Kind::RunKey => Step {
            program: "reg",
            args: {
                let mut a = s(&["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d"]);
                a.push(quoted(&plan.exe));
                a.push("/f".to_string());
                a
            },
        },
        Kind::Task => Step {
            program: "schtasks",
            args: s(&[
                "/create", "/tn", TASK, "/tr", &quoted(&plan.exe), "/sc", "onlogon", "/rl",
                "highest", "/f",
            ]),
        },
    };
    vec![other, chosen]
}

/// Exactly what is run to take both mechanisms away. Deleting something that is
/// not there is not a failure: the caller checks the end state instead.
pub fn remove_steps() -> Vec<Step> {
    vec![
        Step {
            program: "reg",
            args: s(&["delete", RUN_KEY, "/v", VALUE, "/f"]),
        },
        Step {
            program: "schtasks",
            args: s(&["/delete", "/tn", TASK, "/f"]),
        },
    ]
}

/// What the app should do about connecting when it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnLaunch {
    Connect,
    Skip(&'static str),
}

/// The decision, with its reason. `enabled` is the switch, `has_server` is
/// whether a server is selected, and the last two are the mode it would start
/// in and whether this process can build that mode's tunnel.
pub fn on_launch(enabled: bool, has_server: bool, vpn_mode: bool, elevated: bool) -> OnLaunch {
    if !enabled {
        return OnLaunch::Skip("connect on launch is off");
    }
    if !has_server {
        return OnLaunch::Skip("no server is selected");
    }
    if vpn_mode && !elevated {
        return OnLaunch::Skip(crate::lang::tr(
            "VPN mode needs administrator rights, and this copy does not have them",
        ));
    }
    OnLaunch::Connect
}

/// Turn the switch on or off, and say what happened in one line. The caller
/// only has to log the line or show the sentence; the mechanism choice, the
/// commands and the read-back are all here.
pub fn set(enabled: bool, vpn_mode: bool, elevated: bool, exe: &str) -> Result<String, String> {
    if enabled {
        let p = plan(vpn_mode, elevated, exe);
        apply(&p)?;
        Ok(format!("Start with Windows: {}", note(vpn_mode, &p)))
    } else {
        clear()?;
        Ok(crate::lang::tr("Start with Windows is off, and its entry is gone.").to_string())
    }
}

/// What the window says when the switch could not be set or removed. The
/// switch itself is put back the way it was, so what it shows is the truth.
pub fn problem_sentence(was_enabling: bool) -> String {
    if was_enabling {
        "Windows would not accept the startup entry, so the switch was turned back off. The exact message is in the log.".to_string()
    } else {
        "The startup entry could not be removed, so the switch was put back on. The exact message is in the log.".to_string()
    }
}

/// The line the log gets for a launch-time check, when it had to put an entry
/// back. Nothing to say is the normal case and says nothing.
pub fn restored_line(had_to: bool) -> Option<&'static str> {
    had_to.then_some("Start with Windows was on but its entry was missing, so it was put back.")
}

/// Keep the entry the user asked for in place, on a thread, because asking
/// about a scheduled task costs a few hundred milliseconds and the window must
/// not wait for it.
#[cfg(windows)]
pub fn ensure_in_background(
    plan: Plan,
    logs: crate::Logs,
) {
    std::thread::spawn(move || match ensure(&plan) {
        Ok(had_to) => {
            if let Some(line) = restored_line(had_to) {
                crate::core_proc::push(&logs, line);
            }
        }
        Err(e) => crate::core_proc::push(
            &logs,
            format!("warning: start with Windows is on but could not be restored: {e}"),
        ),
    });
}

#[cfg(not(windows))]
pub fn ensure_in_background(_plan: Plan, _logs: crate::Logs) {}

/// The exe path this app is running from, as the entry would carry it.
pub fn this_exe() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// The line the log gets when the setting connects on launch.
pub fn connect_line() -> &'static str {
    "Connecting on launch, because the setting asks for it."
}

/// The line the log gets when it does not, with the reason it was given.
pub fn skip_line(why: &str) -> String {
    format!("warning: connect on launch skipped: {why}.")
}

// ---------------------------------------------------------------------------
// The Windows shell: run the steps above and read back what is registered.
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run(step: &Step) -> Result<(), String> {
        let out = std::process::Command::new(crate::sysbin::exe(step.program))
            .args(&step.args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("{} could not be started: {e}", step.program))?;
        if out.status.success() {
            return Ok(());
        }
        // the tool's own words, kept whole: they are what the log is for
        let mut text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if text.is_empty() {
            text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        }
        if text.is_empty() {
            text = format!("{} exited with {}", step.program, out.status);
        }
        Err(format!("{}: {text}", step.program))
    }

    fn has(program: &str, args: &[&str]) -> bool {
        std::process::Command::new(crate::sysbin::exe(program))
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// What is registered right now, if anything.
    pub fn registered() -> Option<Kind> {
        if has("reg", &["query", RUN_KEY, "/v", VALUE]) {
            return Some(Kind::RunKey);
        }
        if has("schtasks", &["/query", "/tn", TASK]) {
            return Some(Kind::Task);
        }
        None
    }

    pub fn apply(plan: &Plan) -> Result<(), String> {
        for step in install_steps(plan) {
            run(&step)?;
        }
        match registered() {
            Some(k) if k == plan.kind => Ok(()),
            Some(k) => Err(format!(
                "the entry that ended up registered is {k:?}, not {:?}",
                plan.kind
            )),
            None => Err("nothing is registered after setting it up".to_string()),
        }
    }

    pub fn clear() -> Result<(), String> {
        let mut last = String::new();
        for step in remove_steps() {
            if let Err(e) = run(&step) {
                last = e;
            }
        }
        match registered() {
            None => Ok(()),
            Some(k) => Err(if last.is_empty() {
                format!("{k:?} is still registered after removing it")
            } else {
                last
            }),
        }
    }

    /// Put the plan in place only if it is not already in place, so a normal
    /// launch costs one query and does not recreate a task every time.
    pub fn ensure(plan: &Plan) -> Result<bool, String> {
        if registered() == Some(plan.kind) {
            return Ok(false);
        }
        apply(plan)?;
        Ok(true)
    }
}

#[cfg(windows)]
pub use win::{apply, clear, ensure, registered};

#[cfg(not(windows))]
mod other {
    use super::*;

    pub fn registered() -> Option<Kind> {
        None
    }
    pub fn apply(_plan: &Plan) -> Result<(), String> {
        Ok(())
    }
    pub fn clear() -> Result<(), String> {
        Ok(())
    }
    pub fn ensure(_plan: &Plan) -> Result<bool, String> {
        Ok(false)
    }
}

#[cfg(not(windows))]
pub use other::{apply, clear, ensure, registered};

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\V2RayRust\V2RayRust.exe";

    #[test]
    fn an_elevated_vpn_copy_uses_a_task_and_an_unelevated_one_says_so() {
        let task = plan(true, true, EXE);
        assert_eq!(task.kind, Kind::Task);
        assert!(note(true, &task).contains("scheduled task"));
        assert!(!note(true, &task).contains("still ask"));

        let run = plan(true, false, EXE);
        assert_eq!(run.kind, Kind::RunKey);
        let n = note(true, &run);
        assert!(n.contains("Run key"), "{n}");
        // the manifest is asInvoker, so Windows will not prompt at sign-in: it
        // starts the app as the user and VPN mode refuses until he elevates
        assert!(n.contains("will not connect"), "an unelevated VPN start must say it cannot connect: {n}");
        assert!(n.contains("administrator button"), "{n}");
        assert!(!n.contains("scheduled task that runs"), "{n}");
    }

    #[test]
    fn proxy_mode_never_needs_the_task() {
        for elevated in [true, false] {
            let p = plan(false, elevated, EXE);
            assert_eq!(p.kind, Kind::RunKey);
            assert!(note(false, &p).contains("no administrator rights"));
        }
    }

    #[test]
    fn the_exe_path_is_quoted_so_a_space_does_not_split_it() {
        let p = plan(false, false, EXE);
        let steps = install_steps(&p);
        let add = steps.last().unwrap();
        assert_eq!(add.program, "reg");
        let d = add.args.iter().position(|a| a == "/d").expect("/d is there");
        assert_eq!(add.args[d + 1], format!("\"{EXE}\""));
        assert!(add.args[d + 1].starts_with('"') && add.args[d + 1].ends_with('"'));
    }

    #[test]
    fn only_one_mechanism_is_ever_registered() {
        let run = install_steps(&plan(false, false, EXE));
        assert_eq!(run[0].program, "schtasks", "the task goes first");
        assert!(run[0].args.contains(&"/delete".to_string()));
        let task = install_steps(&plan(true, true, EXE));
        assert_eq!(task[0].program, "reg", "the Run entry goes first");
        assert!(task[0].args.contains(&"delete".to_string()));
        // and the second step creates exactly one of them
        assert_eq!(task[1].program, "schtasks");
        assert!(task[1].args.contains(&"/rl".to_string()));
        assert!(task[1].args.contains(&"highest".to_string()));
        assert!(task[1].args.contains(&"onlogon".to_string()));
    }

    #[test]
    fn removal_takes_away_both() {
        let steps = remove_steps();
        assert_eq!(steps.len(), 2);
        assert!(steps.iter().any(|s| s.program == "reg"));
        assert!(steps.iter().any(|s| s.program == "schtasks"));
    }

    #[test]
    fn connect_on_launch_has_a_reason_for_every_refusal() {
        assert_eq!(on_launch(false, true, false, true), OnLaunch::Skip("connect on launch is off"));
        assert_eq!(on_launch(true, false, false, true), OnLaunch::Skip("no server is selected"));
        assert_eq!(
            on_launch(true, true, true, false),
            OnLaunch::Skip("VPN mode needs administrator rights, and this copy does not have them")
        );
        assert_eq!(on_launch(true, true, true, true), OnLaunch::Connect);
        assert_eq!(on_launch(true, true, false, false), OnLaunch::Connect);
    }

    /// The refusal reasons are shown to the user, so they must read as
    /// sentences and must not be empty.
    #[test]
    fn every_skip_reason_is_a_sentence() {
        for r in [
            on_launch(false, true, false, true),
            on_launch(true, false, false, true),
            on_launch(true, true, true, false),
        ] {
            match r {
                OnLaunch::Skip(why) => {
                    assert!(why.len() > 8, "{why}");
                    assert!(!why.ends_with('.'), "the log line adds the punctuation: {why}");
                }
                OnLaunch::Connect => panic!("expected a refusal"),
            }
        }
    }
}
