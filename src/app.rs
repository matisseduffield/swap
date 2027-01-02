//! The popup and the settings: what they know, and what happens when something is pressed. How it looks is in the files below.

use eframe::egui::{self, Color32, Id, Key, Painter, PointerButton, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, pos2, vec2};
use popup::{
    careful,
    look::{self, BLUE, QUIET, ROOM, TEXT, WIDTH, bold, medium, white},
    menu::{self, Choice},
    motion, notice, paint,
    platform::{self, Event, Window},
    pull,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use swap::{
    NAME, TITLE, bring, drive, guard,
    icons::Icon,
    keys,
    order::{self, Seen},
    prefs::{CLEARS, LOCKS, Prefs, Sort, Then},
    sounds::{self, Sound, Volume},
    steam,
    switch::{self, Fail, Job, Stage},
    vault::{self, Account, Contents, Lock, OpenError, Secret},
};
use zeroize::{Zeroize, Zeroizing};

mod card;
mod chooser;
mod confirm_page;
mod door;
#[cfg(feature = "film")]
mod film;
mod list;
mod local;
mod panes;
mod parts;
#[cfg(test)]
mod monkey_tests;
#[cfg(test)]
mod pictures;
mod popup_page;
mod settings;
#[cfg(test)]
mod tests;

use local::{Local, Source};
use list::part;
use parts::*;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What each version brought. The newest is on the About page.
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const MARGIN: f32 = 8.0;
/// Between two looks at whether someone else signed in or started a game, while this is open.
const LOOKS: Duration = Duration::from_secs(3);
pub const SETTINGS: Vec2 = vec2(860.0, 580.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Main,
    Menu,
    /// What the new version brings.
    News,
}

/// An account on its way in.
struct Run {
    id: String,
    title: String,
    stage: Stage,
    stop: Arc<AtomicBool>,
    news: mpsc::Receiver<News>,
}

enum News {
    Stage(Stage),
    Done(Result<Option<u32>, Fail>),
}

/// Why nothing happened yet, or any more.
#[derive(Clone, Debug, PartialEq)]
enum Halt {
    /// This game would be closed. It may have no name.
    Playing(String),
    Failed(Fail),
}

struct Toast {
    words: String,
    bad: bool,
    since: Instant,
}

/// An account as a page shows it.
#[derive(Clone)]
struct Person {
    id: String,
    title: String,
    /// What Steam calls them, if that isn't what they're called here.
    steam: Option<String>,
    /// What they sign in with, unless that's all there is to call them.
    login: Option<String>,
    favourite: bool,
    /// When it was last used, by the clock on the wall. 0 if never.
    time: u64,
    code: Option<String>,
    /// Nobody knows of a recovery code.
    bare: bool,
    colour: Color32,
}

pub struct App {
    ctx: egui::Context,
    window: Window,
    folder: PathBuf,
    source: Option<Source>,
    events: mpsc::Receiver<Event>,
    prefs: Prefs,
    /// There are choices on disk that couldn't be read yet. Until then nothing is saved over them.
    unread: bool,
    contents: Contents,
    /// None while it's locked.
    lock: Option<Lock>,
    door: door::Door,
    /// The last time anyone did something here.
    active: Instant,

    page: Page,
    settings: Option<settings::Settings>,
    list: list::List,
    local: Local,
    looking: Option<mpsc::Receiver<Local>>,
    /// What look-ups have read, for the next one. Another one takes its place on locking, so one that's still going leaves nothing here.
    shelf: Arc<Mutex<local::Shelf>>,
    looked: Instant,
    /// Each with the picture it was made of. Held on to like this, no other one gets the same place in memory.
    faces: HashMap<(String, u32), (Weak<image::RgbaImage>, TextureHandle)>,

    run: Option<Run>,
    halt: Option<(String, Halt)>,
    /// When what's under the pointer last became something else by being pressed.
    turned: f64,
    /// What came of a switch that ended while this was locked: who, their number, and when.
    owed: Option<(String, Option<u64>, u64)>,

    waiting: confirm_page::Waiting,

    copied: Option<(String, Instant)>,
    /// What copies a secret, which tests keep away from the real clipboard.
    copy: Box<dyn Fn(&str, u64) -> Result<(), String>>,
    /// The same for sounds.
    play: Box<dyn Fn(&'static [u8])>,
    /// And for what Windows says at the corner of the screen: about what, and what.
    notify: Box<dyn Fn(String, String)>,
    /// And for the card by the clock: whose it is, and what it says, or nothing if it has to go.
    card: Box<dyn Fn(&str, Option<card::Told>)>,
    /// Whether screenshots leave the cards out, and whether they come and go without moving.
    cards_like: Box<dyn Fn(bool, bool)>,
    /// And for where Steam is.
    find: fn() -> Option<Source>,
    /// And for choosing files.
    ask: chooser::Ask,
    chooser: Option<chooser::Chooser>,
    /// Whether a window for choosing files is still there, also one that nobody waits for any more.
    choosing: Arc<AtomicBool>,
    toast: Option<Toast>,
    along: bool,
    /// Whoever was there before is to be signed in once it's known who's there now.
    back: bool,
    /// How many confirmations there are is to be asked once it's known who's there now.
    count: bool,
    /// The keys Windows was asked for last.
    asked: Option<(u32, u32)>,

    /// How high the popup can be, in the screen's own dots.
    free: i32,
    unseen: bool,
    hushed: bool,
    open: bool,
    opened: Instant,
    had_focus: bool,
    size: Vec2,
    /// What the popup shows, to tell when that becomes something else.
    scene: u8,
    updates: renew::Updates,
    /// It has let go of everything for a new version that's starting.
    lent: bool,
    /// Whether the icon was pressed somewhere else than what's written down.
    elsewhere: bool,
    /// For tests and pictures: the time it is.
    frozen: Option<u64>,
}

/// The arrows on their own, for the bar.
fn tray_picture() -> platform::Picture {
    let size = platform::icon_size();
    let near = |x: f32, y: f32, a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (x - a.0 - t * dx).hypot(y - a.1 - t * dy) <= 1.05
    };
    let dots = (0..size * size).flat_map(|i| {
        let mut sum = [0u32; 4];
        for part in 0..64 {
            let at = |whole: usize, part: usize| (whole as f32 + (part as f32 + 0.5) / 8.0) / size as f32 * 16.0;
            let (x, y) = (at(i % size, part % 8), at(i / size, part / 8));
            let ink = if near(x, y, (2.0, 5.6), (14.0, 5.6)) || near(x, y, (14.0, 5.6), (10.8, 2.4)) {
                [255, 255, 255]
            } else if near(x, y, (14.0, 10.4), (2.0, 10.4)) || near(x, y, (2.0, 10.4), (5.2, 13.6)) {
                [0x9A, 0x8C, 0xFF]
            } else {
                continue;
            };
            (0..3).for_each(|c| sum[c] += ink[c]);
            sum[3] += 1;
        }
        let whole = |c: usize| (sum[c] / sum[3].max(1)) as u8;
        [whole(0), whole(1), whole(2), (sum[3] * 255 / 64) as u8]
    });
    platform::Picture { size, dots: dots.collect() }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, quietly: bool) -> Self {
        look::style(&cc.egui_ctx);
        let window = Window::of(cc);
        let (tell, events) = mpsc::channel();
        #[cfg(not(feature = "film"))]
        let (folder, source) = (platform::data_folder(), Source::find());
        #[cfg(feature = "film")]
        let (folder, source) = { let (folder, source) = film::set(); (folder, Some(source)) };
        let mut app = Self::with(cc.egui_ctx.clone(), window, folder, source, events);
        // The filmed one leaves the clipboard alone, and keeps to its own Steam.
        #[cfg(not(feature = "film"))]
        {
            app.copy = Box::new(careful::copy_secret);
            app.find = Source::find;
        }
        app.play = Box::new(platform::play);
        app.ask = Arc::new(chooser::ask);
        app.card = card::on_screen();
        app.cards_like = Box::new(popup::card::like);
        app.notify = Box::new(|title, words| platform::notify(tray_picture(), title, words));
        // The filmed one isn't the one to replace.
        #[cfg(not(feature = "film"))]
        {
            app.updates = notice::begin(&cc.egui_ctx, NAME, VERSION, &["settings.json", "accounts.dat"]);
        }
        pull::remember(&platform::data_folder());
        platform::set_anchor(app.prefs.anchor);
        platform::set_icon(tray_picture(), NAME.into());
        window.hide_from_capture(app.prefs.hidden);
        app.settle_cards();
        app.ask_for_keys();
        // What's typed is kept before it stops, should another start of it or Windows ask for that.
        let (tell_quit, quit_waker) = (tell.clone(), cc.egui_ctx.clone());
        popup::ending::before_leaving(move || {
            let _ = tell_quit.send(Event::Quit);
            quit_waker.request_repaint();
            // Should the app not get to it, it still stops.
            std::thread::sleep(Duration::from_secs(2));
        });
        let waker = cc.egui_ctx.clone();
        platform::start_shell(window, move |event| {
            let _ = tell.send(event);
            waker.request_repaint();
        });
        if quietly {
            app.hushed = true;
            window.hide_once_drawn();
        } else {
            motion::settle(!app.prefs.moving);
            (app.unseen, app.open) = (false, true);
            app.free = platform::free_height();
            app.along = platform::starts_with_windows();
            app.asks_again();
            motion::begin(&cc.egui_ctx, opening());
            // Windows may have given the focus to nobody.
            platform::watch();
        }
        app
    }

    fn with(ctx: egui::Context, window: Window, folder: PathBuf, source: Option<Source>, events: mpsc::Receiver<Event>) -> Self {
        let prefs = Prefs::look(&folder.join("settings.json"));
        let door = door::Door::at(&folder);
        Self {
            updates: notice::asleep(NAME, VERSION, &folder),
            lent: false,
            elsewhere: false,
            ctx,
            window,
            folder,
            source,
            events,
            unread: prefs.is_none(),
            prefs: prefs.unwrap_or_default(),
            contents: Contents::default(),
            lock: None,
            door,
            active: Instant::now(),
            page: Page::Main,
            settings: None,
            list: list::List::default(),
            local: Local::default(),
            looking: None,
            shelf: Default::default(),
            looked: Instant::now(),
            faces: HashMap::new(),
            run: None,
            halt: None,
            turned: f64::NEG_INFINITY,
            owed: None,
            waiting: Default::default(),
            copied: None,
            copy: Box::new(|_, _| Ok(())),
            play: Box::new(|_| {}),
            notify: Box::new(|_, _| {}),
            card: Box::new(|_, _| {}),
            cards_like: Box::new(|_, _| {}),
            find: || None,
            ask: Arc::new(|_, _| Vec::new()),
            chooser: None,
            choosing: Default::default(),
            toast: None,
            along: false,
            back: false,
            count: false,
            asked: None,
            free: i32::MAX,
            unseen: true,
            hushed: false,
            open: false,
            opened: Instant::now(),
            had_focus: false,
            size: Vec2::ZERO,
            scene: 0,
            frozen: None,
        }
    }

    // ------------------------------------------------------------ time

    fn now(&self) -> u64 {
        self.frozen.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs())
    }

    /// By the clock on the wall.
    fn local(&self, at: u64) -> u64 {
        if self.frozen.is_some() || at == 0 { at } else { at.saturating_add_signed(careful::ahead_of_utc(at)) }
    }

    // ------------------------------------------------------------ what comes in from outside

    /// Whether the card that asks about new versions is there this time.
    fn asks_again(&self) {
        notice::opened(&self.ctx, &self.updates, (!cfg!(test)).then(platform::room));
    }

    /// It waits while the first password is being chosen.
    fn has_room(&self) -> bool {
        self.page == Page::Main && !(self.lock.is_none() && self.door.first) && self.settings.is_none()
    }

    /// How much higher the window is for it, over a popup that's this high.
    fn above(&self, high: f32) -> f32 {
        if self.has_room() { notice::extra(&self.ctx, high - 2.0 * ROOM) } else { 0.0 }
    }

    fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            // The wheel leads to the settings as the menu does, without showing that.
            let wheel = event == Event::Middle && !self.prefs.wheel;
            if wheel && self.settings.is_some() {
                continue;
            }
            let event = if wheel { Event::Opened { menu: true } } else { event };
            match event {
                Event::Opened { menu } => {
                    // A right-click on the icon opens the menu in their place.
                    if self.settings.is_some() {
                        self.leave_settings();
                    }
                    self.read_prefs();
                    // Whoever opens it sees how many there are.
                    self.no_cards();
                    motion::settle(!self.prefs.moving);
                    self.page = if menu { Page::Menu } else { Page::Main };
                    self.list.start(&self.ctx);
                    self.free = platform::free_height();
                    // If it closed with a button or a key held down, nobody heard it being let go.
                    self.ctx.input_mut(|i| {
                        i.pointer = Default::default();
                        i.keys_down.clear();
                    });
                    self.ctx.memory_mut(|m| m.stop_text_input());
                    (self.hushed, self.unseen, self.open, self.toast) = (false, true, true, None);
                    (self.opened, self.had_focus) = (Instant::now(), false);
                    self.count = !menu;
                    // What failed was there to be read the last time.
                    if self.run.is_none() && self.halt.as_ref().is_some_and(|(_, halt)| matches!(halt, Halt::Playing(_))) {
                        self.halt = None;
                    }
                    if self.lock_is_due() {
                        self.lock_up();
                    }
                    self.door.start(&self.folder);
                    self.along = platform::starts_with_windows();
                    self.look_up();
                    self.asks_again();
                    // Written down once it closes: saving takes a moment, and the popup would come that much later.
                    let here = platform::anchor();
                    self.elsewhere |= self.prefs.anchor != here;
                    self.prefs.anchor = here;
                }
                Event::Shown => {
                    self.unseen = false;
                    motion::begin(&self.ctx, opening());
                    motion::begin(&self.ctx, rows_in());
                }
                Event::Beside if self.settings.is_some() => {}
                // There's something to watch here. Whoever clicks beside it after that still closes it.
                Event::Beside if self.run.is_some() => platform::watch(),
                Event::Beside => self.close(),
                Event::Closed => {
                    self.put_away();
                    self.keep_place();
                }
                // Whoever asked for that in the settings goes back to the last account with it.
                Event::Middle => {
                    if self.settings.is_none() && self.run.is_none() {
                        self.back = true;
                        platform::show_popup();
                    }
                }
                Event::Refused => {
                    // While starting it may be a matter of time, so then they're only asked for again when the settings open.
                    if self.settings.is_some() {
                        (self.prefs.shortcut, self.asked) = (None, None);
                        self.keep_prefs();
                        self.say_bad("Another app has those keys");
                    }
                }
                Event::Locked => self.lock_up(),
                Event::Quit => self.quit(),
                Event::Due => {
                    if self.lock_is_due() {
                        self.lock_up();
                    } else {
                        self.keep_watch();
                        self.watch_time();
                    }
                }
            }
            if wheel {
                self.open_settings(settings::Section::Accounts);
            }
        }
        self.take_news();
        self.take_words();
        self.take_door();
        self.take_chosen();
        if let Some(local) = self.looking.as_ref().and_then(|looking| looking.try_recv().ok()) {
            self.looking = None;
            self.take_look(local);
        }
        self.ask_for_keys();
    }

    /// What was looked up, and what waited for that.
    fn take_look(&mut self, local: Local) {
        self.take_local(local);
        self.swap_back();
        if self.lock.is_some() && std::mem::take(&mut self.count) {
            self.glance();
        }
    }

    /// While other keys are being listened for, the old ones have to come here too.
    fn ask_for_keys(&mut self) {
        let wanted = self.prefs.shortcut.filter(|_| !self.lent && !self.settings.as_ref().is_some_and(settings::Settings::listening));
        if wanted != self.asked {
            self.asked = wanted;
            platform::set_shortcut(wanted);
        }
    }

    /// Steam may be installed or moved while this runs, or be on a drive that comes up later.
    fn find_steam(&mut self) {
        // The old one may still be there after it was copied elsewhere.
        if let Some(found) = (self.find)() {
            self.source = Some(found);
        } else if !self.source.as_ref().is_some_and(Source::is_there) {
            self.source = None;
        }
    }

    /// Looks up on another thread what Steam knows about everyone.
    fn look_up(&mut self) {
        self.find_steam();
        self.looked = Instant::now();
        let Some(source) = self.source.clone().filter(|_| self.lock.is_some()) else { return };
        let asked = local::asked(&self.contents.accounts);
        let (send, receive) = mpsc::channel();
        let (ctx, shelf) = (self.ctx.clone(), self.shelf.clone());
        std::thread::spawn(move || {
            // Should one have broken off halfway, what it had read by then is still right.
            let local = local::look(&source, &asked, &mut shelf.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
            let _ = send.send(local);
            ctx.request_repaint();
        });
        self.looking = Some(receive);
    }

    fn take_local(&mut self, local: Local) {
        if self.lock.is_none() {
            return;
        }
        self.local = local;
        // What they're called and which number they have is kept, for when Steam has forgotten them.
        let facts = &self.local.facts;
        let news = |a: &Account| facts.get(&a.id).filter(|fact| !fact.persona.is_empty() && fact.persona != a.persona || fact.steam.is_some() && a.steam.is_none()).cloned();
        if self.contents.accounts.iter().any(|a| news(a).is_some()) {
            let found: Vec<_> = self.contents.accounts.iter().map(news).collect();
            self.change(|contents| {
                for (account, fact) in contents.accounts.iter_mut().zip(found) {
                    if let Some(fact) = fact {
                        account.steam = account.steam.or(fact.steam);
                        if !fact.persona.is_empty() {
                            account.persona = fact.persona;
                        }
                    }
                }
            });
        }
    }

    /// Goes back to who was there before, the way the wheel on the icon asks for.
    fn swap_back(&mut self) {
        if !std::mem::take(&mut self.back) || self.run.is_some() {
            return;
        }
        let here = self.current().map(|a| a.id.clone());
        let others = self.contents.accounts.iter().filter(|a| Some(&a.id) != here.as_ref());
        let last = others.map(|a| (self.seen(a).used, &a.id)).filter(|(used, _)| *used > 0).max().map(|(_, id)| id.clone());
        if let Some(id) = last {
            self.switch_to(&id, false, false);
        }
    }

    /// Someone may sign in or start a game while this is open.
    fn keep_up(&mut self) {
        if self.looking.is_some() || self.run.is_some() || self.frozen.is_some() || self.looked.elapsed() < LOOKS {
            return;
        }
        self.looked = Instant::now();
        let Some(source) = &self.source else { return };
        let (signed_in, playing) = source.state();
        if signed_in != self.local.signed_in || playing != self.local.playing.as_ref().map(|(app, _)| *app) {
            self.look_up();
        }
    }

    // ------------------------------------------------------------ the store

    /// Changes what's in the store and saves it. If that can't be done nothing has changed.
    fn change(&mut self, how: impl FnOnce(&mut Contents)) -> bool {
        // A new version that's starting has the files to itself.
        if self.lent {
            return false;
        }
        let at = self.local(self.now());
        let Some(lock) = &mut self.lock else { return false };
        let mut next = self.contents.clone();
        how(&mut next);
        match vault::save(&self.folder, &mut next, lock, at) {
            Ok(()) => {
                self.contents = next;
                true
            }
            Err(why) => {
                self.say_bad(format!("Not saved. {why}"));
                false
            }
        }
    }

    /// Another program had the choices to itself when this started. What was chosen since goes on top of them.
    fn read_prefs(&mut self) {
        if !self.unread {
            return;
        }
        let Some(there) = Prefs::look(&self.folder.join("settings.json")) else { return };
        (self.prefs, self.unread) = (there.but_for(&self.prefs), false);
        self.window.hide_from_capture(self.prefs.hidden);
        self.settle_cards();
        motion::settle(!self.prefs.moving);
        if platform::anchor().is_none() {
            platform::set_anchor(self.prefs.anchor);
        }
        self.watch_time();
    }

    fn keep_prefs(&mut self) {
        if self.lent {
            return;
        }
        self.read_prefs();
        if self.unread {
            self.say_bad("Not saved. Another program is using the settings");
            return;
        }
        self.elsewhere = false;
        if let Err(why) = self.prefs.save(&self.folder.join("settings.json")) {
            self.say_bad(format!("Not saved. {why}"));
        }
    }

    fn sound(&self, which: Sound) {
        if self.prefs.sounds {
            (self.play)(sounds::wav(which, self.prefs.volume));
        }
    }

    /// Keeps a choice that was just made by hand.
    fn chosen(&mut self) {
        self.keep_prefs();
        self.settle_cards();
        self.sound(Sound::Switch);
    }

    fn say(&mut self, words: impl Into<String>) {
        self.toast = Some(Toast { words: words.into(), bad: false, since: Instant::now() });
    }

    fn say_bad(&mut self, words: impl Into<String>) {
        self.toast = Some(Toast { words: words.into(), bad: true, since: Instant::now() });
    }

    fn limit(&self) -> Duration {
        Duration::from_secs(60 * self.prefs.lock_after)
    }

    fn lock_is_due(&self) -> bool {
        self.lock.is_some() && self.run.is_none() && !self.waiting.answering() && (self.active.elapsed() >= self.limit() || self.prefs.shut && !self.open)
    }

    /// Asks to be told when it may have to lock, or to look what's new. Nothing has to look at the clock until then.
    fn watch_time(&self) {
        if self.lock.is_some() {
            let limit = if self.prefs.shut && !self.open { Duration::ZERO } else { self.limit() };
            let left = limit.saturating_sub(self.active.elapsed()).min(self.next_watch()).max(Duration::from_secs(1));
            platform::wake_in(left.as_millis() as u32 + 200);
        }
    }

    /// Whether a new version can take over: not while someone's being signed in or answered for, nor while something's typed or chosen
    /// that would be lost.
    fn is_free(&self) -> bool {
        let answers = self.waiting.answering() || self.choosing.load(Ordering::Relaxed);
        self.run.is_none() && !answers && !self.door.in_use() && !self.settings.as_ref().is_some_and(settings::Settings::in_use)
    }

    /// Whether this can be replaced without anyone being asked: Kit reads it from the window of the icon.
    fn is_shut(&self) -> bool {
        self.lock.is_none() && !self.open && self.settings.is_none() && self.is_free()
    }

    /// The new version starts locked, and so this one locks before it: nothing's open in two places, and nothing's saved over what the
    /// new one has. It gets the keys as well. If it didn't start, this one goes on, still locked.
    fn lend(&mut self) {
        let starts = self.updates.stage() == renew::Stage::Starting;
        if starts != self.lent {
            self.lent = starts;
            if starts {
                self.lock_up();
            }
            self.ask_for_keys();
        }
    }

    fn lock_up(&mut self) {
        careful::forget_copied();
        self.lock_behind();
    }

    /// What was copied is still wanted, and goes when its own time is up.
    fn lock_behind(&mut self) {
        // It may name someone. What can't be saved now is still told.
        self.toast = None;
        self.keep_nickname();
        // Everything typed or shown goes along.
        self.lock = None;
        self.contents = Contents::default();
        self.local = Local::default();
        (self.looking, self.shelf) = (None, Default::default());
        self.chooser = None;
        self.faces.clear();
        self.copied = None;
        self.list.start(&self.ctx);
        if let Some(settings) = &mut self.settings {
            settings.forget(&self.ctx);
        }
        self.halt = None;
        // They name someone.
        self.no_cards();
        self.waiting.forget();
        self.door.shut(&self.ctx);
        self.door.start(&self.folder);
        self.ctx.request_repaint();
    }

    fn unlocked(&mut self, contents: Contents, lock: Lock, local: Option<Local>) {
        (self.contents, self.lock, self.active) = (contents, Some(lock), Instant::now());
        if let Some((id, steam, at)) = self.owed.take() {
            self.arrived(&id, steam, at);
        }
        self.sound(Sound::Open);
        motion::begin(&self.ctx, rows_in());
        match local {
            Some(local) => {
                self.looked = Instant::now();
                self.take_look(local);
            }
            None => self.look_up(),
        }
        self.watch_time();
        if self.settings.as_ref().is_some_and(|settings| settings.section == settings::Section::Confirmations) {
            self.open_waiting(None);
        }
    }

    // ------------------------------------------------------------ switching

    fn account(&self, id: &str) -> Option<&Account> {
        self.contents.accounts.iter().find(|a| a.id == id)
    }

    /// Who's signed in, if that's one of these.
    fn current(&self) -> Option<&Account> {
        self.by_steam(steam::long(self.local.signed_in?))
    }

    /// Whoever of these goes by this number.
    fn by_steam(&self, id: u64) -> Option<&Account> {
        self.contents.accounts.iter().find(|a| a.steam.or_else(|| self.local.facts.get(&a.id)?.steam) == Some(id))
    }

    /// What a press brought up is something else than what was pressed.
    fn turn(&mut self) {
        self.turned = self.ctx.input(|i| i.time);
    }

    /// Whether that has been there for long enough to be meant. The second click of a double click isn't an answer.
    fn calm(&self) -> bool {
        self.ctx.input(|i| i.time) - self.turned > confirm_page::CALM
    }

    /// `sure` if a game may be closed, `force` if Steam may be ended.
    fn switch_to(&mut self, id: &str, sure: bool, force: bool) {
        if self.run.is_some() {
            return;
        }
        let Some(account) = self.account(id).cloned() else { return };
        self.turn();
        self.find_steam();
        let Some(source) = self.source.clone() else {
            self.halt = Some((id.into(), Halt::Failed(Fail::NoSteam)));
            return;
        };
        if !sure && let Some(app) = source.playing() {
            // It may be another one than the last time anyone looked.
            let game = self.local.playing.clone().filter(|(was, _)| *was == app).map(|(_, name)| name).unwrap_or_default();
            self.halt = Some((id.into(), Halt::Playing(game)));
            return;
        }
        let fact = self.local.facts.get(id).cloned().unwrap_or_default();
        let who = account.steam.or(fact.steam);
        let offline = self.offline_for(&source.folder, who.and_then(steam::short));
        let job = Job {
            login: account.login.clone(),
            password: account.password.clone(),
            secret: account.secret.clone(),
            steam: who,
            remembered: fact.remembered,
            stay: self.prefs.stay,
            force,
            offline,
            quiet: self.prefs.quiet,
        };
        let (send, news) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (ctx, halt) = (self.ctx.clone(), stop.clone());
        std::thread::spawn(move || {
            let tell = |news| {
                let _ = send.send(news);
                ctx.request_repaint();
            };
            let mut say = |stage| tell(News::Stage(stage));
            let end = if source.made_up {
                switch::run(&job, &mut local::Pretend::new(&source.folder), &halt, &mut say)
            } else {
                match drive::Steam::new(&source.folder) {
                    Ok(mut steam) => switch::run(&job, &mut steam, &halt, &mut say),
                    Err(why) => Err(Fail::Other(why)),
                }
            };
            // Whoever was typed in has no number yet, and mustn't get the one of somebody else who was chosen in Steam meanwhile.
            let other = |who: u32| steam::read_users(&source.folder).iter().any(|user| user.id == steam::long(who) && !user.login.eq_ignore_ascii_case(&job.login));
            let end = match end {
                Ok(Some(who)) if job.steam.is_none() && other(who) => Err(Fail::WrongAccount),
                end => end,
            };
            tell(News::Done(end));
        });
        self.halt = None;
        self.list.close_search(&self.ctx);
        self.run = Some(Run { id: id.into(), title: account.title().into(), stage: Stage::Closing, stop, news });
    }

    /// What to do about an account appearing offline. Someone who chose that in Steam itself keeps it.
    fn offline_for(&mut self, folder: &Path, who: Option<u32>) -> Option<bool> {
        let who = who?;
        if self.prefs.appear_offline {
            if self.prefs.made_offline.as_ref().is_some_and(|made| !made.contains(&who)) && !steam::is_offline(folder, who) {
                self.prefs.made_offline.get_or_insert_default().push(who);
                self.keep_prefs();
            }
            return Some(true);
        }
        self.prefs.made_offline.as_ref().is_none_or(|made| made.contains(&who)).then_some(false)
    }

    /// Someone's signed in, and may choose it in Steam themselves from now on.
    fn back_online(&mut self, who: u32) {
        if !self.prefs.appear_offline && let Some(made) = &mut self.prefs.made_offline && made.contains(&who) {
            made.retain(|one| *one != who);
            self.keep_prefs();
        }
    }

    fn take_news(&mut self) {
        let Some(run) = &mut self.run else { return };
        let mut end = None;
        loop {
            match run.news.try_recv() {
                Ok(News::Stage(stage)) => run.stage = stage,
                Ok(News::Done(what)) => end = Some(what),
                Err(mpsc::TryRecvError::Empty) => break,
                // It never got to say how it ended.
                Err(mpsc::TryRecvError::Disconnected) => {
                    end = end.or(Some(Err(Fail::Other("Something went wrong".into()))));
                    break;
                }
            }
        }
        let Some(end) = end else { return };
        let Run { id, title, .. } = self.run.take().expect("it was there just now");
        // Time spent waiting for Steam isn't time spent away.
        self.active = Instant::now();
        self.watch_time();
        match end {
            Ok(who) => {
                self.sound(Sound::Done);
                if let Some(who) = who { self.back_online(who) }
                motion::begin(&self.ctx, landed());
                if self.prefs.tell_after {
                    (self.notify)(title, "Signed in".into());
                }
                if let Some((source, page)) = self.source.as_ref().filter(|s| !s.made_up).zip(self.prefs.then.page()) {
                    drive::show_page(&source.folder, page);
                }
                if self.prefs.close_after && self.open && self.settings.is_none() {
                    self.close();
                }
                let (steam, at) = (who.map(steam::long), self.now());
                if self.lock.is_some() {
                    self.arrived(&id, steam, at);
                    self.local.signed_in = who.or(self.local.signed_in);
                    self.local.playing = None;
                } else {
                    self.owed = Some((id, steam, at));
                }
            }
            Err(Fail::Cancelled) => {}
            Err(fail) => {
                self.sound(Sound::Wrong);
                // The popup closes by itself now if Steam has the focus, and the settings may be behind it or show something else.
                let there = self.lock.is_some() && self.settings.as_ref().is_none_or(|settings| settings.shows(&id));
                if !(there && self.in_front()) {
                    (self.notify)(title, says(&fail));
                }
                self.halt = Some((id, Halt::Failed(fail)));
                self.turn();
            }
        }
        // It may have been closed in the meantime.
        if self.prefs.shut && self.lock_is_due() {
            self.lock_behind();
        }
        self.look_up();
    }

    /// Whether someone can be looking at this.
    fn in_front(&self) -> bool {
        self.open && self.ctx.input(|i| i.viewport().focused == Some(true))
    }

    fn arrived(&mut self, id: &str, steam: Option<u64>, at: u64) {
        self.change(|contents| {
            if let Some(account) = contents.accounts.iter_mut().find(|a| a.id == id) {
                account.steam = account.steam.or(steam);
                account.used = account.used.max(at);
            }
        });
    }

    fn cancel(&mut self) {
        if let Some(run) = &self.run {
            run.stop.store(true, Ordering::Relaxed);
        }
    }

    // ------------------------------------------------------------ what the pages show

    fn person(&self, account: &Account) -> Person {
        let fact = self.local.facts.get(&account.id);
        Person {
            id: account.id.clone(),
            title: account.title().into(),
            steam: [&account.persona, &account.login].into_iter().find(|name| !name.is_empty()).filter(|name| *name != account.title()).cloned(),
            login: Some(&account.login).filter(|login| !login.is_empty() && *login != account.title()).cloned(),
            favourite: account.favourite,
            time: self.local(self.seen(account).used),
            code: guard::code(&account.secret, self.now()),
            bare: account.lacks_recovery(),
            colour: fact.and_then(|f| f.colour).unwrap_or_else(|| own_colour(account.title())),
        }
    }

    fn seen(&self, account: &Account) -> Seen {
        let fact = self.local.facts.get(&account.id);
        Seen { used: account.used.max(fact.map_or(0, |f| f.time)), played: fact.map_or(0, |f| f.minutes) }
    }

    fn sorted(&self, search: &str) -> Vec<usize> {
        order::sorted(&self.contents.accounts, |a| self.seen(a), self.prefs.sort, self.prefs.favourites_first, search)
    }

    /// Someone's picture, or their first letter.
    fn face(&mut self, painter: &Painter, rect: Rect, radius: f32, person: &Person, ink: f32) {
        let picture = self.local.facts.get(&person.id).and_then(|f| f.face.clone());
        match picture {
            Some(picture) => {
                let texture = self.texture(painter.ctx(), &person.id, &picture, rect.width());
                cover(painter, rect, round(radius), &texture, Color32::WHITE.gamma_multiply(ink));
            }
            None => {
                let mut painter = painter.clone();
                painter.multiply_opacity(ink);
                letter(&painter, rect, radius, &person.title, person.colour);
            }
        }
    }

    /// Made once for each size.
    fn texture(&mut self, ctx: &egui::Context, name: &str, picture: &Arc<image::RgbaImage>, wide: f32) -> TextureHandle {
        let across = (wide * ctx.pixels_per_point()).round().max(1.0) as u32;
        let key = (name.to_owned(), across);
        if let Some((was, texture)) = self.faces.get(&key)
            && was.as_ptr() == Arc::as_ptr(picture)
        {
            return texture.clone();
        }
        let high = (across * picture.height()).div_ceil(picture.width().max(1)).max(1);
        let small = image::imageops::resize(&**picture, across, high, image::imageops::FilterType::Triangle);
        let dots = egui::ColorImage::from_rgba_unmultiplied([across as usize, high as usize], small.as_raw());
        let texture = ctx.load_texture(name, dots, egui::TextureOptions::LINEAR);
        self.faces.insert(key, (Arc::downgrade(picture), texture.clone()));
        texture
    }

    fn copy(&mut self, what: &str, secret: &str) {
        match (self.copy)(secret, self.prefs.clear_after) {
            Ok(()) => {
                self.copied = Some((what.into(), Instant::now()));
                self.sound(Sound::Copy);
            }
            Err(why) => self.say_bad(format!("Not copied: {why}")),
        }
    }

    /// Whether this was copied a moment ago.
    fn just_copied(&self, what: &str) -> bool {
        const LONG: Duration = Duration::from_millis(1300);
        let left = self.copied.as_ref().filter(|(which, _)| which == what).and_then(|(_, at)| LONG.checked_sub(at.elapsed()));
        if let Some(left) = left {
            self.ctx.request_repaint_after(left);
        }
        left.is_some_and(|left| !left.is_zero())
    }

    // ------------------------------------------------------------ a frame

    /// The bar and Alt + F4 can ask any window to close. That's for the window: the program goes on.
    fn asked_to_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close();
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        // Held down, a key would press whatever comes up next as well.
        ui.input_mut(|i| i.events.retain(|event| !matches!(event, egui::Event::Key { key: Key::Enter | Key::Space | Key::Escape, repeat: true, .. })));
        self.draw_all(ui);
        self.copy_from_boxes(ui.ctx());
        platform::say_free(self.is_shut());
    }

    /// Ctrl + C and Ctrl + X in a box. A password can be seen in one, so it goes the way of every other secret: kept out of clipboard
    /// history, and cleared again.
    fn copy_from_boxes(&mut self, ctx: &egui::Context) {
        let mut texts = Vec::new();
        ctx.output_mut(|out| out.commands.retain_mut(|command| {
            let egui::OutputCommand::CopyText(text) = command else { return true };
            texts.push(Zeroizing::new(std::mem::take(text)));
            false
        }));
        if let Some(text) = texts.pop().filter(|text| !text.is_empty()) {
            self.copy("from a box", &text);
        }
    }

    fn draw_all(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        notice::drawn(&ctx);
        pull::begin(&ctx, popup_page::WIDEST);
        if !self.is_pulled() {
            pull::plain();
        }
        if ctx.input(|i| !i.events.is_empty()) {
            self.active = Instant::now();
        }
        if self.open {
            self.keep_up();
            if self.lock.is_some() && self.run.is_none() {
                match &self.settings {
                    None => next_second(&ctx),
                    // Who's signed in is marked there. A code that's shown asks for more itself.
                    Some(settings) if settings.section == settings::Section::Accounts => ctx.request_repaint_after(LOOKS + Duration::from_millis(50)),
                    // These stay as they are until something happens.
                    Some(_) => {}
                }
            }
        }
        if self.settings.is_some() {
            self.draw_settings(ui);
            if self.settings.is_some() {
                let size = (SETTINGS * ctx.pixels_per_point()).round();
                self.window.centre((size.x as i32, size.y as i32));
            }
            return;
        }
        let whole = self.whole();
        // The window is as high as it needs to be at once, and what's seen in it grows or shrinks to that.
        if self.unseen || pull::busy() {
            motion::jump(&ctx, tall(), whole.y);
        }
        let high = motion::near(&ctx, motion::follow(&ctx, tall(), whole.y, motion::SMOOTH));
        let frame = ctx.content_rect();
        let above = self.above(high);
        let top = if self.unseen || platform::hangs() { 0.0 } else { frame.bottom() - high - above };
        let window = vec2(whole.x, high + above);
        let all = Rect::from_min_size(pull::corner(&ctx, window).unwrap_or(pos2(menu::across(&ctx, whole.x), top)), window).shrink(ROOM);
        let sheet = notice::beside(&ctx, all, above);
        let asks = notice::card_at(&ctx, all).filter(|_| self.has_room());
        let scene = self.scene();
        if std::mem::replace(&mut self.scene, scene) != scene && !self.unseen {
            motion::begin(&ctx, changed());
        }
        // Before the input is looked at, as this may ask the context something too.
        let pulls = self.limits().is_some();
        let (focused, escape, beside) = ctx.input(|i| {
            let beside = i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !sheet.contains(at) && !(self.page == Page::Main && (notice::on_badge(&self.updates, sheet, at) || pulls && pull::holds(i, sheet, at))) && !asks.is_some_and(|card| card.contains(at)));
            (i.viewport().focused == Some(true), i.key_pressed(Key::Escape), beside)
        });
        let left = !focused && self.had_focus && self.opened.elapsed() > Duration::from_millis(250);
        if focused && !self.had_focus {
            self.had_focus = true;
            platform::has_focus();
        }
        // Steam comes to the front while it's being signed in to, and there's something to watch here.
        let left = left && self.run.is_none();
        // A search that's out of sight has nothing to close.
        let back = escape && self.page == Page::News;
        if back {
            self.page = Page::Main;
        }
        let gone = if back || escape && scene == 5 && self.list.escape(&ctx) { false } else { escape || beside || left };
        if gone {
            self.close();
        } else if !focused && self.had_focus && self.run.is_none() {
            ctx.request_repaint_after(Duration::from_millis(260).saturating_sub(self.opened.elapsed()));
        }
        let open = if self.unseen { 0.0 } else { motion::run(&ctx, opening(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH)) };
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let up = vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - open)));
            let (sheet, all) = (sheet.translate(up), all.translate(up));
            ui.multiply_opacity(open);
            look::sheet(ui.painter(), sheet);
            let fresh = motion::run(ui.ctx(), changed(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH));
            let seen = sheet;
            let sheet = Rect::from_min_size(sheet.min + vec2(0.0, motion::near(ui.ctx(), 5.0 * (1.0 - fresh))), whole - Vec2::splat(2.0 * ROOM));
            let page = self.page;
            {
                let ui = &mut part(ui, seen);
                ui.multiply_opacity(fresh);
                match page {
                    Page::Menu => self.menu(ui, sheet),
                    Page::Main if self.lock.is_none() => self.draw_door(ui, sheet),
                    Page::Main => self.main(ui, sheet),
                    Page::News => {
                        if !notice::page(ui, sheet, &self.updates, NAME, mark) {
                            self.page = Page::Main;
                        }
                    }
                }
                self.draw_toast(ui, seen);
            }
            // Half of it is outside.
            if page == Page::Main && self.settings.is_none() && notice::badge(ui, seen, &self.updates) {
                self.page = Page::News;
            }
            if page == Page::Main && self.page == Page::Main && self.settings.is_none()
                && let Some(limits) = self.limits()
            {
                pull::edges(ui, seen, limits, |at| notice::on_badge(&self.updates, seen, at));
            }
            if page == Page::Main && self.has_room()
                && let Some(answer) = notice::ask(ui, all, NAME, mark)
            {
                self.updates.answer(answer);
            }
        });
        if self.settings.is_some() {
            // It becomes another window from the next frame on.
            return;
        }
        let size = if gone { whole } else { self.whole() };
        let size = size + vec2(0.0, self.above(size.y));
        let mut size = (size * ctx.pixels_per_point()).round();
        // What was pressed just now may have made it smaller already.
        if high > self.whole().y && !gone {
            // Not before it's as small as that.
            size.y = size.y.max(self.size.y);
        }
        if size != self.size {
            self.size = size;
            ctx.request_repaint();
        }
        if !self.hushed {
            pull::place(self.window, (size.x as i32, size.y as i32));
        }
    }

    fn scene(&self) -> u8 {
        match self.page {
            Page::Menu => 1,
            Page::News => 6,
            Page::Main if self.lock.is_none() => 2,
            Page::Main if self.run.is_some() => 3,
            Page::Main if self.halt.is_some() => 4,
            Page::Main => 5,
        }
    }

    fn draw_toast(&mut self, ui: &egui::Ui, area: Rect) {
        let Some(toast) = &self.toast else { return };
        // A longer one takes longer to read.
        let long = if toast.bad { 5.0 } else if toast.words.chars().count() > 30 { 3.2 } else { 1.8 };
        let gone = toast.since.elapsed().as_secs_f32();
        if gone > long {
            self.toast = None;
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs_f32((long - 0.2 - gone).max(0.016)));
        let there = if motion::calm() { 1.0 } else { motion::ease(gone / 0.14).min((long - gone) / 0.2).clamp(0.0, 1.0) };
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let ink = if toast.bad { WARM } else { TEXT };
        let mut job = egui::text::LayoutJob::simple(toast.words.clone(), bold(13.0), ink, area.width() - 56.0);
        job.halign = egui::Align::Center;
        let galley = painter.layout_job(job);
        let size = galley.size() + vec2(30.0, 17.0);
        let rect = Rect::from_center_size(pos2(area.center().x, area.bottom() - 14.0 - size.y / 2.0 + 4.0 * (1.0 - there)), size);
        painter.add(look::SHADOW.as_shape(rect, round(12.0)));
        painter.rect(rect, round(12.0), RAISED, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        painter.galley(pos2(rect.center().x, rect.center().y - galley.size().y / 2.0), galley, ink);
    }

    fn close(&mut self) {
        pull::let_go();
        if self.settings.is_some() {
            self.leave_settings();
            self.window.gather();
        } else {
            self.keep_nickname();
            self.chooser = None;
            self.put_away();
            self.window.hide();
        }
        self.keep_place();
    }

    /// Everything about them but the window.
    fn leave_settings(&mut self) {
        self.keep_nickname();
        self.chooser = None;
        self.put_away();
        let Some(mut settings) = self.settings.take() else { return };
        settings.forget(&self.ctx);
        // The popup only needs the faces, and the big pictures were most of it.
        let Self { faces, contents, .. } = self;
        faces.retain(|(name, _), _| contents.accounts.iter().any(|account| account.id == *name));
        self.ask_for_keys();
        self.page = Page::Main;
    }

    fn put_away(&mut self) {
        // Until it hears that it's opened again, or its old size could be taken for the new one.
        self.hushed = true;
        (self.had_focus, self.open) = (false, false);
        self.updates.seen();
        (self.back, self.count) = (false, false);
        self.door.forget(&self.ctx);
        if self.prefs.shut && self.lock_is_due() {
            self.lock_behind();
        }
        self.watch_time();
    }

    /// Where the popup opens the next time, if that has changed.
    fn keep_place(&mut self) {
        if self.elsewhere {
            self.keep_prefs();
        }
    }

    fn open_settings(&mut self, section: settings::Section) {
        self.settings = Some(settings::Settings::at(section));
        // Says so if they were refused before.
        self.asked = None;
        (self.page, self.open, self.toast) = (Page::Main, true, None);
        self.list.start(&self.ctx);
        self.door.start(&self.folder);
        self.window.spread();
        self.size = Vec2::ZERO;
        self.ctx.request_repaint();
    }

    /// Goes to where an account's name and password can be changed.
    fn open_edit(&mut self, id: &str) {
        self.halt = None;
        self.open_settings(settings::Section::Accounts);
        self.edit(id);
    }
}

fn says(fail: &Fail) -> String {
    match fail {
        Fail::WrongPassword => "Wrong password",
        Fail::WrongCode => "Steam didn’t take the code",
        Fail::NeedsPassword => "Needs the password",
        Fail::WontClose => "Steam won’t close",
        Fail::NoSteam => "Steam isn’t installed",
        Fail::WrongAccount => "Someone else got signed in",
        Fail::Slow => "Steam took too long",
        Fail::Cancelled => "Cancelled",
        Fail::Other(why) => why,
    }
    .into()
}

fn stage_says(stage: Stage) -> &'static str {
    match stage {
        Stage::Closing => "Closing Steam",
        Stage::Opening => "Opening Steam",
        Stage::Password => "Entering password",
        Stage::Code => "Entering code",
        Stage::Phone => popup::here("Approve on your phone", "Sign in in Steam’s window"),
    }
}

impl eframe::App for App {
    /// Also runs while the popup is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.asked_to_close(ctx);
        // A new version is taking over, and whatever comes in is for that one.
        if platform::is_aside() {
            return;
        }
        self.take_events();
        let free = self.is_free();
        if free && self.updates.stage() == renew::Stage::Ready {
            // The new version opens its popup in the same place, and has the files to itself from then on.
            self.keep_place();
        }
        notice::tend(&self.updates, NAME, free, self.is_shut());
        self.lend();
        platform::say_free(self.is_shut());
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// Codes change with the clock.
fn next_second(ctx: &egui::Context) {
    let part = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_millis();
    ctx.request_repaint_after(Duration::from_millis(u64::from(1005 - part.min(999))));
}

fn tall() -> Id {
    Id::unique("how high")
}

fn changed() -> Id {
    Id::unique("another scene")
}

fn rows_in() -> Id {
    Id::unique("rows in")
}

/// Someone has just been signed in.
fn landed() -> Id {
    Id::unique("landed")
}

fn opening() -> Id {
    Id::unique("opening")
}

/// How far the wheel turned in this frame, up being more.
fn notches(ctx: &egui::Context) -> f32 {
    ctx.input(|i| {
        let turned = i.events.iter().filter_map(|event| match event {
            egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                egui::MouseWheelUnit::Point => delta.y / 50.0,
                egui::MouseWheelUnit::Line => delta.y,
                egui::MouseWheelUnit::Page => delta.y * 5.0,
            }),
            _ => None,
        });
        turned.sum()
    })
}

/// Takes the wheel out of this frame, so that what's behind a menu stays where it is.
fn take_wheel(ctx: &egui::Context) -> Vec<egui::Event> {
    ctx.input_mut(|i| {
        let (wheel, rest) = std::mem::take(&mut i.events).into_iter().partition(|event| matches!(event, egui::Event::MouseWheel { .. }));
        i.events = rest;
        wheel
    })
}

/// A list or page that may be longer than its room. The wheel moves it over `area`, and it goes along with the keyboard. Gives back how
/// far down it is.
fn roll(ui: &egui::Ui, id: Id, scroll: &mut f32, area: Rect, all: f32, step: f32) -> f32 {
    let more = (all - area.height()).max(0.0);
    if more > 0.0 && ui.rect_contains_pointer(area) {
        *scroll -= notches(ui.ctx()) * step;
    }
    // What has the keyboard, and how far down this was when that was drawn.
    let (ctx, kept) = (ui.ctx(), id.with("keyboard"));
    let (was, at) = ctx.data(|d| d.get_temp::<(Option<Id>, f32)>(kept)).unwrap_or_default();
    let now = ctx.memory(|m| m.focused());
    if now != was
        && let Some(there) = now.and_then(|id| ctx.read_response(id)).filter(|there| !there.interact_rect.is_positive() || area.contains_rect(there.interact_rect)).map(|there| there.rect)
        && area.x_range().contains(there.center().x)
    {
        let (top, bottom) = (there.top() - area.top() + at, there.bottom() - area.top() + at);
        *scroll = scroll.min(top - 8.0).max(bottom + 8.0 - area.height());
    }
    *scroll = scroll.clamp(0.0, more);
    let at = motion::follow(ctx, id, *scroll, motion::QUICK).min(more);
    ctx.data_mut(|d| d.insert_temp(kept, (now, at)));
    at
}

fn scroll_bar(painter: &Painter, area: Rect, all: f32, at: f32) {
    let more = all - area.height();
    if more > 0.5 {
        let track = Rect::from_min_max(pos2(area.right() - 6.0, area.top() + 6.0), pos2(area.right() - 3.0, area.bottom() - 6.0));
        let long = track.height() * area.height() / all;
        painter.rect_filled(Rect::from_min_size(track.min + vec2(0.0, (track.height() - long) * at / more), vec2(3.0, long)), round(2.0), white(46));
    }
}
