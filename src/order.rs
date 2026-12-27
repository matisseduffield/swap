//! What order accounts are shown in, and how long ago something was in few letters.

use crate::{prefs::Sort, vault::{Account, day_of}};
use std::cmp::Reverse;

/// What's known about an account besides what's in the store.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// When it was last used, in seconds. 0 if never.
    pub used: u64,
    /// Minutes in all of its games.
    pub played: u64,
}

/// Where in the store each one that's shown is. The one that's signed in isn't treated differently here.
pub fn sorted(accounts: &[Account], seen: impl Fn(&Account) -> Seen, sort: Sort, favourites_first: bool, search: &str) -> Vec<usize> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let mut shown: Vec<usize> = (0..accounts.len())
        .filter(|i| {
            let text = format!("{} {} {}", accounts[*i].title(), accounts[*i].persona, accounts[*i].login).to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect();
    let name = |i: &usize| accounts[*i].title().to_lowercase();
    match sort {
        Sort::Recent => shown.sort_by_key(|i| (Reverse(seen(&accounts[*i]).used), name(i))),
        Sort::Name => shown.sort_by_key(name),
        Sort::Played => shown.sort_by_key(|i| (Reverse(seen(&accounts[*i]).played), name(i))),
        // By hand is by hand.
        Sort::Mine => return shown,
    }
    if favourites_first {
        shown.sort_by_key(|i| !accounts[*i].favourite);
    }
    shown
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// For a narrow column: "now", "5 m", "2 h", "3 d", "2 w", "Aug", "2024".
pub fn ago(then: u64, now: u64) -> String {
    if then == 0 {
        return String::new();
    }
    let gone = now.saturating_sub(then);
    match gone {
        0..60 => "now".into(),
        60..3600 => format!("{} m", gone / 60),
        3600..86_400 => format!("{} h", gone / 3600),
        86_400..604_800 => format!("{} d", gone / 86_400),
        604_800..2_592_000 => format!("{} w", gone / 604_800),
        _ => {
            let (year, month, _) = day_of(then);
            if gone < 31_536_000 { MONTHS[month as usize - 1].into() } else { year.to_string() }
        }
    }
}

/// For a line of its own. Both times are by the clock on the wall.
pub fn when(then: u64, now: u64) -> String {
    if then == 0 {
        return "Not used yet".into();
    }
    match (now / 86_400).saturating_sub(then / 86_400) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        days @ 2..7 => format!("{days} days ago"),
        _ => {
            let ((year, month, day), this) = (day_of(then), day_of(now).0);
            let month = MONTHS[month as usize - 1];
            if year == this { format!("{day} {month}") } else { format!("{day} {month} {year}") }
        }
    }
}

pub fn hours(minutes: u64) -> String {
    match minutes {
        0..60 => format!("{minutes} min"),
        60..600 => format!("{:.1} h", minutes as f32 / 60.0).replace(".0", ""),
        _ => format!("{} h", minutes / 60),
    }
}
