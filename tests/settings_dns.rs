//! One DNS setting, and the two things that stopped working around it.
//!
//! His three reports on the Settings page came to two rules: a DNS choice must
//! govern both lookups it names, and a control must never be drawn where it
//! cannot be seen or pressed. These guards are the doors on both.

use std::fs;
use std::path::Path;

fn source(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The server's own name is resolved by the same choice the tunnel uses. Every
/// site used to build its own `ServerDns` from the two fields, which is how a
/// page could say Cloudflare and resolve the name through 8.8.8.8.
#[test]
fn the_server_name_lookup_comes_from_the_one_dns_choice() {
    for f in [
        "src/session.rs",
        "src/ui/settings.rs",
        "src/vpn.rs",
        "src/ui/resolver.rs",
    ] {
        let s = source(f);
        for bad in [
            "ServerDns::new(&st.dns_primary",
            "ServerDns::new(&self.st.dns_primary",
            "ServerDns::new(&w.st.dns_primary",
        ] {
            assert!(
                !s.contains(bad),
                "{f} builds the server-name DNS from the fields by hand ({bad}): the resolver \
                 choice has to decide both lookups"
            );
        }
    }
    let d = source("src/dns.rs");
    assert!(
        d.contains("pub fn server_name_dns("),
        "the one decision is gone"
    );
}

/// The two fields exist only for Custom. With System, Google or Cloudflare the
/// page shows what is in force and nothing to type.
#[test]
fn the_two_fields_are_drawn_only_for_custom() {
    let s = source("src/ui/settings.rs");
    let custom_at = s
        .find("if active == 3 {")
        .expect("the custom branch is gone from the DNS section");
    let other_at = s
        .find("The server's own name is resolved with this choice too")
        .expect("the line that says what is in force is gone");
    assert!(custom_at < other_at, "the two branches are in the wrong order");
    let mut seen = 0;
    let mut at = 0;
    while let Some(i) = s[at..].find("settings::dns_field(") {
        let i = at + i;
        assert!(
            i > custom_at && i < other_at,
            "a DNS field is drawn outside the Custom branch: a choice with nothing to type shows \
             two boxes"
        );
        seen += 1;
        at = i + 1;
    }
    // the row has two shapes - side by side and stacked - and each draws both
    assert_eq!(seen, 4, "the custom branch does not draw both fields in both shapes");
    assert_eq!(s.matches("\"Primary DNS\"").count(), 2);
    assert_eq!(s.matches("\"Secondary DNS\"").count(), 2);
}

/// "Open folder" names explorer.exe where it is. It used to name it under
/// System32, where it does not exist, and the failed spawn was thrown away - so
/// the button did nothing at all, silently.
#[test]
fn the_open_folder_button_names_explorer_where_it_is() {
    // the page asks its host, and the window answers with the one path
    let page = source("src/page.rs");
    assert!(
        page.contains("host.open_data_folder();"),
        "the Log page does not ask its host to open the data folder"
    );
    let s = source("src/ui/log.rs");
    assert!(
        s.contains("App::open_data_folder(self);"),
        "the Log page does not open the data folder through the one path"
    );
    assert!(
        !page.contains("exe(\"explorer\")") && !s.contains("exe(\"explorer\")"),
        "the Log page names explorer.exe under System32 again"
    );
    let a = source("src/session.rs");
    assert!(
        a.contains("sysbin::root_exe(\"explorer\")"),
        "the data folder is not opened with the explorer that exists"
    );
    assert!(
        a.contains("self.notice = Some(line)"),
        "a folder that cannot be opened fails silently again"
    );
}

/// The address next to Home is drawn whenever there is one: the glyph always,
/// the words when the row has room. A narrow window used to drop it entirely.
#[test]
fn the_address_is_drawn_whenever_there_is_one() {
    let s = source("src/ui/mod.rs");
    let at = s
        .find("if let Some((ip, country, cc)) = self.pub_ip.clone() {")
        .expect("the address block is gone from the top bar");
    let rest = &s[at..];
    let end = rest.find("} else if self.state.phase == Phase::Connected").expect("no end");
    let block = &rest[..end];
    let glyph = block.find("NF_GLOBE").expect("the globe is gone");
    let words = block.find("if let Some(shown) = shown {").expect("the words are gone");
    assert!(
        glyph < words,
        "the address is only drawn when the words fit, so a narrow window shows nothing"
    );
    assert!(
        block.contains(".on_hover_text(tip.clone())"),
        "the glyph carries no address when the words do not fit"
    );
}

/// A description wraps instead of running off the edge.
///
/// The row painted its label and its description with `layout_no_wrap`, at a
/// fixed position, whatever width the row had. At his 4K and 200% the Kill
/// switch description was cut mid-word at the frame edge. Every row on the page
/// goes through `row()`, so the wrap is fixed once, there.
#[test]
fn a_description_wraps_instead_of_clipping() {
    // the row lives in the library now, so it can be drawn offscreen: the gate
    // reads it where it is rather than where it used to be
    let s = source("src/page/settings.rs");
    let at = s.find("pub fn row(").expect("row() is gone");
    let rest = &s[at..];
    let end = rest.find("pub fn dns_field(").expect("row() has no end");
    let body = &rest[..end];
    assert!(
        !body.contains("layout_no_wrap"),
        "a settings row paints its words without a wrap width again: at a narrow window they run \
         past the frame edge"
    );
    assert!(
        body.contains("layout::row_shape("),
        "the row does not ask whether its label fits beside its control"
    );
    assert!(
        body.contains("layout::words_width("),
        "the row does not give its words a width to wrap into"
    );
}

/// What the switch permits and what the dial asks are the same list.
///
/// The permits name every address the server's name can be asked through, and
/// the dial walks the same list: a named choice first, the machine's own after
/// it. If the two were built separately, a fallback could ask an address the
/// switch had not let out - a name that resolves into a blocked dial.
#[test]
fn the_permits_and_the_dial_read_one_list() {
    // the Windows runner checks out with CRLF, so a search that spans a line
    // ending has to be made against one shape of line ending
    let s = source("src/session.rs").replace("\r\n", "\n");
    let permits = s
        .find("fn arm_kill_switch_for(")
        .expect("the arming function is gone");
    let rest = &s[permits..];
    let end = rest.find("\n}\n").expect("no end");
    assert!(
        rest[..end].contains("v2rayrust::dns::name_lookups("),
        "the permits are built from something other than the list the dial walks"
    );
    assert!(
        s.contains("let lookups = v2rayrust::dns::name_lookups("),
        "the dial does not walk the list"
    );
    // and the fallback is a real step, not a comment
    assert!(
        s.contains("for fallback in lookups.iter().skip(1)"),
        "the dial retries the same resolver instead of falling back to this machine's"
    );
}

/// The line a byte offset falls on, so a gate that fails says where to look.
fn line_of(s: &str, at: usize) -> usize {
    s[..at].matches('\n').count() + 1
}

/// The country beside the exit address is asked about the address that was
/// read, not by a second "where am I" question, so the two cannot disagree.
#[test]
fn the_country_is_asked_about_the_address_that_was_read() {
    let s = source("src/ui/resolver.rs");
    let at = s
        .find("pub(crate) fn ip_fetch(")
        .expect("ip_fetch is gone from the resolver page");
    let end = s[at..]
        .find("\n    /// Start the per-app sampler")
        .map(|e| at + e)
        .unwrap_or(s.len());
    let body = &s[at..end];
    let read = body.find("let read = ask(").unwrap_or_else(|| {
        panic!(
            "src/ui/resolver.rs:{} - the address read is not one statement, so the order of the \
             two answers cannot be checked",
            line_of(&s, at)
        )
    });
    let country = body.find("country_url(&ip)").unwrap_or_else(|| {
        panic!(
            "src/ui/resolver.rs:{} - the country is not asked about the address that was read",
            line_of(&s, at)
        )
    });
    assert!(
        read < country,
        "src/ui/resolver.rs:{} - the country is asked for before the address is read, so the \
         name can be about a different machine than the number on screen",
        line_of(&s, at + country)
    );
    assert!(
        body.contains("(ip, String::new(), cc, Some(reason))"),
        "src/ui/resolver.rs:{} - a country that could not be read still leaves a name behind",
        line_of(&s, at)
    );
    // the address on screen stays the first read's: the country answer can fill
    // a missing code, never the number
    assert!(
        body.contains("Ok((name, cc2)) =>"),
        "src/ui/resolver.rs:{} - the country answer is not read as a name and a code",
        line_of(&s, at)
    );
    // and the failure is in the log, so a bundle says which of the two was missing
    let sess = source("src/session.rs");
    assert!(
        sess.contains("the country for {ip} could not be read - {reason}"),
        "src/session.rs - a country that could not be read is not in the log"
    );
    // the IPv6 rule from 1.241 still holds: with the switch off, every endpoint
    // the address can come from has no IPv6 address at all
    for host in ["https://api.ipify.org", "https://ipv4.icanhazip.com"] {
        let i = body.find(host).unwrap_or_else(|| {
            panic!(
                "src/ui/resolver.rs:{} - {host} is no longer one of the IPv4-only reads",
                line_of(&s, at)
            )
        });
        let before = &body[..i];
        let guard = before.rfind("if v4_only {").unwrap_or(0);
        assert!(
            i - guard < 200,
            "src/ui/resolver.rs:{} - {host} is asked without the IPv6-off guard, so the answer \
             can come back as an IPv6 on a build whose setting says off",
            line_of(&s, at + i)
        );
    }
}

/// The Home row says the country's name, falls to the code when the row cannot
/// fit the name, and never asks a second question for the name.
#[test]
fn the_home_line_says_the_country_name_then_the_code() {
    let s = source("src/ui/mod.rs");
    let at = s
        .find("let mut cands: Vec<String> = Vec::new();")
        .expect("the address line no longer builds candidates");
    let end = s[at..]
        .find("cands.push(ip.clone());")
        .map(|e| at + e + "cands.push(ip.clone());".len())
        .unwrap_or(s.len());
    let body = &s[at..end];
    let label = body
        .find("v2rayrust::ipread::country_label(&country, &cc)")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/mod.rs:{} - the row does not draw the country's name, so a reading \
                 with a code shows the code",
                line_of(&s, at)
            )
        });
    let code = body.find("to_ascii_uppercase()").unwrap_or_else(|| {
        panic!(
            "src/ui/mod.rs:{} - the row has no code to fall back to when the name does not fit",
            line_of(&s, at)
        )
    });
    assert!(
        label < code,
        "src/ui/mod.rs:{} - the code is offered before the name, so the row shows DE where it \
         could show Germany",
        line_of(&s, at + code)
    );
    // the address is the last thing offered: a row too narrow for either word
    // still shows where the traffic leaves
    assert!(
        body.contains("cands.push(ip.clone());"),
        "src/ui/mod.rs:{} - the address is not the last candidate",
        line_of(&s, at)
    );
    // a reading that carried only a code gets its name from the table this
    // build already has, not from a second request
    let sess = source("src/session.rs");
    assert!(
        sess.contains("v2rayrust::ipread::country_name(&cc)"),
        "src/session.rs - a reading with a code and no name is stored with no name"
    );
    let ipread = source("src/ipread.rs");
    for call in ["fetch_text", "fetch_text_direct", "fetch_text_via"] {
        assert!(
            !ipread.contains(call),
            "src/ipread.rs - the name is fetched ({call}) instead of read from the table"
        );
    }
}

/// The card's sentence and the Home row say the country from the one reading,
/// in the same order: the name, then the code, then nothing but the address.
#[test]
fn the_card_and_the_home_row_say_the_country_from_the_one_reading() {
    let card = source("src/ui/card.rs");
    assert!(
        card.contains("Some((ip, country, cc)) => ("),
        "src/ui/card.rs - the card does not take the country's name from the reading"
    );
    assert!(
        card.contains("exit_country,"),
        "src/ui/card.rs - the name is read and then dropped instead of reaching the sentence"
    );
    let st = source("src/design/state.rs");
    let at = st
        .find("let exit = match (&f.exit_ip, &f.exit_country, &f.exit_cc)")
        .unwrap_or_else(|| {
            panic!(
                "src/design/state.rs - the exit sentence does not consider the country's name, \
                 so the card says a code where the Home row says a country"
            )
        });
    let body = &st[at..(at + 500).min(st.len())];
    let name = body.find("(name)").unwrap_or_else(|| {
        panic!(
            "src/design/state.rs:{} - the sentence never uses the country's name",
            line_of(&st, at)
        )
    });
    let code = body.find("(cc)").unwrap_or_else(|| {
        panic!(
            "src/design/state.rs:{} - the sentence has no code to fall back to",
            line_of(&st, at)
        )
    });
    assert!(
        name < code,
        "src/design/state.rs:{} - the code is used before the name, so the card says DE where \
         the Home row says Germany",
        line_of(&st, at)
    );
}
