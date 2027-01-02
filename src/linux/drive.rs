//! The real Steam on Linux: its processes, its files and its window. Nothing there can read or fill in the window it asks for a name
//! and a password in, so that's left to the person. A password goes nowhere near a command, as every other program can see those.

pub use crate::files::*;
use crate::{
    steam,
    switch::{Driver, Screen, Start},
    vault::Secret,
    vdf,
};
use popup::{
    around::{self, Running},
    platform,
};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FLATPAK: &str = ".var/app/com.valvesoftware.Steam";
const SNAP: &str = "snap/steam/common";
/// What Windows keeps in its registry, Steam keeps in a file here.
const KEY: [&str; 5] = ["Registry", "HKCU", "Software", "Valve", "Steam"];

/// The folder in which Steam's own begins: the home folder, or what stands in for it if Steam is kept apart from everything else.
fn base(folder: &Path) -> PathBuf {
    let home = around::home();
    [FLATPAK, SNAP].into_iter().map(|apart| home.join(apart)).find(|apart| folder.starts_with(apart)).unwrap_or(home)
}

fn registry(folder: &Path) -> PathBuf {
    base(folder).join(".steam/registry.vdf")
}

pub fn is_steam(folder: &Path) -> bool {
    folder.join("steam.sh").is_file() || steam::logins(folder).is_file()
}

/// Where Steam is, if it's installed. If there's more than one, the one that someone signed in to last.
pub fn folder() -> Option<PathBuf> {
    let home = around::home();
    let own = [".steam/steam", ".local/share/Steam", ".steam/debian-installation", ".steam/root"].map(|at| home.join(at));
    let apart = [FLATPAK, SNAP].map(|apart| home.join(apart).join(".local/share/Steam"));
    let when = |folder: &PathBuf| fs::metadata(steam::logins(folder)).and_then(|about| about.modified()).unwrap_or(UNIX_EPOCH);
    // The first of those that are as new as each other, and most of these lead to the same one.
    own.into_iter().chain(apart).filter(|folder| is_steam(folder)).rev().max_by_key(when)
}

/// What starts this Steam, and asks the one that's running for something.
fn order(folder: &Path, more: &[&str]) -> Vec<String> {
    let base = base(folder);
    let words: Vec<String> = if base.ends_with(FLATPAK) {
        ["flatpak", "run", "com.valvesoftware.Steam"].map(str::to_owned).into()
    } else if base.ends_with(SNAP) {
        ["snap", "run", "steam"].map(str::to_owned).into()
    } else {
        let own = || folder.join("steam.sh").to_string_lossy().into_owned();
        vec![around::find_program("steam").map_or_else(own, |path| path.to_string_lossy().into_owned())]
    };
    words.into_iter().chain(more.iter().map(|word| word.to_string())).collect()
}

fn ask(folder: &Path, more: &[&str]) -> bool {
    around::start(&order(folder, more), Some(&around::home())).is_ok()
}

/// Steam itself, or what starts it and starts it again after it has updated itself.
fn is_it(one: &Running) -> bool {
    let inside = |path: &str| path.ends_with("/steam") && path.contains("/ubuntu12_");
    inside(&one.program.to_string_lossy()) || one.words.iter().take(2).any(|word| inside(word) || word.ends_with("/steam.sh"))
}

fn is_helper(one: &Running) -> bool {
    one.program.file_name().is_some_and(|name| name == "steamwebhelper") || one.words.first().is_some_and(|word| word.ends_with("/steamwebhelper"))
}

/// The number of a game, from what Steam starts it through.
fn game_of(words: &[String]) -> Option<u32> {
    let at = words.iter().position(|word| word == "SteamLaunch")?;
    words[at..].iter().find_map(|word| word.strip_prefix("AppId=")?.parse().ok()).filter(|id| *id != 0)
}

/// Since when Steam runs, in seconds since 1970.
fn since(all: &[Running]) -> Option<u64> {
    let long = all.iter().filter(|one| is_it(one)).map(|one| one.since).max()?;
    SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|now| now.as_secs().saturating_sub(long / 1000))
}

/// "2025-02-25 20:51:16", by the clock on the wall, in seconds since 1970.
fn moment(text: &str) -> Option<u64> {
    let mut numbers = text.split(['-', ' ', ':']).map(|part| part.parse::<i32>().ok());
    let mut next = || numbers.next().flatten();
    let mut day: libc::tm = unsafe { std::mem::zeroed() };
    (day.tm_year, day.tm_mon, day.tm_mday) = (next()? - 1900, next()? - 1, next()?);
    (day.tm_hour, day.tm_min, day.tm_sec, day.tm_isdst) = (next()?, next()?, next()?, -1);
    u64::try_from(unsafe { libc::mktime(&mut day) }).ok()
}

/// Whoever is signed in by what Steam wrote down since then. It puts how things stand and who it's about in front of every line:
/// `[2025-02-25 20:51:16] [Logged On, 4, 75] [U:1:1234] ...`. None if it says nothing about that.
fn who(log: &str, since: u64) -> Option<Option<u32>> {
    let mut now = None;
    for line in log.lines() {
        let Some((at, rest)) = line.strip_prefix('[').and_then(|line| line.split_once("] [")) else { continue };
        let Some((how, rest)) = rest.split_once("] [U:1:") else { continue };
        let Some(id) = rest.split_once(']').and_then(|(id, _)| id.parse::<u32>().ok()) else { continue };
        // A moment before the start, as that's only known to the second.
        if moment(at).is_none_or(|at| at + 2 < since) {
            continue;
        }
        match how.split(',').next() {
            Some("Logged On") if id != 0 => now = Some(Some(id)),
            // Without the internet for a while it's still them.
            _ if id == 0 => now = Some(None),
            _ => {}
        }
    }
    now
}

/// The last part of a file, as Steam's own notes get long.
fn end_of(path: &Path) -> Option<String> {
    const MOST: u64 = 512 << 10;
    let mut file = fs::File::open(path).ok()?;
    let long = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(long.saturating_sub(MOST))).ok()?;
    let mut bytes = Vec::new();
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn signed_in_to(folder: &Path, all: &[Running]) -> Option<u32> {
    let since = since(all)?;
    match end_of(&folder.join("logs/connection_log.txt")).and_then(|log| who(&log, since)) {
        Some(known) => known,
        // Without its notes: whoever it wrote down as having signed in since it started.
        None => steam::read_users(folder).into_iter().filter(|user| user.time >= since).max_by_key(|user| user.time).and_then(|user| steam::short(user.id)),
    }
}

/// Whoever is signed in and the game that's running, from one look at everything that runs.
pub fn state() -> (Option<u32>, Option<u32>) {
    let all = around::running();
    if !all.iter().any(is_it) {
        return (None, None);
    }
    (folder().and_then(|folder| signed_in_to(&folder, &all)), all.iter().find_map(|one| game_of(&one.words)))
}

pub fn signed_in() -> Option<u32> {
    state().0
}

pub fn playing() -> Option<u32> {
    state().1
}

pub fn running() -> bool {
    around::running().iter().any(is_it)
}

/// What a game is called, if Steam noted that.
pub fn game_name(app: u32) -> Option<String> {
    let text = fs::read(registry(&folder()?)).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())?;
    let app = app.to_string();
    vdf::value(&text, &vdf::read(&text)?, &[&KEY[..], &["apps", &app, "name"]].concat())
}

/// Asks the Steam that's running to show one of its own pages.
pub fn show_page(folder: &Path, page: &str) {
    ask(folder, &[page]);
}

/// Who Steam signs in by itself from now on, or nobody.
fn choose(path: &Path, login: Option<&str>) -> Result<(), String> {
    change(path, |text| {
        let set = |text: &str, name: &str, to: &str| vdf::set(text, &[&KEY[..], &[name]].concat(), to).ok_or("One of Steam’s files is damaged".to_owned());
        let text = set(text, "AutoLoginUser", login.unwrap_or_default())?;
        if login.is_some() { set(&text, "RememberPassword", "1").map(Some) } else { Ok(Some(text)) }
    })
}

/// What a window of Steam's with this name is for.
fn shows(title: &str) -> Screen {
    match title {
        "Steam" | "蒸汽平台" => Screen::Client,
        // While it gets its own new version it has one that's called something like this.
        title if title.to_lowercase().contains("updat") => Screen::Loading,
        "蒸汽平台登录" => Screen::Phone,
        title if title.contains("Steam") => Screen::Phone,
        _ => Screen::Nothing,
    }
}

pub struct Steam {
    folder: PathBuf,
}

impl Steam {
    pub fn new(folder: &Path) -> Result<Self, String> {
        Ok(Self { folder: folder.to_path_buf() })
    }
}

impl Driver for Steam {
    fn time(&self) -> Duration {
        // Without the time the computer slept, or a switch would be too late the moment it wakes.
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
        Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
    }

    fn clock(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
    }

    fn rest(&mut self, long: Duration) {
        std::thread::sleep(long);
    }

    fn by_hand(&self) -> bool {
        true
    }

    fn running(&mut self) -> bool {
        running()
    }

    fn check(&mut self) -> Result<(), String> {
        check_files(&self.folder)
    }

    fn close(&mut self) -> bool {
        ask(&self.folder, &["-shutdown"])
    }

    fn end(&mut self) -> bool {
        let all = around::running();
        // What starts it goes first, or that would start it again.
        let (first, rest): (Vec<_>, Vec<_>) = all.iter().filter(|one| is_it(one) || is_helper(one)).partition(|one| one.words.iter().take(2).any(|word| word.ends_with("/steam.sh")));
        for one in first.into_iter().chain(rest) {
            unsafe { libc::kill(one.number as i32, libc::SIGKILL) };
        }
        true
    }

    fn prepare(&mut self, start: &Start<'_>) -> Result<(), String> {
        prepare_files(&self.folder, start)?;
        let login = start.alone.then(|| as_steam_writes(&self.folder, &start.job.login));
        choose(&registry(&self.folder), login.as_deref())
    }

    fn launch(&mut self, quiet: bool) -> Result<(), String> {
        let more: &[&str] = if quiet { &["-silent"] } else if running() { &["steam://open/main"] } else { &[] };
        if ask(&self.folder, more) { Ok(()) } else { Err("Steam couldn’t be started".into()) }
    }

    fn signed_in(&mut self) -> Option<u32> {
        signed_in_to(&self.folder, &around::running())
    }

    fn screen(&mut self) -> Screen {
        let all: Vec<Screen> = platform::windows_named("steam").iter().map(|title| shows(title)).collect();
        [Screen::Phone, Screen::Client, Screen::Loading].into_iter().find(|one| all.contains(one)).unwrap_or(Screen::Nothing)
    }

    // All of these are up to the person.
    fn fill(&mut self, _: &str, _: &Secret, _: bool) -> bool {
        false
    }
    fn other_account(&mut self) -> bool {
        false
    }
    fn code_instead(&mut self) -> bool {
        false
    }
    fn enter(&mut self, _: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(program: &str, words: &[&str]) -> Running {
        Running { number: 7, by: 1, name: "x".into(), program: program.into(), words: words.iter().map(|word| word.to_string()).collect(), busy: 0, since: 0, memory: 0 }
    }

    #[test]
    fn steam_is_known_from_what_runs() {
        let steam = "/home/a/.local/share/Steam/ubuntu12_32/steam";
        assert!(is_it(&run(steam, &[steam, "-silent"])));
        assert!(is_it(&run("/usr/bin/bash", &["bash", "/home/a/.local/share/Steam/steam.sh"])));
        assert!(is_it(&run("/", &["/home/a/.var/app/com.valvesoftware.Steam/.local/share/Steam/ubuntu12_32/steam"])));
        for (program, words) in [("/usr/bin/vim", &["vim", "/home/a/steam"][..]), ("/home/a/steam", &["/home/a/steam"]), ("/home/a/Steam/ubuntu12_32/reaper", &["reaper"])] {
            assert!(!is_it(&run(program, words)), "{program}");
        }
        assert!(is_helper(&run("/home/a/Steam/ubuntu12_64/steamwebhelper", &[])));
    }

    #[test]
    fn a_game_is_known_from_what_steam_starts_it_through() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(game_of(&words("/x/ubuntu12_32/reaper SteamLaunch AppId=440 -- /x/hl2.sh -game tf")), Some(440));
        assert_eq!(game_of(&words("/x/reaper SteamLaunch AppId=0 -- x")), None);
        assert_eq!(game_of(&words("nano AppId=440")), None);
    }

    #[test]
    fn who_is_signed_in_is_read_from_the_end_and_never_from_before() {
        let at = moment("2025-02-25 20:51:16").unwrap();
        let log = "[2025-02-25 19:00:00] [Logged On, 4, 75] [U:1:9] old\n\
            [2025-02-25 20:51:15] Log session started\n\
            [2025-02-25 20:51:16] [Connecting, 4, 0] [U:1:0] Connect()\n\
            [2025-02-25 20:51:16] [Logging On, 4, 75] [U:1:1234] 'OK'\n\
            [2025-02-25 20:51:17] [Logged On, 4, 75] [U:1:1234] RecvMsgClientLogOnResponse() : processing complete\n";
        assert_eq!(who(log, at), Some(Some(1234)));
        // It's gone for a moment, and it's still them.
        assert_eq!(who(&format!("{log}[2025-02-25 21:00:00] [Logged Off, 4, 0] [U:1:1234] x\n"), at), Some(Some(1234)));
        assert_eq!(who(&format!("{log}[2025-02-25 21:00:00] [Logged Off, 4, 0] [U:1:0] x\n"), at), Some(None));
        assert_eq!(who(log, at + 3600), None);
        assert_eq!(who(&log[..log.find("[2025-02-25 20:51:17").unwrap()], at), Some(None));
        // Cut off in the middle, and things that aren't a line of its.
        assert_eq!(who("5 20:51:16] [Logged On, 4, 75] [U:1:5]\n[x] [Logged On, 4] [U:1:5]\n[2025-02-25 20:51:16] [Logged On, 4", 0), None);
    }

    #[test]
    fn the_windows_are_told_apart() {
        for (title, is) in [("Steam", Screen::Client), ("Sign in to Steam", Screen::Phone), ("Bei Steam anmelden", Screen::Phone), ("Updating Steam", Screen::Loading), ("Friends List", Screen::Nothing), ("", Screen::Nothing)] {
            assert_eq!(shows(title), is, "{title}");
        }
    }

    #[test]
    fn who_signs_in_is_changed_and_all_else_stays() {
        let folder = std::env::temp_dir().join(format!("swap-registry-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("registry.vdf");
        let text = "\"Registry\"\n{\n\t\"HKLM\"\n\t{\n\t}\n\t\"HKCU\"\n\t{\n\t\t\"Software\"\n\t\t{\n\t\t\t\"Valve\"\n\t\t\t{\n\t\t\t\t\"Steam\"\n\t\t\t\t{\n\t\t\t\t\t\"AutoLoginUser\"\t\t\"ember\"\n\t\t\t\t\t\"language\"\t\t\"english\"\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";
        fs::write(&path, text).unwrap();
        choose(&path, Some("willow")).unwrap();
        let now = fs::read_to_string(&path).unwrap();
        assert_eq!(now.replace("willow", "ember").replace("\t\t\t\t\t\"RememberPassword\"\t\t\"1\"\n", ""), text);
        assert!(now.contains("\"RememberPassword\"\t\t\"1\"") && now.contains("willow"));
        choose(&path, None).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\"AutoLoginUser\"\t\t\"\""));
        // One that isn't whole is left as it is.
        fs::write(&path, &text[..60]).unwrap();
        assert!(choose(&path, Some("willow")).is_err() && fs::read_to_string(&path).unwrap() == text[..60]);
        assert!(choose(&folder.join("none"), Some("willow")).is_ok());
        fs::remove_dir_all(&folder).unwrap();
    }
}
