//! What Steam has on this PC: the accounts it knows, their pictures and their games. This only reads. The few changes that
//! switching needs are made to text here and written by `drive`.

use crate::vdf;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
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
    fs::read_to_string(logins(folder)).map(|text| users(&text)).unwrap_or_default()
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

pub fn read_games(folder: &Path, id: u32) -> Vec<Played> {
    fs::read_to_string(local_config(folder, id)).map(|text| games(&text)).unwrap_or_default()
}

/// Names of the games that are installed, in any library.
pub fn installed(folder: &Path) -> HashMap<u32, String> {
    let mut libraries = vec![folder.to_path_buf()];
    if let Ok(text) = fs::read_to_string(folder.join("steamapps").join("libraryfolders.vdf")) {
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
        if name.to_str().is_some_and(|name| name.starts_with("appmanifest_") && name.ends_with(".acf"))
            && let Ok(text) = fs::read_to_string(file.path())
        {
            let pairs = vdf::read(&text).unwrap_or_default();
            let value = |name| vdf::value(&text, &pairs, &["AppState", name]);
            if let (Some(app), Some(name)) = (value("appid").and_then(|id| id.parse().ok()), value("name")) {
                names.insert(app, name);
            }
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

/// The game's small icon: the only picture there that's named after its own contents.
pub fn icon(folder: &Path, app: u32) -> Option<PathBuf> {
    let cache = folder.join("appcache").join("librarycache").join(app.to_string());
    fs::read_dir(cache).ok()?.flatten().map(|entry| entry.path()).find(|path| {
        path.extension().is_some_and(|e| e == "jpg") && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    })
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

/// Makes friends see the account as offline from the moment it signs in, or takes that back. None if there's nothing to change.
pub fn offline(text: &str, id: u32, on: bool) -> Option<String> {
    const INVISIBLE: i64 = 7;
    let name = format!("FriendStoreLocalPrefs_{id}");
    let path = ["UserLocalConfigStore", "WebStorage", &name];
    let pairs = vdf::read(text)?;
    let mut kept: serde_json::Value = vdf::value(text, &pairs, &path)
        .and_then(|v| serde_json::from_str(&v).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({ "ePersonaState": 1, "strNonFriendsAllowedToMsg": "" }));
    let is = kept["ePersonaState"].as_i64() == Some(INVISIBLE);
    if is == on {
        return None;
    }
    kept["ePersonaState"] = if on { INVISIBLE } else { 1 }.into();
    let text = vdf::set(text, &path, &kept.to_string())?;
    if on { vdf::set(&text, &["UserLocalConfigStore", "friends", "SignIntoFriends"], "1") } else { Some(text) }
}
