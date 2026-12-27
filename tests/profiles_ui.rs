//! Profiles on the list he looks at every day.
//!
//! The model is tested in `v2rayrust::profiles`. These are the doors on the
//! wiring: the list has to filter by the selector, the connected row has to
//! survive the filter, the selector has to be above the list, a row has to carry
//! its own move, and the state file has to adopt a profile it does not know
//! rather than hide the servers in it.

use std::fs;
use std::path::Path;

fn source(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
}

#[test]
fn the_list_filters_by_the_selector_and_never_drops_the_connected_row() {
    let s = source("src/ui/list.rs");
    let at = s
        .find("pub(crate) fn list_order(")
        .expect("list_order is gone from the list page");
    let rest = &s[at..];
    let end = rest.find("pub(crate) fn draw_profile_bar(").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("v2rayrust::profiles::visible("),
        "the list does not filter by the selected profile"
    );
    assert!(
        body.contains("v2rayrust::profiles::is_outside("),
        "the list does not know when the connected row is outside the profile on screen"
    );
    assert!(
        body.contains("kept.retain("),
        "the profile filter is not applied to the rows"
    );
    // and the selection is part of what the order is cached against, or the
    // list would keep showing the previous profile until something else changed
    let f = s
        .find("fn list_fingerprint(&self) -> u64 {")
        .expect("the list's fingerprint is gone");
    let frest = &s[f..];
    let fend = frest.find("\n    }\n").expect("the fingerprint has no end");
    assert!(
        frest[..fend].contains("self.st.list_profile.hash(&mut h)"),
        "the selected profile is not in the list's fingerprint"
    );
}

#[test]
fn the_selector_sits_above_the_list_and_a_row_carries_its_own_move() {
    let h = source("src/ui/home.rs");
    let bar = h.find("self.draw_profile_bar(ui);").expect("the profile bar is not drawn");
    let list = h.find("self.draw_list_bar(ui);").expect("the list bar is gone");
    assert!(bar < list, "the profile selector is not above the list");
    assert!(
        h.contains("resp.context_menu(|ui|"),
        "a server row has no menu of its own, so there is no move to a profile from the row"
    );
    assert!(
        h.contains("self.move_server_to(idx, &to)"),
        "the row's menu does not move the server"
    );
    // the move goes through the model, not through the field
    let l = source("src/ui/list.rs");
    assert!(
        l.contains("v2rayrust::profiles::move_server("),
        "the move does not go through the checked model"
    );
}

#[test]
fn a_profile_the_file_mentions_is_adopted_rather_than_hiding_its_servers() {
    let s = source("src/store.rs");
    let at = s.find("crate::profiles::adopt_orphans(").expect("the load does not adopt profiles");
    let load = s.find("pub fn load(path: &Path) -> Self {").expect("load is gone");
    assert!(load < at, "profiles are adopted before the file is read");
    assert!(
        s.contains("st.list_profile = None;"),
        "a selected profile that no longer exists is not reset, so the list opens empty"
    );
}
