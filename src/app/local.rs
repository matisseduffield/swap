//! What Steam on this PC knows about the accounts, looked up on another thread. `SWAP_STEAM` puts a made-up Steam in its place,
//! which is never started and never signed in to anything.

use eframe::egui::Color32;
use image::RgbaImage;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use swap::{
    drive, pretend, steam,
    switch::{Driver, Screen, Start},
    vault::{Account, Secret},
};

#[derive(Clone, Debug)]
pub struct Source {
    pub folder: PathBuf,
    pub made_up: bool,
}

/// What a made-up Steam would say, from `made-up.json` in its folder.
fn made_up(folder: &Path) -> serde_json::Value {
    std::fs::read(folder.join("made-up.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

impl Source {
    pub fn find() -> Option<Self> {
        match std::env::var_os("SWAP_STEAM") {
            Some(folder) => Some(Self { folder: folder.into(), made_up: true }),
            None => drive::folder().map(|folder| Self { folder, made_up: false }),
        }
    }

    pub fn is_there(&self) -> bool {
        self.made_up || self.folder.join("steam.exe").is_file()
    }

    fn number(&self, name: &str) -> Option<u32> {
        made_up(&self.folder)[name].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n != 0)
    }

    pub fn signed_in(&self) -> Option<u32> {
        if self.made_up { self.number("signed_in") } else { drive::signed_in() }
    }

    pub fn playing(&self) -> Option<u32> {
        if self.made_up { self.number("playing") } else { drive::playing() }
    }

    /// Both at once.
    pub fn state(&self) -> (Option<u32>, Option<u32>) {
        if self.made_up { (self.signed_in(), self.playing()) } else { drive::state() }
    }

    fn game_name(&self, app: u32) -> Option<String> {
        if self.made_up { made_up(&self.folder)["names"][app.to_string()].as_str().map(str::to_owned) } else { drive::game_name(app) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub app: u32,
    pub name: String,
    pub minutes: u64,
    pub last: u64,
}

/// About one account.
#[derive(Clone, Debug, Default)]
pub struct Fact {
    pub steam: Option<u64>,
    pub persona: String,
    pub remembered: bool,
    /// When it last did anything on this PC.
    pub time: u64,
    pub minutes: u64,
    /// The ones whose names are known, most played first.
    pub games: Vec<Game>,
    pub face: Option<Arc<RgbaImage>>,
    pub colour: Option<Color32>,
}

#[derive(Clone, Debug, Default)]
pub struct Local {
    /// By the account's own id.
    pub facts: HashMap<String, Fact>,
    /// Everyone Steam knows on this PC, with their pictures.
    pub users: Vec<(steam::User, Option<Arc<RgbaImage>>)>,
    pub signed_in: Option<u32>,
    /// The game and what it's called, or nothing if Steam noted no name.
    pub playing: Option<(u32, String)>,
}

fn picture(path: Option<PathBuf>) -> Option<RgbaImage> {
    // Steam calls every picture .png, whatever it is.
    let bytes = std::fs::read(path?).ok()?;
    image::load_from_memory(&bytes).ok().map(image::DynamicImage::into_rgba8)
}

pub fn banner(source: &Source, app: u32) -> Option<RgbaImage> {
    picture(steam::banner(&source.folder, app))
}

/// Someone's picture and its colour.
type Face = (Arc<RgbaImage>, Option<Color32>);

/// What the last look-up made of Steam's files. Those that are still the same aren't read again, and pictures stay the same ones.
#[derive(Default)]
pub struct Shelf {
    names: steam::Kept<Option<(u32, String)>>,
    played: steam::Kept<Arc<Vec<steam::Played>>>,
    faces: steam::Kept<Face>,
}

impl Shelf {
    fn face(&mut self, folder: &Path, id: u64) -> Option<Face> {
        let at = steam::avatar(folder, id)?;
        self.faces.get(&at, || {
            let face = picture(Some(at.clone()))?;
            let colour = main_colour(&face);
            Some((Arc::new(face), colour))
        })
    }
}

pub fn look(source: &Source, accounts: &[(String, String, Option<u64>)], shelf: &mut Shelf) -> Local {
    let folder = &source.folder;
    let mut names = steam::installed(folder, &mut shelf.names);
    let mut name = |app: u32| -> Option<String> {
        if let Some(name) = names.get(&app) {
            return Some(name.clone()).filter(|name| !name.is_empty());
        }
        let name = source.game_name(app);
        // Asked once each, also if there's none.
        names.insert(app, name.clone().unwrap_or_default());
        name
    };
    let users: Vec<(steam::User, Option<Face>)> = steam::read_users(folder).into_iter().map(|user| (shelf.face(folder, user.id), user)).map(|(face, user)| (user, face)).collect();
    let facts = accounts.iter().map(|(id, login, known)| {
        let user = users.iter().find(|(user, _)| Some(user.id) == *known || user.login.eq_ignore_ascii_case(login));
        let steam = known.or(user.map(|(user, _)| user.id));
        let face = user.and_then(|(_, face)| face.clone()).or_else(|| shelf.face(folder, steam?));
        let played = steam.and_then(steam::short).and_then(|id| shelf.played.get(&steam::local_config(folder, id), || steam::read_games(folder, id).map(Arc::new))).unwrap_or_default();
        let last = played.iter().map(|game| game.last).max().unwrap_or(0);
        let games: Vec<Game> = played.iter().filter_map(|game| Some(Game { app: game.app, name: name(game.app)?, minutes: game.minutes, last: game.last })).collect();
        let fact = Fact {
            steam,
            persona: user.map(|(user, _)| user.persona.clone()).unwrap_or_default(),
            remembered: user.is_some_and(|(user, _)| user.remembered),
            time: last.max(user.map_or(0, |(user, _)| user.time)),
            minutes: played.iter().map(|game| game.minutes).sum(),
            games,
            colour: face.as_ref().and_then(|(_, colour)| *colour),
            face: face.map(|(face, _)| face),
        };
        (id.clone(), fact)
    });
    let facts = facts.collect();
    (shelf.names.tidy(), shelf.played.tidy(), shelf.faces.tidy());
    let (signed_in, playing) = source.state();
    let playing = playing.map(|app| (app, name(app).unwrap_or_default()));
    Local { facts, users: users.into_iter().map(|(user, face)| (user, face.map(|(face, _)| face))).collect(), signed_in, playing }
}

fn listed(side: &[(u64, String)]) -> Vec<(u64, u64, &str)> {
    side.iter().map(|(class, at)| (730, *class, at.as_str())).collect()
}

/// A made-up Steam with something waiting for a yes, from the same file as the rest of it.
pub fn waiting(source: &Source, account: &Account, clock: u64) -> pretend::Pretend {
    let made = made_up(&source.folder);
    let words = |value: &serde_json::Value| value.as_str().unwrap_or("").to_owned();
    let site = pretend::Pretend::new(account.clone(), account.steam.unwrap_or(steam::long(1)), clock);
    let show = |name: &str, face: bool| {
        let at = if face { format!("https://avatars.fastly.steamstatic.com/{name}.jpg") } else { format!("https://community.fastly.steamstatic.com/economy/image/{name}/96fx96f") };
        if let Ok(bytes) = std::fs::read(source.folder.join("items").join(format!("{name}.png"))) {
            site.show(&at, bytes);
        }
        at
    };
    let things = made["things"].as_object().cloned().unwrap_or_default();
    let class = |name: &str| things.keys().position(|key| key == name).map_or(0, |at| at as u64 + 1);
    for (name, called) in &things {
        site.describe(&format!("730/{}/0", class(name)), called.clone());
    }
    for (at, one) in made["waiting"].as_array().into_iter().flatten().enumerate() {
        if one["who"].as_str().is_some_and(|who| who != account.login) {
            continue;
        }
        let side = |which: &str| -> Vec<(u64, String)> { one[which].as_array().into_iter().flatten().map(words).map(|name| (class(&name), show(&name, false))).collect() };
        let (give, get) = (side("give"), side("get"));
        let icon = [("face", true), ("item", false)].into_iter().find_map(|(key, face)| one[key].as_str().map(|name| show(name, face)));
        let page = match &icon {
            Some(face) if one["type"] == 2 => {
                let (give, get) = (listed(&give), listed(&get));
                pretend::trade_page(&words(&one["headline"]), face, &give, &get)
            }
            Some(picture) => {
                let about = &things[one["item"].as_str().unwrap_or("")];
                pretend::sale_page(&words(&about["market_name"]), picture) + &pretend::hover(about)
            }
            None => String::new(),
        };
        let mut value = one.clone();
        for (key, set) in [("id", format!("{}", at + 1).into()), ("nonce", format!("n{at}").into()), ("creation_time", (clock - at as u64 * 60).into()), ("icon", icon.into())] {
            value[key] = set;
        }
        site.put(value, &page);
    }
    site
}

/// What the look-up needs to know about them.
pub fn asked(accounts: &[Account]) -> Vec<(String, String, Option<u64>)> {
    accounts.iter().map(|a| (a.id.clone(), a.login.clone(), a.steam)).collect()
}

/// The colour a picture is remembered by: the one there's most of, leaving out white, greys and black.
pub fn main_colour(picture: &RgbaImage) -> Option<Color32> {
    const HUES: usize = 24;
    let mut sums = [[0.0f32; 4]; HUES];
    let mut solid = 0.0;
    for p in picture.pixels().filter(|p| p[3] > 127) {
        solid += 1.0;
        let [r, g, b] = [p[0], p[1], p[2]].map(f32::from);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let depth = most - least;
        if depth < 40.0 || most < 50.0 {
            continue;
        }
        let hue = if most == r { ((g - b) / depth).rem_euclid(6.0) } else if most == g { (b - r) / depth + 2.0 } else { (r - g) / depth + 4.0 };
        // Strong colours count for more than pale ones.
        let weight = depth / 255.0;
        for (total, part) in sums[(hue / 6.0 * HUES as f32) as usize % HUES].iter_mut().zip([r, g, b, 1.0]) {
            *total += part * weight;
        }
    }
    // Neighbours are the same colour in another light.
    let near = |at: usize| sums[at][3] + (sums[(at + 1) % HUES][3] + sums[(at + HUES - 1) % HUES][3]) / 2.0;
    let best = (0..HUES).max_by(|a, b| near(*a).total_cmp(&near(*b)))?;
    let [r, g, b, weight] = sums[best];
    (weight > solid * 0.03 && weight > 0.0).then(|| Color32::from_rgb((r / weight) as u8, (g / weight) as u8, (b / weight) as u8))
}

/// Goes through the same steps as the real one, with nothing behind it.
pub struct Pretend {
    folder: PathBuf,
    began: Instant,
    up: Instant,
    running: bool,
    alone: bool,
    target: Option<u32>,
    filled: Option<Instant>,
    entered: Option<Instant>,
}

impl Pretend {
    pub fn new(folder: &Path) -> Self {
        let now = Instant::now();
        Self { folder: folder.into(), began: now, up: now, running: true, alone: false, target: None, filled: None, entered: None }
    }

    fn say(&self, who: u32) {
        let mut all = made_up(&self.folder);
        all["signed_in"] = who.into();
        all["playing"] = 0.into();
        let _ = std::fs::write(self.folder.join("made-up.json"), all.to_string());
    }
}


impl Driver for Pretend {
    fn time(&self) -> Duration {
        self.began.elapsed()
    }
    fn clock(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
    }
    fn rest(&mut self, long: Duration) {
        std::thread::sleep(long);
    }
    fn running(&mut self) -> bool {
        self.running
    }
    fn check(&mut self) -> Result<(), String> {
        drive::check_files(&self.folder)
    }
    fn close(&mut self) -> bool {
        std::thread::sleep(Duration::from_millis(1200));
        self.running = false;
        true
    }
    fn end(&mut self) -> bool {
        self.close()
    }
    fn prepare(&mut self, start: &Start<'_>) -> Result<(), String> {
        drive::prepare_files(&self.folder, start)?;
        (self.alone, self.target) = (start.alone, start.job.steam.and_then(steam::short));
        self.say(0);
        Ok(())
    }
    fn launch(&mut self, _: bool) -> Result<(), String> {
        (self.running, self.up) = (true, Instant::now());
        Ok(())
    }
    fn signed_in(&mut self) -> Option<u32> {
        let done = if self.alone { self.up.elapsed() > Duration::from_secs(5) && self.filled.is_none() } else { self.entered.is_some_and(|at| at.elapsed() > Duration::from_millis(1500)) };
        if done {
            self.say(self.target.unwrap_or(1));
            return Some(self.target.unwrap_or(1));
        }
        made_up(&self.folder)["signed_in"].as_u64().map(|n| n as u32).filter(|n| *n != 0)
    }
    fn screen(&mut self) -> Screen {
        if self.alone || self.up.elapsed() < Duration::from_millis(1500) {
            return Screen::Loading;
        }
        match self.filled {
            None => Screen::Form,
            Some(at) if at.elapsed() < Duration::from_millis(1200) || self.entered.is_some() => Screen::Loading,
            Some(_) => Screen::Code,
        }
    }
    fn fill(&mut self, _: &str, _: &Secret, _: bool) -> bool {
        self.filled = Some(Instant::now());
        true
    }
    fn other_account(&mut self) -> bool {
        true
    }
    fn code_instead(&mut self) -> bool {
        true
    }
    fn enter(&mut self, _: &str) -> bool {
        std::thread::sleep(Duration::from_millis(600));
        self.entered = Some(Instant::now());
        true
    }
}
