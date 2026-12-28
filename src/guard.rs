//! Steam Guard codes: HMAC-SHA1 of the number of half minutes since 1970, five letters from Steam's own alphabet.

use crate::vault::Secret;
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use zeroize::Zeroizing;

const ALPHABET: &[u8] = b"23456789BCDFGHJKMNPQRTVWXY";
/// How long a code lasts, in seconds.
pub const LASTS: u64 = 30;

/// The code at this moment. None if that isn't a secret.
pub fn code(secret: &Secret, now: u64) -> Option<String> {
    let key = key(secret.show())?;
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&key).ok()?;
    mac.update(&(now / LASTS).to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let at = usize::from(hash[19] & 15);
    let mut number = u32::from_be_bytes([hash[at] & 0x7F, hash[at + 1], hash[at + 2], hash[at + 3]]) as usize;
    Some((0..5).map(|_| {
        let letter = ALPHABET[number % ALPHABET.len()] as char;
        number /= ALPHABET.len();
        letter
    }).collect())
}

/// Seconds until the next one, from 30 down to 1.
pub fn left(now: u64) -> u64 {
    LASTS - now % LASTS
}

pub fn is_secret(text: &str) -> bool {
    key(text).is_some()
}

/// Whether they make the same codes, whichever way each is written.
pub fn same(a: &Secret, b: &Secret) -> bool {
    a == b || key(a.show()).is_some_and(|a| key(b.show()).is_some_and(|b| a == b))
}

/// Steam writes the secret in base64, but it's passed around in base32, hex and the kind of base64 for addresses as well. Text can
/// be right in more than one of them, so whatever makes the 20 bytes that Steam's always have comes first.
pub(crate) fn key(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    // Copied straight from a maFile it may have quotes around it, and a backslash before every slash.
    // Given its room up front: growing would leave pieces behind.
    let mut plain = Zeroizing::new(String::with_capacity(text.len()));
    plain.extend(text.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\\' | '"')));
    let bare = plain.trim_end_matches('=');
    if bare.is_empty() {
        return None;
    }
    let digits = |alphabet: &dyn Fn(u8) -> Option<u32>, bits: u32| -> Option<Zeroizing<Vec<u8>>> {
        let (mut held, mut count, mut out) = (0u32, 0, Zeroizing::new(Vec::with_capacity(64)));
        for byte in bare.bytes() {
            held = held << bits | alphabet(byte)?;
            count += bits;
            if count >= 8 {
                count -= 8;
                out.push((held >> count) as u8);
                held &= (1 << count) - 1;
            }
        }
        // What's left over is only ever filling.
        (count < bits && held == 0).then_some(out)
    };
    let hex = |b: u8| (b as char).to_digit(16);
    let base64 = |b: u8| match b {
        b'A'..=b'Z' => Some(u32::from(b - b'A')),
        b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let base32 = |b: u8| match b.to_ascii_uppercase() {
        b @ b'A'..=b'Z' => Some(u32::from(b - b'A')),
        b @ b'2'..=b'7' => Some(u32::from(b - b'2') + 26),
        _ => None,
    };
    [digits(&hex, 4), digits(&base64, 6), digits(&base32, 5)].into_iter().flatten().find(|key| key.len() == 20)
}
