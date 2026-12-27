//! Reading the public address and the country that goes with it.
//!
//! Two answers, in this order: the address first, then the country asked about
//! that address. The order is the rule - a country asked for by a second "where
//! am I" question can be about a different machine than the number on screen,
//! and a guess beside an address is worse than a blank. Nothing here opens a
//! socket: the window does that and hands the body in, which is why every rule
//! below is a test that runs without a network.

/// The request that asks what country an address is in, by the address itself.
///
/// The number is read first and the country is asked about that number, so the
/// two cannot be about different machines: there is no second "where am I"
/// question whose answer could land beside the first one's address.
pub fn country_url(ip: &str) -> String {
    format!("https://ipwho.is/{ip}")
}

/// The country of the address that was asked about, or the reason there is none.
///
/// The answer has to echo the same address, because a name that comes back for a
/// different address is a name about a different machine. When the address read
/// already carried a country code, the name has to agree with it: a name is
/// never allowed to overrule the code the first answer gave.
pub fn country_for(ip: &str, expect_cc: &str, answer: &str) -> Result<(String, String), String> {
    let (said_ip, name, cc) = parse_ip_body(answer)
        .ok_or_else(|| "the answer was not a country".to_string())?;
    if said_ip != ip {
        return Err(format!("the answer was about {said_ip}"));
    }
    if name.is_empty() {
        return Err("the answer named no country".to_string());
    }
    if !expect_cc.is_empty() && !cc.eq_ignore_ascii_case(expect_cc) {
        return Err(format!("it said {cc} where the address read said {expect_cc}"));
    }
    Ok((name, cc))
}

/// Pull the address, country and country code out of the little JSON these
/// services answer with, without pulling a JSON parser into the binary.
/// A body that is nothing but an address, which is how the IPv4-only services
/// answer: no JSON, no country, and the address is the whole reply.
pub fn parse_ip_body(body: &str) -> Option<(String, String, String)> {
    let t = body.trim();
    let word = t.split_whitespace().next().unwrap_or("");
    if word.parse::<std::net::IpAddr>().is_ok() {
        return Some((word.to_string(), String::new(), String::new()));
    }
    parse_ip_json(body)
}

pub fn parse_ip_json(body: &str) -> Option<(String, String, String)> {
    let get = |key: &str| -> Option<String> {
        let k = format!("\"{key}\"");
        let i = body.find(&k)? + k.len();
        let rest = &body[i..];
        let c = rest.find(':')? + 1;
        let rest = rest[c..].trim_start();
        let rest = rest.strip_prefix('"')?;
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    };
    let ip = get("ip")?;
    if ip.is_empty() || (!ip.contains('.') && !ip.contains(':')) {
        return None;
    }
    // services disagree on the keys, and some put the two letter code in
    // "country" instead of a name
    let mut cc = get("cc")
        .or_else(|| get("country_code"))
        .unwrap_or_default();
    let mut country = get("country").unwrap_or_default();
    if cc.is_empty() && country.len() == 2 && country.chars().all(|c| c.is_ascii_uppercase()) {
        cc = country.clone();
        country.clear();
    }
    Some((ip, country, cc))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that is only an address is the whole answer of the IPv4-only
    /// services, and they are what the read falls back to when IPv6 is off:
    /// no endpoint it asks has an IPv6 address, so the answer cannot be one.
    #[test]
    pub(crate) fn a_bare_address_is_an_answer() {
        let (ip, country, cc) = parse_ip_body("  146.59.32.32\n").expect("parsed");
        assert_eq!(ip, "146.59.32.32");
        assert!(country.is_empty() && cc.is_empty());
        // and a v6 body is read as one, so the caller can see the family
        let (ip6, _, _) = parse_ip_body("2a05:d018:1234::1\n").expect("parsed");
        assert!(ip6.contains(':'));
        // JSON still goes through the JSON reader
        let (ip3, _, cc3) = parse_ip_body(r#"{"ip":"146.59.32.32","country":"PL"}"#).expect("parsed");
        assert_eq!(ip3, "146.59.32.32");
        assert_eq!(cc3, "PL");
        assert!(parse_ip_body("not an address").is_none());
    }

    /// The country is asked about the address that was read, so a name can
    /// never be about a different machine than the number on screen.
    #[test]
    pub(crate) fn the_country_is_asked_about_the_address_that_was_read() {
        assert_eq!(country_url("51.24.252.205"), "https://ipwho.is/51.24.252.205");
        // the answer echoes the address it is about, and the name comes out
        let (name, cc) = country_for(
            "51.24.252.205",
            "",
            r#"{"ip":"51.24.252.205","success":true,"country":"Ireland","country_code":"IE"}"#,
        )
        .expect("the country of that address");
        assert_eq!(name, "Ireland");
        assert_eq!(cc, "IE");
        // a name for another address is not an answer about this one
        let e = country_for(
            "51.24.252.205",
            "",
            r#"{"ip":"1.2.3.4","country":"Germany","country_code":"DE"}"#,
        )
        .unwrap_err();
        assert!(e.contains("1.2.3.4"), "{e}");
        // a name that disagrees with the code the address read gave is refused
        let e = country_for(
            "51.24.252.205",
            "IE",
            r#"{"ip":"51.24.252.205","country":"Germany","country_code":"DE"}"#,
        )
        .unwrap_err();
        assert!(e.contains("DE") && e.contains("IE"), "{e}");
        // nothing usable: no country, and a body that is not one
        assert!(country_for("51.24.252.205", "", r#"{"ip":"51.24.252.205"}"#).is_err());
        assert!(country_for("51.24.252.205", "", "not an address").is_err());
        // and a failure leaves no name behind, so the row shows the address alone
        assert!(country_for("51.24.252.205", "", "").is_err());
    }

    #[test]
    pub(crate) fn reads_the_public_address_answer() {
        // ipwho.is: full country name plus a code
        let (ip, country, cc) = parse_ip_json(
            r#"{"ip":"146.59.32.32","success":true,"country":"Germany","country_code":"DE"}"#,
        )
        .expect("parsed");
        assert_eq!(ip, "146.59.32.32");
        assert_eq!(country, "Germany");
        assert_eq!(cc, "DE");
        // api.country.is: the code sits in "country"
        let (ip2, c2, cc2) = parse_ip_json(r#"{"ip":"146.59.32.32","country":"DE"}"#).expect("parsed");
        assert_eq!(ip2, "146.59.32.32");
        assert!(c2.is_empty());
        assert_eq!(cc2, "DE");
        // ipify: address only
        let (ip3, c3, cc3) = parse_ip_json(r#"{"ip":"1.2.3.4"}"#).expect("parsed");
        assert_eq!(ip3, "1.2.3.4");
        assert!(c3.is_empty() && cc3.is_empty());
        // ipinfo.io: the code sits in "country", with a city and a region beside
        // it, and no country name at all
        let (ip4, c4, cc4) = parse_ip_json(
            r#"{"ip":"146.59.32.32","city":"Warsaw","region":"Mazovia","country":"PL"}"#,
        )
        .expect("parsed");
        assert_eq!(ip4, "146.59.32.32");
        assert!(c4.is_empty());
        assert_eq!(cc4, "PL");
        assert!(parse_ip_json(r#"{"error":"nope"}"#).is_none());
    }

}
