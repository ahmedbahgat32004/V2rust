//! Values that go into a PowerShell script this app builds.
//!
//! Every script here is a string built in Rust and handed to PowerShell as one
//! encoded command, so any value spliced into it is code until it is quoted. A
//! path is the one that matters: this app runs elevated, and a folder named with
//! an apostrophe - `C:\Users\O'Brien\V2RayRust` - would end the string and let
//! whatever followed it run with the admin token. That is the shape of the bug
//! the audit called "PowerShell path interpolation".
//!
//! PowerShell's single-quoted strings are literal: nothing inside one is
//! expanded, and the only character that can end one is the single quote itself,
//! which is written twice to stand for one. So quoting is that and nothing else.

/// A value as a PowerShell single-quoted literal, quotes doubled.
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for c in value.chars() {
        if c == '\'' {
            out.push('\'');
        }
        out.push(c);
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_value_is_quoted_as_it_is() {
        assert_eq!(quote("C:\\Program Files\\V2RayRust"), "'C:\\Program Files\\V2RayRust'");
        assert_eq!(quote("V2RayRust"), "'V2RayRust'");
        assert_eq!(quote(""), "''");
    }

    /// The one that matters: an apostrophe in the value must not end the string.
    #[test]
    fn an_apostrophe_cannot_end_the_string() {
        assert_eq!(quote("C:\\Users\\O'Brien"), "'C:\\Users\\O''Brien'");
        // a value that is nothing but quotes
        assert_eq!(quote("''"), "''''''");
    }

    /// The attack the audit named: a value that tries to close the string and
    /// run something. Every quote in it is doubled, so the whole thing stays
    /// one literal.
    #[test]
    fn a_value_that_tries_to_run_code_stays_one_literal() {
        let evil = "C:\\x'; Remove-Item -Recurse C:\\ -Force; '";
        let q = quote(evil);
        assert!(q.starts_with('\''), "{q}");
        assert!(q.ends_with('\''), "{q}");
        // Every quote inside the literal is one of a doubled pair, so none of
        // them can end it: walking the inner text, every run of quotes is even.
        let inner = &q[1..q.len() - 1];
        let mut run = 0usize;
        for c in inner.chars() {
            if c == '\'' {
                run += 1;
            } else {
                assert_eq!(run % 2, 0, "an unpaired quote survived in {q}");
                run = 0;
            }
        }
        assert_eq!(run % 2, 0, "an unpaired quote ended the literal: {q}");
    }

    /// A dollar sign, a backtick or a newline inside a single-quoted PowerShell
    /// string is literal, so they need no escaping - and must not be escaped,
    /// or the value would change.
    #[test]
    fn what_powershell_treats_as_literal_is_left_alone() {
        assert_eq!(quote("$env:PATH"), "'$env:PATH'");
        assert_eq!(quote("a`b"), "'a`b'");
        assert_eq!(quote("a\nb"), "'a\nb'");
        assert_eq!(quote("$(Get-Date)"), "'$(Get-Date)'");
    }
}
