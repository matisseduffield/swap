//! Choices that aren't secret. No account is named in here: the file isn't encrypted.

use crate::{disk, sounds::Volume};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{io::ErrorKind, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Recent,
    Name,
    Played,
    Mine,
}

impl Sort {
    pub const ALL: [Self; 4] = [Self::Recent, Self::Name, Self::Played, Self::Mine];

    pub fn title(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "Name",
            Self::Played => "Most played",
            Self::Mine => "My order",
        }
    }
}

/// What Steam shows once someone is signed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Then {
    #[default]
    Nothing,
    Library,
    Store,
    Friends,
}

impl Then {
    pub const ALL: [Self; 4] = [Self::Nothing, Self::Library, Self::Store, Self::Friends];

    pub fn title(self) -> &'static str {
        match self {
            Self::Nothing => "As usual",
            Self::Library => "Library",
            Self::Store => "Store",
            Self::Friends => "Friends",
        }
    }

    pub fn page(self) -> Option<&'static str> {
        match self {
            Self::Nothing => None,
            Self::Library => Some("steam://open/games"),
            Self::Store => Some("steam://store"),
            Self::Friends => Some("steam://open/friends"),
        }
    }
}

/// Minutes, and for how many seconds something copied stays. Neither can be made endless.
pub const LOCKS: [u64; 4] = [1, 5, 15, 60];
pub const CLEARS: [u64; 3] = [10, 20, 30];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub sort: Sort,
    pub favourites_first: bool,
    pub appear_offline: bool,
    /// The accounts that were made to appear offline here, and not in Steam itself. Only those get it taken back. None if nobody kept
    /// count, as before 0.3.8, and then all do.
    pub made_offline: Option<Vec<u32>>,
    /// Whether Steam may keep an account signed in, so that going back to it doesn't take the password.
    pub stay: bool,
    /// Whether Steam starts without its window.
    pub quiet: bool,
    /// Whether screenshots and recordings leave Swap out.
    pub hidden: bool,
    /// Minutes.
    pub lock_after: u64,
    /// Whether it also locks as soon as it's closed.
    pub shut: bool,
    /// Whether codes only show while they're pointed at.
    pub covered: bool,
    /// Seconds.
    pub clear_after: u64,
    pub then: Then,
    pub close_after: bool,
    pub tell_after: bool,
    /// Whether the wheel on the icon goes back to who was there before.
    pub wheel: bool,
    /// Whether Steam is asked how many confirmations there are when the popup opens.
    pub count: bool,
    /// Whether a card by the clock says so when something new waits, for as long as this isn't locked.
    pub cards: bool,
    pub moving: bool,
    pub sounds: bool,
    pub volume: Volume,
    /// The keys that open it, as Windows counts them: those held down, and the last one.
    pub shortcut: Option<(u32, u32)>,
    pub anchor: Option<(i32, i32)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { sort: Sort::Recent, favourites_first: true, appear_offline: false, made_offline: Some(vec![]), stay: true, quiet: false, hidden: false, lock_after: 15, shut: false, covered: false, clear_after: 30, then: Then::Nothing, close_after: false, tell_after: false, wheel: false, count: true, cards: false, moving: true, sounds: false, volume: Volume::Normal, shortcut: None, anchor: None }
    }
}

impl Prefs {
    /// The usual ones if they can't be read, which `look` tells apart.
    pub fn load(path: &Path) -> Self {
        Self::look(path).unwrap_or_default()
    }

    /// None if there are some that can't be read just now, and then nothing may be saved over them. A file that's damaged is put aside.
    pub fn look(path: &Path) -> Option<Self> {
        let bytes = match disk::patiently(|| std::fs::read(path)) {
            Ok(bytes) => bytes,
            Err(why) => return (why.kind() == ErrorKind::NotFound).then(Self::default),
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(all) if all.is_object() => Some(Self::from(&all)),
            _ => disk::patiently(|| std::fs::rename(path, path.with_file_name("settings damaged.json"))).ok().map(|()| Self::default()),
        }
    }

    /// Whatever isn't what it should be is as if it had never been chosen, and the rest still counts.
    fn from(all: &Value) -> Self {
        let usual = Self::default();
        fn read<T: serde::de::DeserializeOwned>(all: &Value, name: &str, usual: T) -> T {
            all.get(name).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or(usual)
        }
        let clear_after = read(all, "clear_after", usual.clear_after);
        let lock_after = read(all, "lock_after", usual.lock_after);
        Self {
            sort: read(all, "sort", usual.sort),
            favourites_first: read(all, "favourites_first", usual.favourites_first),
            appear_offline: read(all, "appear_offline", usual.appear_offline),
            made_offline: read(all, "made_offline", if all.get("made_offline").is_none() && read(all, "appear_offline", false) { None } else { usual.made_offline }),
            stay: read(all, "stay", usual.stay),
            quiet: read(all, "quiet", usual.quiet),
            hidden: read(all, "hidden", usual.hidden),
            lock_after: if LOCKS.contains(&lock_after) { lock_after } else { usual.lock_after },
            shut: read(all, "shut", usual.shut),
            covered: read(all, "covered", usual.covered),
            clear_after: if CLEARS.contains(&clear_after) { clear_after } else { usual.clear_after },
            then: read(all, "then", usual.then),
            close_after: read(all, "close_after", usual.close_after),
            tell_after: read(all, "tell_after", usual.tell_after),
            wheel: read(all, "wheel", usual.wheel),
            count: read(all, "count", usual.count),
            cards: read(all, "cards", usual.cards),
            moving: read(all, "moving", usual.moving),
            sounds: read(all, "sounds", usual.sounds),
            volume: read(all, "volume", usual.volume),
            shortcut: read(all, "shortcut", None).filter(|(held, key)| crate::keys::allowed(*held, *key)),
            anchor: read(all, "anchor", None),
        }
    }

    /// These, but for what was chosen in `other`.
    pub fn but_for(&self, other: &Self) -> Self {
        let all = |prefs: &Self| serde_json::to_value(prefs).unwrap_or_default();
        let (mut mine, usual) = (all(self), all(&Self::default()));
        for (name, chosen) in all(other).as_object().into_iter().flatten() {
            if *chosen != usual[name] {
                mine[name] = chosen.clone();
            }
        }
        Self::from(&mine)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        disk::write(path, &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?)
    }
}
