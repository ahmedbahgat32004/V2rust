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
        body.contains("v2rayrust::profiles::visible_flags("),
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

/// The line a byte offset falls on, so a gate that fails says where to look.
fn line_of(s: &str, at: usize) -> usize {
    s[..at].matches('\n').count() + 1
}

/// Adding from the list while a profile is on screen files into that profile.
/// Unfiled is for what arrives without him looking at it, and for the All view.
#[test]
fn a_server_added_while_a_profile_is_selected_lands_in_it() {
    let s = source("src/ui/subs.rs");
    let at = s
        .find("fn add_from_text(")
        .expect("add_from_text is gone from the add path");
    let end = s[at..]
        .find("\n    pub(crate) fn ")
        .map(|e| at + e)
        .unwrap_or(s.len());
    let body = &s[at..end];
    let stamp = body.find("v2rayrust::profiles::stamp_new(").unwrap_or_else(|| {
        panic!(
            "src/ui/subs.rs:{} - a server pasted from the list is added without a profile stamp, \
             so it lands in Unfiled instead of the profile on screen",
            line_of(&s, at)
        )
    });
    assert!(
        body[stamp..].contains("&self.st.profiles,")
            && body[stamp..].contains("self.st.list_profile.as_deref()"),
        "src/ui/subs.rs:{} - the add path does not pass the selected profile and the profiles \
         that exist, so a server can land in a group nothing shows",
        line_of(&s, at + stamp)
    );
    // a subscription refresh is the one path that arrives with no profile of
    // its own, and it must keep landing in Unfiled rather than inherit one
    let sp = source("src/subprofile.rs");
    let m = sp
        .find("pub fn merge_subscription(")
        .expect("merge_subscription is gone");
    let mbody = &sp[m..];
    assert!(
        mbody.contains("srv.added = crate::store::now_secs();"),
        "src/subprofile.rs:{} - a record from a subscription is added with no date, \
         so the date-added order cannot place it",
        line_of(&sp, m)
    );
    assert!(
        !mbody[..mbody.find("fn ").map(|e| e.max(1)).unwrap_or(0)].contains("profile = "),
        "src/subprofile.rs:{} - the subscription path sets a profile, but it is the path that \
         has none",
        line_of(&sp, m)
    );
}

/// A right-click inside the selection keeps it, so the menu acts on all of it;
/// a right-click on a row outside it selects that row first.
#[test]
fn a_right_click_keeps_a_selection_it_lands_in() {
    let h = source("src/ui/home.rs");
    let rc = h
        .find("if resp.secondary_clicked() && !locked {")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/home.rs - a server row has no right-click path, so the context menu \
                 falls through the click handler and clears the selection"
            )
        });
    let lc = h
        .find("if resp.clicked() && !locked")
        .expect("the row click handler is gone");
    assert!(
        rc < lc,
        "src/ui/home.rs:{} - the right-click is handled after the click, so a right-click \
         inside a selection clears it before the menu opens",
        line_of(&h, rc)
    );
    let body = &h[rc..lc];
    assert!(
        body.contains("if !self.ms_picked(idx)"),
        "src/ui/home.rs:{} - a right-click on a row inside the selection does not keep it",
        line_of(&h, rc)
    );
    assert!(
        body.contains("self.sel.click(&mut active, idx, false, false)"),
        "src/ui/home.rs:{} - a right-click outside the selection does not select that row",
        line_of(&h, rc)
    );
    assert!(
        body.contains("self.row_hit = true"),
        "src/ui/home.rs:{} - the right-click is not counted as a hit on the row",
        line_of(&h, rc)
    );
    // and the move takes the whole selection, not the row it was opened on
    let l = source("src/ui/list.rs");
    let m = l
        .find("pub(crate) fn move_server_to(")
        .expect("move_server_to is gone");
    let mbody = &l[m..(m + 900).min(l.len())];
    assert!(
        mbody.contains("v2rayrust::profiles::rows_for_menu(&self.sel.picked_rows(), idx)"),
        "src/ui/list.rs:{} - the move takes one row, so a right-click on a selection moves \
         one server instead of all of them",
        line_of(&l, m)
    );
    assert!(
        h.contains("Move {} servers to a profile"),
        "src/ui/home.rs - the menu does not say how many servers it is about to move"
    );
}

/// The date-added order is a button on the list bar, with a sentence that says
/// what it does, and the count of what is selected sits with the actions.
#[test]
fn the_date_added_order_is_on_the_bar_and_the_selection_is_counted() {
    // the bar draws in the library now, so the gate reads it where it is
    let l = source("src/page/home.rs");
    let at = l
        .find("(\"Date added\", SortBy::Added)")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/list.rs - the list bar has no date-added order, so a server he just \
                 added cannot be brought to the top"
            )
        });
    let bar = l
        .find("fn draw_list_bar(")
        .expect("the list bar is gone");
    assert!(
        bar < at,
        "src/page/home.rs:{} - the date-added order is not drawn by the list bar",
        line_of(&l, at)
    );
    assert!(
        l.contains("SortBy::Added => \"The server you added most recently first"),
        "src/ui/list.rs - the date-added button has no sentence saying what it does"
    );
    // the count of the selection is in the bar that carries the actions, not
    // floating over the list
    let h = source("src/ui/home.rs");
    let c = h
        .find("trf(\"{} selected\"")
        .expect("the selection count is gone from the list");
    let sel = h
        .find("let sel_n = self.sel.len();")
        .expect("the selection bar is gone");
    assert!(
        sel < c && c - sel < 2000,
        "src/ui/home.rs:{} - the selection count is not in the selection bar",
        line_of(&h, c)
    );
    assert!(
        h[sel..c].contains("ms_delete_list()"),
        "src/ui/home.rs:{} - the selection count is not drawn with the selection actions",
        line_of(&h, c)
    );
    assert!(
        h[sel..].contains("if sel_n >= 1"),
        "src/ui/home.rs:{} - the selection bar is not shown from the first pick",
        line_of(&h, sel)
    );
}

/// The list asks "is this row visible" about every row, so the answer is a flag
/// per row; the older function answers with a list of positions. Both are in
/// use, and this is what keeps them the same answer.
#[test]
fn the_flag_per_row_and_the_list_of_positions_agree() {
    let servers: Vec<v2rayrust::link::Server> = ["work", "home", "work", ""]
        .iter()
        .enumerate()
        .map(|(i, p)| v2rayrust::link::Server {
            name: format!("s{i}"),
            profile: p.to_string(),
            ..Default::default()
        })
        .collect();
    for selected in [None, Some("work"), Some("home"), Some("none")] {
        for connected in [None, Some(0), Some(1), Some(3)] {
            let list = v2rayrust::profiles::visible(&servers, selected, connected);
            let flags = v2rayrust::profiles::visible_flags(&servers, selected, connected);
            assert_eq!(flags.len(), servers.len(), "a flag per server");
            for (i, flag) in flags.iter().enumerate() {
                assert_eq!(
                    list.contains(&i),
                    *flag,
                    "row {i} disagrees for profile {selected:?} connected {connected:?}"
                );
            }
        }
    }
}
