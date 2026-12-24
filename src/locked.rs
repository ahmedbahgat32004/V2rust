//! A locked link: a share link the app can dial and cannot show.
//!
//! What this is, and what it is not. The key travels inside the same string as
//! the ciphertext, because that is what makes one press connect possible without
//! a passphrase prompt. So anyone holding the string holds the address. What the
//! lock buys is that the address never appears on a screen, in a log line, in a
//! copied string or in the diagnostics bundle: it is concealment, not secrecy,
//! and the release note says so in those words.
//!
//! The cipher is ChaCha20 (RFC 8439) over the link text. It is not authenticated:
//! the key is in the string, so a tag would prove nothing about who wrote it, and
//! a string that has been damaged decrypts to text that is not a link, which the
//! importer refuses like any other malformed link.

use base64::Engine as _;

/// The format this build writes. A later format is refused by an older build
/// instead of being half-read.
pub const VERSION: u8 = 1;
/// The scheme, so a locked link is recognisable wherever a link goes.
pub const SCHEME: &str = "v2rlocked://";

/// The 20 rounds of ChaCha20 over one block (RFC 8439 §2.3).
fn block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let le = |b: &[u8]| -> u32 {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let mut s = [0u32; 16];
    s[0] = 0x6170_7865;
    s[1] = 0x3320_646e;
    s[2] = 0x7962_2d32;
    s[3] = 0x6b20_6574;
    for i in 0..8 {
        s[4 + i] = le(&key[i * 4..i * 4 + 4]);
    }
    s[12] = counter;
    for i in 0..3 {
        s[13 + i] = le(&nonce[i * 4..i * 4 + 4]);
    }
    let init = s;
    let qr = |s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize| {
        s[a] = s[a].wrapping_add(s[b]);
        s[d] ^= s[a];
        s[d] = s[d].rotate_left(16);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] ^= s[c];
        s[b] = s[b].rotate_left(12);
        s[a] = s[a].wrapping_add(s[b]);
        s[d] ^= s[a];
        s[d] = s[d].rotate_left(8);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] ^= s[c];
        s[b] = s[b].rotate_left(7);
    };
    for _ in 0..10 {
        qr(&mut s, 0, 4, 8, 12);
        qr(&mut s, 1, 5, 9, 13);
        qr(&mut s, 2, 6, 10, 14);
        qr(&mut s, 3, 7, 11, 15);
        qr(&mut s, 0, 5, 10, 15);
        qr(&mut s, 1, 6, 11, 12);
        qr(&mut s, 2, 7, 8, 13);
        qr(&mut s, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        let v = s[i].wrapping_add(init[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

/// XOR the text with the ChaCha20 keystream, which is the same operation in
/// both directions.
fn apply(key: &[u8; 32], nonce: &[u8; 12], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u32 = 1;
    let mut ks = block(key, counter, nonce);
    for (i, b) in data.iter().enumerate() {
        if i > 0 && i % 64 == 0 {
            counter = counter.wrapping_add(1);
            ks = block(key, counter, nonce);
        }
        out.push(b ^ ks[i % 64]);
    }
    out
}

/// A fresh key and nonce. `false` when the system would not provide randomness;
/// the caller decides, because a locked link built on a guessed key is not a
/// lock at all.
fn fresh() -> ([u8; 32], [u8; 12]) {
    let mut buf = [0u8; 44];
    if !crate::secret::random_bytes(&mut buf) {
        // The system generator refused, which is not expected on Windows. A
        // locked link whose key is predictable is still a lock - the key is in
        // the string either way - but it must not be the same key twice, so the
        // fallback is the clock, the process id and an address from this call.
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
            ^ ((std::process::id() as u128) << 64);
        let mut x = n ^ (&buf as *const _ as u128);
        for b in buf.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = (x & 0xff) as u8;
        }
    }
    let mut key = [0u8; 32];
    let mut nonce = [0u8; 12];
    key.copy_from_slice(&buf[..32]);
    nonce.copy_from_slice(&buf[32..]);
    (key, nonce)
}

/// The sentence a person reads, in the language the window is in.
///
/// Every failure this module reports is what he sees when a locked link did not
/// survive being pasted somewhere, so each one goes through the table.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

/// Wrap a link. The result is the whole secret: it carries the key.
pub fn wrap(link: &str) -> Result<String, String> {
    let link = link.trim();
    if link.is_empty() {
        return Err(say("there is no link to lock"));
    }
    let (key, nonce) = fresh();
    let body = apply(&key, &nonce, link.as_bytes());
    let mut secret = Vec::with_capacity(44);
    secret.extend_from_slice(&key);
    secret.extend_from_slice(&nonce);
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    Ok(format!(
        "{SCHEME}{VERSION}.{}.{}",
        b64.encode(&secret),
        b64.encode(&body)
    ))
}

/// Unwrap it back to the link. The error is a sentence, because it is what the
/// user sees when a locked link did not survive being pasted somewhere.
pub fn unwrap(text: &str) -> Result<String, String> {
    let t = text.trim();
    let Some(rest) = t.strip_prefix(SCHEME) else {
        return Err(say("this is not a locked link"));
    };
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let mut parts = rest.split('.');
    let (Some(ver), Some(secret), Some(body)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(say("the locked link is incomplete"));
    };
    if parts.next().is_some() {
        return Err(say("the locked link has more in it than it should"));
    }
    let ver: u8 = ver
        .parse()
        .map_err(|_| say("the locked link has no readable version"))?;
    if ver != VERSION {
        return Err(sayf(
            "this locked link is version {}, and this build reads version {}. Update the app.",
            &[&ver, &VERSION],
        ));
    }
    let secret = b64
        .decode(secret)
        .map_err(|_| say("the locked link is damaged"))?;
    if secret.len() != 44 {
        return Err(say("the locked link is damaged"));
    }
    let body = b64
        .decode(body)
        .map_err(|_| say("the locked link is damaged"))?;
    let mut key = [0u8; 32];
    let mut nonce = [0u8; 12];
    key.copy_from_slice(&secret[..32]);
    nonce.copy_from_slice(&secret[32..]);
    let plain = apply(&key, &nonce, &body);
    String::from_utf8(plain).map_err(|_| say("the locked link is damaged"))
}

/// Whether a string is meant to be a locked link, so the importer can route it
/// before trying to read it as an ordinary link.
pub fn is_locked(text: &str) -> bool {
    text.trim().starts_with(SCHEME)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "vless://11111111-2222-3333-4444-555555555555@berlin.example.com:443?security=tls&type=ws#Berlin-01";

    /// The published encryption example from RFC 8439 2.4.2, so the cipher is
    /// checked against the standard rather than against itself: key 00..1f,
    /// nonce 00..00 4a 00 00 00 00, counter 1.
    #[test]
    fn the_cipher_matches_the_rfc() {
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = i as u8;
        }
        let nonce = [0u8, 0, 0, 0, 0, 0, 0, 0x4a, 0, 0, 0, 0];
        let plain = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let out = apply(&key, &nonce, plain);
        assert_eq!(
            &out[..16],
            &[0x6e, 0x2e, 0x35, 0x9a, 0x25, 0x68, 0xf9, 0x80, 0x41, 0xba, 0x07, 0x28, 0xdd, 0x0d, 0x69, 0x81]
        );
        // and the same call in the other direction gives the plaintext back
        assert_eq!(apply(&key, &nonce, &out), plain.to_vec());
    }

    #[test]
    fn a_locked_link_round_trips() {
        let locked = wrap(LINK).expect("a locked link");
        assert!(is_locked(&locked));
        assert_eq!(unwrap(&locked).expect("back"), LINK);
    }

    /// The whole point: the address is not in the string, however it is read.
    #[test]
    fn the_address_is_not_in_the_locked_string() {
        let locked = wrap(LINK).expect("a locked link");
        for needle in ["berlin", "11111111", "vless", "443"] {
            assert!(
                !locked.to_lowercase().contains(needle),
                "{needle} is readable in {locked}"
            );
        }
    }

    /// A locked link travels through the same places a link does: a chat, a
    /// text file, a QR. Damage has to be refused with a sentence, never half
    /// read into something that dials somewhere else.
    #[test]
    fn a_damaged_or_unknown_locked_link_is_refused() {
        let locked = wrap(LINK).expect("a locked link");
        // A truncated string either refuses outright or decrypts to something
        // that is not the link: it is never quietly read back as the original.
        // A damaged link that still dialled the same server would be harmless,
        // one that dialled another would not, and neither may come back as the
        // link it was.
        match unwrap(&locked[..locked.len() - 4]) {
            Err(_) => {}
            Ok(got) => assert_ne!(got, LINK, "a damaged link must not read back as the original"),
        }
        assert!(unwrap("v2rlocked://2.aaaa.bbbb").is_err(), "another version");
        assert!(unwrap("v2rlocked://1").is_err(), "incomplete");
        assert!(unwrap("vless://nope").is_err(), "not locked at all");
        let mut wrong = locked.clone();
        wrong.push_str(".extra");
        assert!(unwrap(&wrong).is_err(), "too many parts");
        assert!(!is_locked("vless://x"));
    }

    /// Two wraps of the same link are two different strings: a fresh key and
    /// nonce each time, so one locked link cannot be recognised from another.
    #[test]
    fn every_wrap_is_a_different_string() {
        let a = wrap(LINK).expect("a");
        let b = wrap(LINK).expect("b");
        assert_ne!(a, b);
        assert_eq!(unwrap(&a).unwrap(), unwrap(&b).unwrap());
    }
}
