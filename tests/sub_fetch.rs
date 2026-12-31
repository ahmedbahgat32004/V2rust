//! How a subscription answer is judged before it is believed.
//!
//! Two failures cost the most and leave nothing on screen: a panel that answers
//! by the client that asked, and an address that answers a web page with 200.
//! Neither is visible as an error today, and both look like "nothing changed".

use v2rayrust::sub;

/// A panel that knows one client name answers one server to the other. Three
/// is the line: at or above it the answer is an answer.
#[test]
fn a_thin_answer_is_asked_again_and_a_rich_one_is_not() {
    assert!(sub::want_a_second_try(0), "nothing is thin enough to ask again");
    assert!(sub::want_a_second_try(1), "one server is a panel that did not answer");
    assert!(sub::want_a_second_try(2), "two servers is still thin");
    assert!(
        !sub::want_a_second_try(sub::ENOUGH_SERVERS),
        "three usable servers is an answer, and a second request for it is a wasted one"
    );
    assert!(!sub::want_a_second_try(2680), "and a full list is never asked again");
}

/// The second answer replaces the first only when it brings more. A tie keeps
/// the first, so the list does not change on an answer that says the same thing.
#[test]
fn the_richer_answer_wins_and_a_tie_keeps_the_first() {
    assert!(sub::keep_the_richer(1, 40), "the richer answer replaces a thin one");
    assert!(!sub::keep_the_richer(40, 40), "a tie keeps the first");
    assert!(!sub::keep_the_richer(40, 3), "and a thinner second answer never wins");
    assert!(!sub::keep_the_richer(0, 0), "two empty answers are still the first");
}

/// The client names are names: a panel matches on the name, and a version
/// number invented here would be one this app cannot stand behind.
#[test]
fn the_client_names_are_known_names_and_the_first_is_the_one_asked_as() {
    assert_eq!(sub::AGENTS[0], "v2rayN", "the first ask is a name panels know");
    assert_eq!(sub::AGENTS[1], "clash", "the second is a different name, not a variant");
    assert_ne!(sub::AGENTS[0], sub::AGENTS[1]);
    for a in sub::AGENTS {
        assert!(!a.contains('/'), "a version was invented: {a}");
    }
}

/// A page is not a subscription, and saying so is the difference between
/// "0 added" and an address that is wrong.
#[test]
fn a_web_page_is_named_instead_of_parsed_as_an_empty_subscription() {
    for page in [
        "<!DOCTYPE html><html><body>Sign in</body></html>",
        "  <html lang=\"en\"><head><title>404</title></head></html>",
        "<body><h1>Blocked by your provider</h1></body>",
    ] {
        assert!(sub::looks_like_a_web_page(page), "not seen as a page: {page}");
        let e = sub::decode_subscription_report(page).unwrap_err();
        assert!(e.contains("web page"), "the page was not named: {e}");
        assert!(
            e.contains("subscription"),
            "the sentence does not say what it is instead: {e}"
        );
    }
}

/// The case that would bite him: a panel that wraps a real subscription in a
/// page. The check only fires when the body holds no link at all, so a list of
/// links under a doctype is still a list of links.
#[test]
fn a_subscription_wrapped_in_a_page_is_still_read() {
    let link = "vless://11111111-2222-3333-4444-555555555555@a.example:443#Tokyo";
    // the shape a panel actually sends: markup, then the links one per line
    let wrapped =
        format!("<!DOCTYPE html><html><body><pre>\n{link}\n{link}2\n</pre></body></html>");
    assert!(sub::looks_like_a_web_page(&wrapped), "the wrapper is a page on its own");
    let (list, _) = sub::decode_subscription_report(&wrapped)
        .expect("a page that carries a subscription is a subscription");
    assert_eq!(list.len(), 2, "the links under the doctype were not read");
}

/// An XML body that is not a subscription says so in its own words, and not as
/// a byte the base64 decoder did not like.
#[test]
fn an_xml_body_that_is_not_a_subscription_is_named_as_such() {
    let e = sub::decode_subscription_report("<?xml version=\"1.0\"?><error>no</error>").unwrap_err();
    assert!(e.contains("did not contain any servers"), "{e}");
    assert!(!e.contains("base64"), "a byte offset is not a cause: {e}");
    assert!(!e.contains("web page"), "an XML error is not a web page: {e}");
}

/// And a real answer is never accused of being a page: the check reads the head
/// of the body, so a subscription that mentions HTML further down is a
/// subscription.
#[test]
fn a_subscription_that_mentions_html_is_still_a_subscription() {
    let link = "vless://11111111-2222-3333-4444-555555555555@a.example:443#Tokyo";
    let body = format!("{link}\n{link}2");
    assert!(!sub::looks_like_a_web_page(&body));
    let (list, _) = sub::decode_subscription_report(&body).expect("two links are two servers");
    assert_eq!(list.len(), 2, "the links were not read: {}", list.len());

    // and a body that merely contains the word html, in a fragment
    let with_word = format!("{link}#html");
    assert!(!sub::looks_like_a_web_page(&with_word), "a fragment is not a page");
    assert!(sub::decode_subscription_report(&with_word).is_ok());
}

/// The build, not the core. Hysteria and TUIC are in the core this app ships;
/// the QUIC part is what this build leaves out, and the sentence has to say so
/// or it sends the user looking for a different core that does not exist.
#[test]
fn a_hysteria_link_blames_the_build_and_names_what_it_would_cost() {
    for link in [
        "hysteria2://pass@a.example:443#Tokyo",
        "hy2://pass@a.example:443#Tokyo",
        "tuic://uuid:pass@a.example:443#Tokyo",
    ] {
        let e = v2rayrust::link::parse_link(link).unwrap_err();
        assert!(e.contains("QUIC"), "the missing part is not named: {e}");
        assert!(e.contains("build"), "the build is not blamed: {e}");
        assert!(
            e.contains("5.3 MB") && e.contains("2.5 MB"),
            "the cost of adding it is not in the sentence: {e}"
        );
        assert!(
            !e.contains("different core"),
            "the old sentence, which points at the wrong thing: {e}"
        );
    }
}
