//! The keys that open Swap from anywhere, as Windows counts them.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;

/// Letters, digits and F1 to F12.
fn is_key(key: u32) -> bool {
    matches!(key, 0x30..=0x39 | 0x41..=0x5A) || is_f(key)
}

fn is_f(key: u32) -> bool {
    matches!(key, 0x70..=0x7B)
}

/// Every other program loses these keys, so they mustn't be ones that something else is likely to want, such as Ctrl and C, or Alt
/// and F4.
pub fn allowed(held: u32, key: u32) -> bool {
    held <= ALT | CTRL | SHIFT && is_key(key) && held & (ALT | CTRL) != 0 && held.count_ones() >= 2
}

pub fn says(held: u32, key: u32) -> String {
    let key = if is_f(key) { format!("F{}", key - 0x6F) } else { char::from_u32(key).unwrap_or('?').to_string() };
    let held = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")].into_iter().filter(|(one, _)| held & one != 0).map(|(_, name)| name);
    held.chain([key.as_str()]).collect::<Vec<_>>().join(" + ")
}

/// Which key that is, by its name: "A", "7" or "F5".
pub fn named(name: &str) -> Option<u32> {
    match name.as_bytes() {
        [one] if one.is_ascii_uppercase() || one.is_ascii_digit() => Some(u32::from(*one)),
        [b'F', rest @ ..] => std::str::from_utf8(rest).ok()?.parse::<u32>().ok().filter(|n| (1..=12).contains(n)).map(|n| 0x6F + n),
        _ => None,
    }
}
