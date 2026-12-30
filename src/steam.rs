//! What Steam has on this PC: the accounts it knows, their pictures and their games. This only reads. The few changes that
//! switching needs are made to text here and written by `drive`.

use crate::{disk, vdf};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// SteamID64 is this plus the number that Steam uses for folders and friend codes.
const BASE: u64 = 76_561_197_960_265_728;

pub fn short(id: u64) -> Option<u32> {
    u32::try_from(id.checked_sub(BASE)?).ok().filter(|id| *id != 0)
}

pub fn long(id: u32) -> u64 {
    BASE + u64::from(id)
}

/// A user Steam has seen on this PC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: u64,
    pub login: String,
    pub persona: String,
    /// Whether Steam can sign it in without the password.
    pub remembered: bool,
    /// When it last signed in, in seconds.
    pub time: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub app: u32,
    pub minutes: u64,
    /// In seconds, 0 if not known.
    pub last: u64,
}

pub fn logins(folder: &Path) -> PathBuf {
    folder.join("config").join("loginusers.vdf")
}

pub fn local_config(folder: &Path, id: u32) -> PathBuf {
    folder.join("userdata").join(id.to_string()).join("config").join("localconfig.vdf")
}

/// What was made of some files, for as long as those stay as they were. Steam's are big, and hardly ever another between two looks.
pub struct Kept<T>(HashMap<PathBuf, (Stamp, T, bool)>);

/// When a file was last written, and how long it is.
type Stamp = (SystemTime, u64);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T: Clone> Kept<T> {
    /// What `make` makes of this file, which is only asked if it's another one than the last time.
    pub fn get(&mut self, path: &Path, make: impl FnOnce() -> Option<T>) -> Option<T> {
        self.of(path, fs::metadata(path).ok(), make)
    }

    fn of(&mut self, path: &Path, about: Option<fs::Metadata>, make: impl FnOnce() -> Option<T>) -> Option<T> {
        // Looked at before it's read, so that one that's written in between counts as another the next time.
        let stamp = about.and_then(|about| Some((about.modified().ok()?, about.len())));
        if let Some((was, made, used)) = self.0.get_mut(path)
            && Some(*was) == stamp
        {
            *used = true;
            return Some(made.clone());
        }
        self.0.remove(path);
        let made = make()?;
        // Written again within the same moment it could look the same. One from just now isn't relied on yet.
        if let Some(stamp) = stamp.filter(|(at, _)| at.elapsed().is_ok_and(|gone| gone > Duration::from_secs(3))) {
            self.0.insert(path.into(), (stamp, made.clone(), true));
        }
        Some(made)
    }

    /// Lets go of whatever nobody has asked for since the last time.
    pub fn tidy(&mut self) {
        self.0.retain(|_, (.., used)| std::mem::take(used));
    }
}

/// A name that was cut short may end halfway through a letter, and that's no reason to miss all the rest.
fn read(path: &Path) -> Option<String> {
    disk::patiently(|| fs::read(path)).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

pub fn users(text: &str) -> Vec<User> {
    let pairs = vdf::read(text).unwrap_or_default();
    vdf::block(&pairs, &["users"])
        .iter()
        .filter_map(|pair| {
            let id = pair.name.parse().ok().filter(|id| short(*id).is_some())?;
            let vdf::Item::Block(inside, _) = &pair.item else { return None };
            let value = |name: &str| vdf::value(text, inside, &[name]).unwrap_or_default();
            let login = value("AccountName");
            (!login.is_empty()).then(|| User { id, login, persona: value("PersonaName"), remembered: value("RememberPassword") == "1", time: value("Timestamp").parse().unwrap_or(0) })
        })
        .collect()
}

pub fn read_users(folder: &Path) -> Vec<User> {
    // Steam may be halfway through writing it, or have only just begun.
    for _ in 0..5 {
        let Some(text) = read(&logins(folder)) else { break };
        if vdf::read(&text).is_some_and(|pairs| vdf::find(&pairs, &["users"]).is_some()) {
            return users(&text);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Vec::new()
}

/// Most played first.
pub fn games(text: &str) -> Vec<Played> {
    let pairs = vdf::read(text).unwrap_or_default();
    let mut all: Vec<Played> = vdf::block(&pairs, &["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
        .iter()
        .filter_map(|pair| {
            let app = pair.name.parse().ok()?;
            let vdf::Item::Block(inside, _) = &pair.item else { return None };
            let number = |name: &str| vdf::value(text, inside, &[name]).and_then(|v| v.parse().ok()).unwrap_or(0);
            // Steam counts a day from 1970 as never.
            let last = number("LastPlayed");
            let game = Played { app, minutes: number("Playtime"), last: if last > 86_400 { last } else { 0 } };
            (game.minutes > 0 || game.last > 0).then_some(game)
        })
        .collect();
    all.sort_by_key(|game| (std::cmp::Reverse((game.minutes, game.last)), game.app));
    all
}

pub fn read_games(folder: &Path, id: u32) -> Option<Vec<Played>> {
    read(&local_config(folder, id)).map(|text| games(&text))
}

/// Names of the games that are installed, in any library.
pub fn installed(folder: &Path, kept: &mut Kept<Option<(u32, String)>>) -> HashMap<u32, String> {
    let mut libraries = vec![folder.to_path_buf()];
    if let Some(text) = read(&folder.join("steamapps").join("libraryfolders.vdf")) {
        let pairs = vdf::read(&text).unwrap_or_default();
        for pair in vdf::block(&pairs, &["libraryfolders"]) {
            if let vdf::Item::Block(inside, _) = &pair.item
                && let Some(path) = vdf::value(&text, inside, &["path"])
            {
                libraries.push(path.into());
            }
        }
    }
    let mut names = HashMap::new();
    for file in libraries.iter().filter_map(|library| fs::read_dir(library.join("steamapps")).ok()).flatten().flatten() {
        let name = file.file_name();
        if name.to_str().is_some_and(|name| name.starts_with("appmanifest_") && name.ends_with(".acf")) {
            let path = file.path();
            let game = kept.of(&path, file.metadata().ok(), || {
                let text = read(&path)?;
                let pairs = vdf::read(&text).unwrap_or_default();
                let value = |name| vdf::value(&text, &pairs, &["AppState", name]);
                Some(value("appid").and_then(|id| id.parse().ok()).zip(value("name")))
            });
            names.extend(game.flatten());
        }
    }
    names
}

pub fn avatar(folder: &Path, id: u64) -> Option<PathBuf> {
    Some(folder.join("config").join("avatarcache").join(format!("{id}.png"))).filter(|path| path.is_file())
}

/// The game's wide picture. Newer ones are a folder deeper.
pub fn banner(folder: &Path, app: u32) -> Option<PathBuf> {
    let cache = folder.join("appcache").join("librarycache").join(app.to_string());
    let deeper = fs::read_dir(&cache).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let folders: Vec<PathBuf> = [cache.clone()].into_iter().chain(deeper).collect();
    ["library_header.jpg", "header.jpg", "library_hero.jpg"].iter().find_map(|name| folders.iter().map(|at| at.join(name)).find(|path| path.is_file()))
}

/// Chooses who Steam signs in by itself, or nobody. It leaves alone which accounts Steam remembers. None if the
/// file isn't whole.
pub fn choose(text: &str, who: Option<u64>) -> Option<String> {
    let ids: Vec<String> = vdf::block(&vdf::read(text)?, &["users"]).iter().map(|pair| pair.name.clone()).collect();
    let mut text = text.to_owned();
    for id in ids {
        let on = if who.is_some_and(|who| id == who.to_string()) { "1" } else { "0" };
        for name in ["MostRecent", "AllowAutoLogin"] {
            text = vdf::set(&text, &["users", &id, name], on)?;
        }
    }
    Some(text)
}

/// How Steam writes down that friends see someone as offline.
const INVISIBLE: i64 = 7;

fn is_invisible(kept: &serde_json::Value) -> bool { kept["ePersonaState"].as_i64() == Some(INVISIBLE) }

/// Whether friends see the account as offline already, as someone may have chosen in Steam itself.
pub fn is_offline(folder: &Path, id: u32) -> bool {
    let kept = read(&local_config(folder, id)).and_then(|text| {
        let kept = vdf::value(&text, &vdf::read(&text)?, &["UserLocalConfigStore", "WebStorage", &format!("FriendStoreLocalPrefs_{id}")])?;
        serde_json::from_str(&kept).ok()
    });
    kept.is_some_and(|kept| is_invisible(&kept))
}

/// Makes friends see the account as offline from the moment it signs in, or takes that back. None if there's nothing to change.
pub fn offline(text: &str, id: u32, on: bool) -> Option<String> {
    let name = format!("FriendStoreLocalPrefs_{id}");
    let path = ["UserLocalConfigStore", "WebStorage", &name];
    let pairs = vdf::read(text)?;
    let mut kept: serde_json::Value = vdf::value(text, &pairs, &path)
        .and_then(|v| serde_json::from_str(&v).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({ "ePersonaState": 1, "strNonFriendsAllowedToMsg": "" }));
    let is = is_invisible(&kept);
    if is == on {
        return None;
    }
    kept["ePersonaState"] = if on { INVISIBLE } else { 1 }.into();
    let text = vdf::set(text, &path, &kept.to_string())?;
    if on { vdf::set(&text, &["UserLocalConfigStore", "friends", "SignIntoFriends"], "1") } else { Some(text) }
}
