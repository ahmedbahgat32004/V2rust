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
/// The name of a country from its two-letter code, when the answer carried only
/// a code. A code that is not here is not guessed at: the row shows the code
/// itself, which is right, rather than a name that might be wrong.
pub fn country_name(cc: &str) -> Option<&'static str> {
    let up = cc.trim().to_ascii_uppercase();
    TABLE_NAMES
        .iter()
        .find(|(c, _)| *c == up)
        .map(|(_, n)| *n)
}

/// The country as the row draws it: the name, and the code when the answer
/// carried only a code this build has no name for. A row with room for neither
/// shows nothing rather than a name about a different place.
pub fn country_label(name: &str, cc: &str) -> Option<String> {
    let name = if name.trim().is_empty() {
        country_name(cc).unwrap_or("").to_string()
    } else {
        name.trim().to_string()
    };
    if !name.is_empty() {
        return Some(name);
    }
    if !cc.trim().is_empty() {
        return Some(cc.trim().to_ascii_uppercase());
    }
    None
}

/// The codes with a name here. Kept sorted by code, so a lookup is a scan of a
/// list that reads in one order and a duplicate cannot hide.
const TABLE_NAMES: &[(&str, &str)] = &[
    ("AD", "Andorra"),
    ("AE", "United Arab Emirates"),
    ("AF", "Afghanistan"),
    ("AG", "Antigua and Barbuda"),
    ("AL", "Albania"),
    ("AM", "Armenia"),
    ("AO", "Angola"),
    ("AR", "Argentina"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("AZ", "Azerbaijan"),
    ("BA", "Bosnia and Herzegovina"),
    ("BB", "Barbados"),
    ("BD", "Bangladesh"),
    ("BE", "Belgium"),
    ("BF", "Burkina Faso"),
    ("BG", "Bulgaria"),
    ("BH", "Bahrain"),
    ("BJ", "Benin"),
    ("BN", "Brunei"),
    ("BO", "Bolivia"),
    ("BR", "Brazil"),
    ("BS", "Bahamas"),
    ("BW", "Botswana"),
    ("BY", "Belarus"),
    ("BZ", "Belize"),
    ("CA", "Canada"),
    ("CD", "DR Congo"),
    ("CG", "Congo"),
    ("CH", "Switzerland"),
    ("CI", "Côte d'Ivoire"),
    ("CL", "Chile"),
    ("CM", "Cameroon"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CR", "Costa Rica"),
    ("CU", "Cuba"),
    ("CV", "Cabo Verde"),
    ("CY", "Cyprus"),
    ("CZ", "Czechia"),
    ("DE", "Germany"),
    ("DJ", "Djibouti"),
    ("DK", "Denmark"),
    ("DO", "Dominican Republic"),
    ("DZ", "Algeria"),
    ("EC", "Ecuador"),
    ("EE", "Estonia"),
    ("EG", "Egypt"),
    ("ER", "Eritrea"),
    ("ES", "Spain"),
    ("ET", "Ethiopia"),
    ("FI", "Finland"),
    ("FJ", "Fiji"),
    ("FR", "France"),
    ("GA", "Gabon"),
    ("GB", "United Kingdom"),
    ("GE", "Georgia"),
    ("GH", "Ghana"),
    ("GM", "Gambia"),
    ("GN", "Guinea"),
    ("GR", "Greece"),
    ("GT", "Guatemala"),
    ("GU", "Guam"),
    ("HK", "Hong Kong"),
    ("HN", "Honduras"),
    ("HR", "Croatia"),
    ("HT", "Haiti"),
    ("HU", "Hungary"),
    ("ID", "Indonesia"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IN", "India"),
    ("IQ", "Iraq"),
    ("IR", "Iran"),
    ("IS", "Iceland"),
    ("IT", "Italy"),
    ("JM", "Jamaica"),
    ("JO", "Jordan"),
    ("JP", "Japan"),
    ("KE", "Kenya"),
    ("KG", "Kyrgyzstan"),
    ("KH", "Cambodia"),
    ("KR", "South Korea"),
    ("KW", "Kuwait"),
    ("KZ", "Kazakhstan"),
    ("LA", "Laos"),
    ("LB", "Lebanon"),
    ("LK", "Sri Lanka"),
    ("LR", "Liberia"),
    ("LS", "Lesotho"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("LV", "Latvia"),
    ("LY", "Libya"),
    ("MA", "Morocco"),
    ("MC", "Monaco"),
    ("MD", "Moldova"),
    ("ME", "Montenegro"),
    ("MG", "Madagascar"),
    ("MK", "North Macedonia"),
    ("ML", "Mali"),
    ("MM", "Myanmar"),
    ("MN", "Mongolia"),
    ("MO", "Macao"),
    ("MT", "Malta"),
    ("MU", "Mauritius"),
    ("MV", "Maldives"),
    ("MW", "Malawi"),
    ("MX", "Mexico"),
    ("MY", "Malaysia"),
    ("MZ", "Mozambique"),
    ("NA", "Namibia"),
    ("NE", "Niger"),
    ("NG", "Nigeria"),
    ("NI", "Nicaragua"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("NP", "Nepal"),
    ("NZ", "New Zealand"),
    ("OM", "Oman"),
    ("PA", "Panama"),
    ("PE", "Peru"),
    ("PH", "Philippines"),
    ("PK", "Pakistan"),
    ("PL", "Poland"),
    ("PR", "Puerto Rico"),
    ("PS", "Palestine"),
    ("PT", "Portugal"),
    ("PY", "Paraguay"),
    ("QA", "Qatar"),
    ("RO", "Romania"),
    ("RS", "Serbia"),
    ("RU", "Russia"),
    ("RW", "Rwanda"),
    ("SA", "Saudi Arabia"),
    ("SC", "Seychelles"),
    ("SD", "Sudan"),
    ("SE", "Sweden"),
    ("SG", "Singapore"),
    ("SI", "Slovenia"),
    ("SK", "Slovakia"),
    ("SL", "Sierra Leone"),
    ("SM", "San Marino"),
    ("SN", "Senegal"),
    ("SO", "Somalia"),
    ("SS", "South Sudan"),
    ("SV", "El Salvador"),
    ("SY", "Syria"),
    ("SZ", "Eswatini"),
    ("TD", "Chad"),
    ("TG", "Togo"),
    ("TH", "Thailand"),
    ("TJ", "Tajikistan"),
    ("TM", "Turkmenistan"),
    ("TN", "Tunisia"),
    ("TR", "Türkiye"),
    ("TT", "Trinidad and Tobago"),
    ("TW", "Taiwan"),
    ("TZ", "Tanzania"),
    ("UA", "Ukraine"),
    ("UG", "Uganda"),
    ("US", "United States"),
    ("UY", "Uruguay"),
    ("UZ", "Uzbekistan"),
    ("VE", "Venezuela"),
    ("VN", "Vietnam"),
    ("XK", "Kosovo"),
    ("YE", "Yemen"),
    ("ZA", "South Africa"),
    ("ZM", "Zambia"),
    ("ZW", "Zimbabwe"),
];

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
    /// The row says the country's name, falls back to the code when the answer
    /// carried only a code and there is no name for it, and says nothing rather
    /// than a name about a different place.
    #[test]
    pub(crate) fn the_row_says_the_country_name_then_the_code() {
        // the name from the answer wins: it is the service's own name for the code
        assert_eq!(country_label("Germany", "DE").unwrap(), "Germany");
        // only a code, and a name for it: the local table fills the name in
        assert_eq!(country_label("", "DE").unwrap(), "Germany");
        assert_eq!(country_label("", "ie").unwrap(), "Ireland");
        // a code with no name here: the code itself, never a guess
        assert_eq!(country_label("", "QQ").unwrap(), "QQ");
        assert!(country_name("QQ").is_none());
        // nothing at all: nothing drawn
        assert!(country_label("", "").is_none());
        assert!(country_label("   ", "  ").is_none());
    }

    /// The table is the fallback, so it has to be one name per code, in one
    /// order, with the codes the row is most likely to see already there.
    #[test]
    pub(crate) fn the_name_table_is_sorted_and_has_no_duplicates() {
        for w in TABLE_NAMES.windows(2) {
            assert!(w[0].0 < w[1].0, "out of order: {:?} then {:?}", w[0].0, w[1].0);
        }
        for (code, name) in TABLE_NAMES {
            assert_eq!(code.len(), 2, "{code} is not a two-letter code");
            assert!(
                code.chars().all(|c| c.is_ascii_uppercase()),
                "{code} is not upper case"
            );
            assert!(!name.trim().is_empty(), "{code} has no name");
        }
        for code in ["DE", "FR", "GB", "IE", "ES", "IT", "NL", "PL", "US", "EG", "SA", "AE", "TR", "RU"] {
            assert!(country_name(code).is_some(), "{code} is missing from the names");
        }
    }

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
