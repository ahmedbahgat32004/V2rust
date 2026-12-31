//! Server profiles: a named group of servers, one per server.
//!
//! The list he looks at every day, split into the groups he actually keeps:
//! work, home, the ones for a country he travels to. One server belongs to one
//! profile, and `Unfiled` is where every server that was already in his file
//! lands without him touching anything - the empty name.
//!
//! What is here is the model and the rules, without a window: adding, renaming,
//! deleting, moving, and which rows a selected profile shows. The drawing and
//! the state file are elsewhere; every rule below is a test.

/// The profile a server is in when it is in none. Stored as the empty name so
/// every file written before profiles existed opens with every server already
/// filed here, and no migration step can lose one.
pub const UNFILED: &str = "";

/// What the row and the selector call it.
pub fn unfiled_label() -> &'static str {
    "Unfiled"
}

/// The label a stored profile name is drawn under.
pub fn label(name: &str) -> &str {
    if name == UNFILED {
        unfiled_label()
    } else {
        name
    }
}

/// Whether `name` may be a profile: not blank, not the reserved word the
/// selector uses for "everything", and not the empty name.
pub fn check_name(profiles: &[String], name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("A profile needs a name.".to_string());
    }
    if n.eq_ignore_ascii_case("all") {
        return Err("\"All\" is the selector's own word: it means every profile.".to_string());
    }
    if n.eq_ignore_ascii_case(unfiled_label()) {
        return Err("\"Unfiled\" is the name of the profile that holds everything not filed.".to_string());
    }
    if profiles.iter().any(|p| p.eq_ignore_ascii_case(n)) {
        return Err(format!("There is already a profile called {n}."));
    }
    Ok(n.to_string())
}

/// Add a profile, keeping the order they were made in.
pub fn add(profiles: &mut Vec<String>, name: &str) -> Result<String, String> {
    let n = check_name(profiles, name)?;
    profiles.push(n.clone());
    Ok(n)
}

/// Rename a profile, and every server in it.
///
/// A rename never moves a server out: the name changes in the list and in every
/// record that carried the old one, in one step, so there is no moment where a
/// server points at a profile that does not exist.
pub fn rename(
    profiles: &mut [String],
    servers: &mut [crate::link::Server],
    from: &str,
    to: &str,
) -> Result<(), String> {
    if from == UNFILED {
        return Err("Unfiled is not a profile: it is where everything else goes.".to_string());
    }
    let at = profiles
        .iter()
        .position(|p| p == from)
        .ok_or_else(|| format!("There is no profile called {from}."))?;
    if from == to.trim() {
        return Ok(());
    }
    // the new name is checked against the others, not against the one being
    // renamed: renaming a profile to itself is not a duplicate
    let others: Vec<String> = profiles
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != at)
        .map(|(_, p)| p.clone())
        .collect();
    let n = check_name(&others, to)?;
    profiles[at] = n.clone();
    for s in servers.iter_mut() {
        if s.profile == from {
            s.profile = n.clone();
        }
    }
    Ok(())
}

/// Delete a profile. Its servers move to Unfiled; nothing he added is lost.
pub fn delete(
    profiles: &mut Vec<String>,
    servers: &mut [crate::link::Server],
    name: &str,
) -> usize {
    profiles.retain(|p| p != name);
    let mut moved = 0;
    for s in servers.iter_mut() {
        if s.profile == name {
            s.profile = UNFILED.to_string();
            moved += 1;
        }
    }
    moved
}

/// Put one server in a profile. `to` must be a profile that exists, or Unfiled.
pub fn move_server(
    profiles: &[String],
    servers: &mut [crate::link::Server],
    idx: usize,
    to: &str,
) -> Result<(), String> {
    if to != UNFILED && !profiles.iter().any(|p| p == to) {
        return Err(format!("There is no profile called {to}."));
    }
    let s = servers
        .get_mut(idx)
        .ok_or_else(|| "That row is no longer in the list.".to_string())?;
    s.profile = to.to_string();
    Ok(())
}

/// A name a server carries that no profile owns. Adding it back to the list is
/// what keeps a hand-edited file, or a file from a build with more profiles,
/// from hiding a server: a row is never invisible because its group is missing.
pub fn adopt_orphans(profiles: &mut Vec<String>, servers: &[crate::link::Server]) {
    for s in servers {
        if s.profile != UNFILED && !profiles.contains(&s.profile) {
            profiles.push(s.profile.clone());
        }
    }
}

/// The profile a server added from the list belongs to: the one on screen, and
/// Unfiled when the list is showing All.
///
/// Unfiled is for what arrives without him looking at it - a subscription
/// refresh - not for what he just pasted while standing in a group.
pub fn for_new(profiles: &[String], selected: Option<&str>) -> String {
    match selected {
        Some(n) if !n.trim().is_empty() && profiles.iter().any(|p| p == n) => n.to_string(),
        _ => UNFILED.to_string(),
    }
}

/// Stamp a batch that is being added: the profile it belongs to and the moment
/// it arrived, which is what the date-added order sorts on.
pub fn stamp_new(
    servers: &mut [crate::link::Server],
    profiles: &[String],
    selected: Option<&str>,
    now: u64,
) {
    let profile = for_new(profiles, selected);
    for s in servers.iter_mut() {
        s.added = now;
        if s.profile.trim().is_empty() {
            s.profile = profile.clone();
        }
    }
}

/// The rows a menu action on `clicked` applies to: the whole selection when the
/// clicked row is inside it, and that row alone when it is not.
pub fn rows_for_menu(picked: &[usize], clicked: usize) -> Vec<usize> {
    if picked.contains(&clicked) && !picked.is_empty() {
        picked.to_vec()
    } else {
        vec![clicked]
    }
}

/// The rows a selected profile shows: `None` is All.
///
/// The server carrying his traffic is always in the answer, even when it is
/// outside the profile he picked. A row that disappears while it is the one
/// connected is how a list stops being trusted, so the caller draws it at the
/// top with a line saying where it is.
pub fn visible(
    servers: &[crate::link::Server],
    selected: Option<&str>,
    connected: Option<usize>,
) -> Vec<usize> {
    let Some(want) = selected else {
        return (0..servers.len()).collect();
    };
    let mut out: Vec<usize> = servers
        .iter()
        .enumerate()
        .filter(|(_, s)| s.profile == want)
        .map(|(i, _)| i)
        .collect();
    if let Some(c) = connected {
        if c < servers.len() && servers[c].profile != want {
            out.insert(0, c);
        }
    }
    out
}

/// The same answer as a flag per server, for the caller that asks about every
/// row: `visible` returns a list, and asking "is row 1,900 in this list" of it
/// is a scan of the list for each row, which is the square of the servers on
/// every rebuild. The two are held to the same answer by a test.
pub fn visible_flags(
    servers: &[crate::link::Server],
    selected: Option<&str>,
    connected: Option<usize>,
) -> Vec<bool> {
    match selected {
        None => vec![true; servers.len()],
        Some(want) => {
            let mut out: Vec<bool> = servers.iter().map(|s| s.profile == want).collect();
            // the row carrying his traffic is never dropped, whichever profile
            // it is in: a row that vanishes while it is the connected one is
            // how a list stops being trusted
            if let Some(c) = connected {
                if c < out.len() {
                    out[c] = true;
                }
            }
            out
        }
    }
}

/// Whether the row at `idx` is outside the selected profile and is only on
/// screen because it is connected.
pub fn is_outside(
    servers: &[crate::link::Server],
    selected: Option<&str>,
    connected: Option<usize>,
    idx: usize,
) -> bool {
    let Some(want) = selected else {
        return false;
    };
    servers
        .get(idx)
        .map(|s| s.profile != want && Some(idx) == connected)
        .unwrap_or(false)
}

/// How many servers each profile holds, for the selector's own labels.
pub fn counts(servers: &[crate::link::Server], profiles: &[String]) -> Vec<usize> {
    let mut out: Vec<usize> = profiles
        .iter()
        .map(|p| servers.iter().filter(|s| &s.profile == p).count())
        .collect();
    out.push(servers.iter().filter(|s| s.profile == UNFILED).count());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Server;

    fn srv(name: &str, profile: &str) -> Server {
        Server {
            name: name.to_string(),
            profile: profile.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn every_server_in_an_old_file_lands_in_unfiled() {
        // the shape of a file written before profiles: no field at all
        let old = r#"{"servers":[{"name":"a"},{"name":"b"}],"selected":0}"#;
        let st: crate::store::AppState = serde_json::from_str(old).expect("an old file opens");
        assert_eq!(st.servers.len(), 2, "an old file lost a server");
        assert!(st.servers.iter().all(|s| s.profile == UNFILED));
        assert!(st.profiles.is_empty());
        // and nothing is hidden: with no profile selected the list is everything
        assert_eq!(visible(&st.servers, None, None).len(), 2);
    }

    #[test]
    fn a_file_with_profiles_does_not_lose_its_servers_in_an_older_build() {
        // what an older build's Server knows: it ignores what it does not know
        #[derive(serde::Deserialize)]
        struct Old {
            #[serde(default)]
            name: String,
        }
        let new = r#"{"servers":[{"name":"a","profile":"Work"},{"name":"b","profile":""}],
                      "profiles":["Work"],"list_profile":"Work"}"#;
        let st: crate::store::AppState = serde_json::from_str(new).expect("a new file opens");
        assert_eq!(st.servers.len(), 2);
        let old: serde_json::Value = serde_json::from_str(new).unwrap();
        let olds: Vec<Old> = serde_json::from_value(old["servers"].clone()).expect("old build reads it");
        assert_eq!(olds.len(), 2, "an older build lost a server");
        assert_eq!(olds[0].name, "a");
    }

    #[test]
    fn a_profile_name_is_checked_before_it_is_used() {
        let mut ps: Vec<String> = Vec::new();
        assert!(check_name(&ps, "").is_err());
        assert!(check_name(&ps, "   ").is_err());
        assert!(check_name(&ps, "all").is_err());
        assert!(check_name(&ps, "UNFILED").is_err());
        assert_eq!(add(&mut ps, "  Work  ").unwrap(), "Work");
        assert!(check_name(&ps, "work").is_err(), "names are not case-doubled");
        assert_eq!(ps, vec!["Work".to_string()]);
    }

    #[test]
    fn a_rename_moves_the_servers_with_the_name() {
        let mut ps = vec!["Work".to_string(), "Home".to_string()];
        let mut ss = vec![srv("a", "Work"), srv("b", "Home"), srv("c", "")];
        rename(&mut ps, &mut ss, "Work", "Office").expect("rename");
        assert_eq!(ps, vec!["Office".to_string(), "Home".to_string()]);
        assert_eq!(ss[0].profile, "Office");
        assert_eq!(ss[1].profile, "Home");
        assert_eq!(ss[2].profile, "");
        // to a name that is taken is refused, and nothing moves
        assert!(rename(&mut ps, &mut ss, "Office", "Home").is_err());
        assert_eq!(ss[0].profile, "Office");
        // and Unfiled cannot be renamed: it is the floor, not a profile
        assert!(rename(&mut ps, &mut ss, UNFILED, "Elsewhere").is_err());
    }

    #[test]
    fn deleting_a_profile_moves_its_servers_and_deletes_none() {
        let mut ps = vec!["Work".to_string(), "Home".to_string()];
        let mut ss = vec![srv("a", "Work"), srv("b", "Work"), srv("c", "Home")];
        let moved = delete(&mut ps, &mut ss, "Work");
        assert_eq!(moved, 2);
        assert_eq!(ps, vec!["Home".to_string()]);
        assert_eq!(ss.len(), 3, "a delete lost a server");
        assert_eq!(ss[0].profile, UNFILED);
        assert_eq!(ss[1].profile, UNFILED);
        assert_eq!(ss[2].profile, "Home");
    }

    #[test]
    fn the_connected_server_is_never_hidden_by_the_selector() {
        let ss = vec![srv("a", "Work"), srv("b", "Home"), srv("c", "Work")];
        // All: everything, in order
        assert_eq!(visible(&ss, None, Some(1)), vec![0, 1, 2]);
        // Work, with the connected one outside it: it comes first, and it is
        // marked as outside so the page can say where it is
        assert_eq!(visible(&ss, Some("Work"), Some(1)), vec![1, 0, 2]);
        assert!(is_outside(&ss, Some("Work"), Some(1), 1));
        assert!(!is_outside(&ss, Some("Work"), Some(1), 0));
        // the connected one inside the profile is not repeated
        assert_eq!(visible(&ss, Some("Work"), Some(0)), vec![0, 2]);
        // and a profile with nothing in it shows only the connected row
        assert_eq!(visible(&ss, Some("Nowhere"), Some(2)), vec![2]);
        assert!(visible(&ss, Some("Nowhere"), None).is_empty());
    }

    #[test]
    fn a_server_whose_profile_is_missing_is_adopted_rather_than_hidden() {
        // a hand-edited file, or one from a build with more profiles
        let mut ps = vec!["Work".to_string()];
        let ss = vec![srv("a", "Work"), srv("b", "Travel")];
        adopt_orphans(&mut ps, &ss);
        assert_eq!(ps, vec!["Work".to_string(), "Travel".to_string()]);
        assert_eq!(visible(&ss, Some("Travel"), None), vec![1]);
        // Unfiled is not a profile, so it is never added
        let mut ps2: Vec<String> = Vec::new();
        adopt_orphans(&mut ps2, &[srv("a", "")]);
        assert!(ps2.is_empty());
    }

    #[test]
    fn a_move_is_refused_to_a_profile_that_does_not_exist() {
        let ps = vec!["Work".to_string()];
        let mut ss = vec![srv("a", "")];
        assert!(move_server(&ps, &mut ss, 0, "Nope").is_err());
        assert_eq!(ss[0].profile, "");
        move_server(&ps, &mut ss, 0, "Work").expect("move");
        assert_eq!(ss[0].profile, "Work");
        move_server(&ps, &mut ss, 0, UNFILED).expect("back to Unfiled");
        assert_eq!(ss[0].profile, "");
        assert!(move_server(&ps, &mut ss, 9, "Work").is_err());
    }

    #[test]
    fn the_counts_are_one_per_profile_and_one_for_unfiled() {
        let ps = vec!["Work".to_string(), "Home".to_string()];
        let ss = vec![srv("a", "Work"), srv("b", "Home"), srv("c", ""), srv("d", "Work")];
        assert_eq!(counts(&ss, &ps), vec![2, 1, 1]);
    }

    #[test]
    fn a_server_added_in_a_profile_lands_in_it_and_an_old_one_lands_in_unfiled() {
        let known: Vec<String> = vec!["Work".into(), "Home".into()];
        let mut ss = vec![srv("a", ""), srv("b", "")];
        stamp_new(&mut ss, &known, Some("Work"), 1_700_000_000);
        assert!(ss.iter().all(|s| s.profile == "Work"));
        assert!(ss.iter().all(|s| s.added == 1_700_000_000));
        // the All view files what he adds in Unfiled, which is the empty name
        let mut more = vec![srv("c", "")];
        stamp_new(&mut more, &known, None, 1_700_000_100);
        assert_eq!(more[0].profile, UNFILED);
        assert_eq!(for_new(&known, None), UNFILED);
        assert_eq!(for_new(&known, Some("Home")), "Home");
        // a name the file does not have is not a profile: Unfiled, not a group
        // nothing on the bar can show
        assert_eq!(for_new(&known, Some("Gone")), UNFILED);
        assert_eq!(for_new(&known, Some("  ")), UNFILED);
        // and a record that already carries a profile keeps it
        let mut kept = vec![srv("d", "Home")];
        stamp_new(&mut kept, &known, Some("Work"), 1);
        assert_eq!(kept[0].profile, "Home");
    }

    #[test]
    fn a_menu_action_takes_the_selection_or_the_one_row_it_was_opened_on() {
        // right-click inside a selection: the whole selection moves
        assert_eq!(rows_for_menu(&[2, 5, 7], 5), vec![2, 5, 7]);
        // right-click outside it: only that row
        assert_eq!(rows_for_menu(&[2, 5], 9), vec![9]);
        // nothing picked at all
        assert_eq!(rows_for_menu(&[], 3), vec![3]);
    }
}
