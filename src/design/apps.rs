//! The Apps page's rows: the rules that exist, and the programs that are running
//! without one.
//!
//! The list used to be the sampler's snapshot and nothing else, and that snapshot
//! is traffic. A rule that works removes its program's traffic, so the row the
//! rule was made on disappeared the moment the rule took effect - and the only
//! control that could undo the rule went with it. The owner blocked a program,
//! reconnected, and could not get it back.
//!
//! A rule outlives the program it was made for. The list is the union: every rule
//! first, then every running program that has none. A rule whose program is gone
//! from disk is still a row, still shows its mode, and still takes a press that
//! puts it back to Proxy.

use crate::store::{SplitMode, SplitRule};
use crate::vpn::split_exe_for;

/// One row of the Apps page.
#[derive(Clone, Debug)]
pub struct AppRow {
    /// what the row is called: the program's name, or the rule's own file name
    pub name: String,
    /// the value a rule is keyed by, when this row can hold one
    pub exe: Option<String>,
    /// the real path, when the program is running and we could read it
    pub path: Option<String>,
    pub down: u64,
    pub up: u64,
    /// the rule that exists for this row, if any
    pub rule: Option<SplitMode>,
    /// is the program running now? A rule outlives this
    pub running: bool,
}

impl AppRow {
    /// The identity of the row on screen: the path when there is one, else the
    /// name. Used for the icon cache and for the control's own id.
    pub fn key(&self) -> String {
        self.path
            .clone()
            .unwrap_or_else(|| format!("name:{}", self.name))
    }
}

/// The rows: every rule, then every running program that has no rule.
///
/// `running` is the sampler's list: name, path, down, up.
pub fn rows(rules: &[SplitRule], running: &[(String, Option<String>, u64, u64)]) -> Vec<AppRow> {
    let mut out: Vec<AppRow> = Vec::with_capacity(rules.len() + running.len());
    let mut used = vec![false; running.len()];
    for r in rules {
        // the running program this rule belongs to, matched by the value the
        // rule holds - the file name - not by the display name
        let at = running.iter().position(|(name, path, _, _)| {
            split_exe_for(name, path.as_deref())
                .map(|e| e.eq_ignore_ascii_case(&r.exe))
                .unwrap_or(false)
        });
        match at {
            Some(i) => {
                used[i] = true;
                let (name, path, down, up) = &running[i];
                out.push(AppRow {
                    name: name.clone(),
                    exe: Some(r.exe.clone()),
                    path: path.clone(),
                    down: *down,
                    up: *up,
                    rule: Some(r.mode),
                    running: true,
                });
            }
            None => out.push(AppRow {
                // nothing to read a name from: the rule's own file name is the
                // only thing that identifies it, and it is what the user typed
                name: r.exe.clone(),
                exe: Some(r.exe.clone()),
                path: None,
                down: 0,
                up: 0,
                rule: Some(r.mode),
                running: false,
            }),
        }
    }
    for (i, (name, path, down, up)) in running.iter().enumerate() {
        if used[i] {
            continue;
        }
        out.push(AppRow {
            name: name.clone(),
            exe: split_exe_for(name, path.as_deref()),
            path: path.clone(),
            down: *down,
            up: *up,
            rule: None,
            running: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(exe: &str, mode: SplitMode) -> SplitRule {
        SplitRule {
            exe: exe.to_string(),
            mode,
        }
    }

    fn running(name: &str, path: &str, down: u64, up: u64) -> (String, Option<String>, u64, u64) {
        (name.to_string(), Some(path.to_string()), down, up)
    }

    /// The owner's report: he blocked a program, the block took effect, and the
    /// program left the list - so the control that could undo the rule was gone.
    #[test]
    fn a_blocked_program_that_is_not_running_still_has_a_row() {
        let rules = vec![rule("zapfast.exe", SplitMode::Block)];
        let rows = rows(&rules, &[]);
        assert_eq!(rows.len(), 1, "a rule with no traffic is still a row");
        let r = &rows[0];
        assert_eq!(r.exe.as_deref(), Some("zapfast.exe"), "and it can still hold a rule");
        assert_eq!(r.rule, Some(SplitMode::Block), "showing what it holds");
        assert!(!r.running);
        assert_eq!(r.name, "zapfast.exe", "the file name is the only name it has");
    }

    /// The same program running with its rule: one row, carrying both the rule
    /// and the traffic, not two.
    #[test]
    fn a_running_program_with_a_rule_is_one_row() {
        let rules = vec![rule("zapfast.exe", SplitMode::Block)];
        let run = vec![running(
            "ZapFast",
            r"C:\Users\ahmed\AppData\Local\Programs\ZapFast\zapfast.exe",
            1200,
            400,
        )];
        let rows = rows(&rules, &run);
        assert_eq!(rows.len(), 1, "one program is one row: {rows:?}");
        assert_eq!(rows[0].rule, Some(SplitMode::Block));
        assert!(rows[0].running);
        assert_eq!(rows[0].down, 1200);
        assert_eq!(rows[0].up, 400);
        assert!(rows[0].path.is_some(), "and it still shows where it is");
    }

    /// A program that is running with no rule is a row with no rule, which is
    /// what the page offers a control on.
    #[test]
    fn a_running_program_without_a_rule_is_still_a_row() {
        let run = vec![running("Chrome", r"C:\x\chrome.exe", 10, 20)];
        let rows = rows(&[], &run);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rule, None);
        assert_eq!(rows[0].exe.as_deref(), Some("chrome.exe"));
        assert!(rows[0].running);
    }

    /// The rules come first: they are the decisions the user made, and they are
    /// the ones he has to be able to find again.
    #[test]
    fn the_rules_come_before_the_programs() {
        let rules = vec![
            rule("a.exe", SplitMode::Direct),
            rule("b.exe", SplitMode::Block),
        ];
        let run = vec![running("Chrome", r"C:\x\chrome.exe", 1, 1)];
        let rows = rows(&rules, &run);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].exe.as_deref(), Some("a.exe"));
        assert_eq!(rows[1].exe.as_deref(), Some("b.exe"));
        assert_eq!(rows[2].exe.as_deref(), Some("chrome.exe"));
    }

    /// The rule is keyed by the file name, so the row has to match on that and
    /// not on the name the page shows. The path is cut for the screen; the value
    /// that is written is never the cut one.
    #[test]
    fn the_rule_matches_on_the_value_it_holds_not_the_display_name() {
        let rules = vec![rule("CHROME.EXE", SplitMode::Direct)];
        let run = vec![running("Chrome", r"C:\Program Files\Google\chrome.exe", 5, 5)];
        let rows = rows(&rules, &run);
        assert_eq!(rows.len(), 1, "one row, matched by file name and case-blind");
        assert!(rows[0].running);
        assert_eq!(rows[0].rule, Some(SplitMode::Direct));
    }
}
