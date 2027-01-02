//! The windows without a window: frames are run by hand on a made-up Steam (`tests/steam`), and what's drawn is read back.

use super::*;
use super::pictures::Paper;
use eframe::egui::{Event as E, RawInput, Shape};
use settings::{Section, View};
use std::{cell::RefCell, rc::Rc};

pub const NOW: u64 = 1_798_300_012;
pub const NAMES: [&str; 11] = ["Northwind", "Hollowpine", "Lowtide", "Moonmoth", "Kestrel", "Emberfall", "Farorbit", "Fernway", "Dustline", "Rosewell", "Voltaire"];
/// Made up for these, and for nothing else.
pub const KEYS: [&str; 3] = ["cnOgv/KdpLoP6Nbh0GMkXkPXALQ=", "AAECAwQFBgcICQoLDA0ODxAREhM=", "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA="];

pub struct Screen {
    pub ctx: egui::Context,
    pub app: App,
    tell: mpsc::Sender<Event>,
    time: f64,
    pub texts: Vec<(String, Rect)>,
    pub paper: Paper,
    pub copied: Rc<RefCell<Vec<String>>>,
    /// The sounds that would have been played.
    pub heard: Rc<RefCell<Vec<&'static [u8]>>>,
    delay: Duration,
    /// Whether the window has the focus.
    pub focused: bool,
    /// How much a low screen leaves for the settings.
    pub high: f32,
    folder: PathBuf,
}

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() { copy_all(&entry.path(), &to) } else { _ = std::fs::copy(entry.path(), to).unwrap() }
    }
}

pub fn accounts(many: usize) -> Vec<Account> {
    let account = |(at, name): (usize, &&str)| Account {
        id: format!("a{at}"),
        login: format!("{}_demo", name.to_lowercase()),
        password: Secret::new("made up"),
        secret: Secret::new(if at == 4 { "" } else { KEYS[at % 3] }),
        identity: Secret::new(if at == 2 { "" } else { "CwsLCwsLCwsLCwsLCwsLCwsLCws=" }),
        persona: name.to_string(),
        favourite: at == 1,
        ..Default::default()
    };
    NAMES.iter().take(many).enumerate().map(account).collect()
}

/// The same with nicknames for some.
pub fn nicknamed() -> Vec<Account> {
    let mut all = accounts(11);
    for (at, name) in [(0, "Main"), (1, "Trading"), (2, "Alt 1"), (5, "Alt 2"), (6, "Storage")] {
        all[at].name = name.into();
    }
    all[1].recovery = Secret::new("R00000");
    all
}

impl Screen {
    pub fn new(accounts: Vec<Account>, scale: f32) -> Self {
        static MANY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("swap-app-{}-{}", std::process::id(), MANY.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&folder);
        copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steam"), &folder.join("steam"));
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        look::style(&ctx);
        ctx.options_mut(|o| o.warn_on_id_clash = true);
        let (tell, events) = mpsc::channel();
        let window = Window::of(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let source = Source { folder: folder.join("steam"), made_up: true };
        let mut app = App::with(ctx.clone(), window, folder.join("own"), Some(source.clone()), events);
        app.frozen = Some(NOW);
        let copied = Rc::new(RefCell::new(Vec::new()));
        let heard = copied.clone();
        app.copy = Box::new(move |secret, _| {
            heard.borrow_mut().push(secret.into());
            Ok(())
        });
        let heard = Rc::new(RefCell::new(Vec::new()));
        let ears = heard.clone();
        app.play = Box::new(move |file| ears.borrow_mut().push(file));
        let mut screen = Self { ctx, app, tell, time: 0.0, texts: Vec::new(), paper: Paper::default(), copied, heard, delay: Duration::MAX, focused: true, high: SETTINGS.y, folder };
        screen.app.contents.accounts = accounts;
        screen.app.lock = Some(lock());
        screen.app.local = local::look(&source, &local::asked(&screen.app.contents.accounts), &mut screen.app.shelf.lock().unwrap());
        screen.app.door = door::Door::at(&screen.folder);
        screen
    }

    pub fn open(&mut self, menu: bool) {
        self.tell.send(Event::Opened { menu }).unwrap();
        self.frame(Vec::new());
        self.tell.send(Event::Shown).unwrap();
        self.wait(0.5);
        // Look-ups run on the side.
        let since = std::time::Instant::now();
        while since.elapsed() < Duration::from_secs(60) {
            if self.app.looking.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.frame(Vec::new());
        }
        self.wait(0.5);
    }

    pub fn settings(&mut self, section: Section) {
        self.open(false);
        self.app.open_settings(section);
        self.wait(0.5);
    }

    pub fn size(&self) -> Vec2 {
        if self.app.settings.is_some() {
            vec2(SETTINGS.x, self.high)
        } else if self.app.size == Vec2::ZERO || self.app.unseen {
            let whole = self.app.whole();
            whole + vec2(0.0, self.app.above(whole.y))
        } else {
            // As big as it was asked to be last.
            self.app.size / self.ctx.pixels_per_point()
        }
    }

    pub fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            self.frame(Vec::new());
        }
    }

    pub fn frame(&mut self, events: Vec<E>) {
        self.time += 1.0 / 60.0;
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size())), time: Some(self.time), events, focused: self.focused, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        self.app.take_events();
        let out = self.ctx.clone().run_ui(input, |ui| self.app.draw(ui));
        self.delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.texts.clear();
        fn read(shape: &Shape, clip: Rect, texts: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| read(s, clip, texts)),
                Shape::Text(t) if !t.galley.text().is_empty() && t.opacity_factor > 0.05 && clip.intersects(t.visual_bounding_rect()) => texts.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => {}
            }
        }
        for shape in &out.shapes {
            read(&shape.shape, shape.clip_rect, &mut self.texts);
        }
        self.paper.take(out.textures_delta, out.shapes);
        assert!(!self.texts.iter().any(|(t, _)| t.contains('🔥') || t.contains("use of")), "two things share an id: {:?}", self.words());
    }

    pub fn point(&mut self, at: Pos2) {
        self.frame(vec![E::PointerMoved(at)]);
        self.wait(0.4);
    }

    pub fn button(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }

    pub fn click(&mut self, at: Pos2) {
        self.point(at);
        self.button(at, true);
        self.button(at, false);
        self.wait(0.5);
    }

    pub fn place(&self, words: &str) -> Pos2 {
        self.texts.iter().find(|(t, _)| t == words).unwrap_or_else(|| panic!("{words} isn't in {:?}", self.words())).1.center()
    }

    pub fn press(&mut self, words: &str) {
        self.click(self.place(words));
    }

    pub fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![E::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
        }
        self.wait(0.4);
    }

    pub fn write(&mut self, text: &str) {
        self.frame(vec![E::Text(text.into())]);
        self.wait(0.4);
    }

    pub fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(t, _)| t.as_str()).collect()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn delay(&self) -> Duration {
        self.delay
    }

    pub fn tell(&self, event: Event) {
        self.tell.send(event).unwrap();
    }

    pub fn has(&self, words: &str) -> bool {
        self.words().contains(&words)
    }

    /// The names in the list, from the top.
    fn names(&self) -> Vec<&str> {
        let mut all: Vec<_> = self.texts.iter().filter(|(t, _)| NAMES.contains(&t.as_str())).collect();
        all.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        all.into_iter().map(|(t, _)| t.as_str()).collect()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Making a key is slow on purpose, so once is enough.
fn lock() -> Lock {
    Lock::new("made up only").unwrap()
}

fn all() -> Screen {
    Screen::new(accounts(11), 1.0)
}

#[test]
fn the_popup_shows_who_is_signed_in_and_everyone_else() {
    let mut screen = all();
    screen.open(false);
    assert_eq!(screen.names()[..4], ["Northwind", "Hollowpine", "Lowtide", "Moonmoth"]);
    assert_eq!(screen.names().iter().filter(|n| **n == "Northwind").count(), 1);
    // Nothing is cut off at the sides.
    let sheet = Rect::from_min_size(Pos2::ZERO, screen.size()).shrink(ROOM);
    assert!(screen.texts.iter().all(|(_, r)| r.left() >= sheet.left() && r.right() <= sheet.right()));
}

#[test]
fn a_click_on_the_strip_copies_the_code() {
    let mut screen = all();
    screen.open(false);
    let code = guard::code(&Secret::new(KEYS[0]), NOW).unwrap();
    screen.press(&code);
    assert_eq!(*screen.copied.borrow(), [code]);
    assert!(screen.has("Copied"));
    // On a row it's there once it's pointed at, and copying isn't switching.
    screen.point(screen.place("Lowtide"));
    let code = guard::code(&Secret::new(KEYS[2]), NOW).unwrap();
    let row = screen.place("Lowtide").y;
    let at = screen.texts.iter().find(|(t, r)| *t == code && (r.center().y - row).abs() < 24.0).unwrap().1.center();
    screen.click(at);
    assert_eq!(screen.copied.borrow().last(), Some(&code));
    assert!(screen.app.run.is_none() && screen.app.halt.is_none());
}

#[test]
fn the_other_orders_are_a_click_away() {
    let mut screen = all();
    screen.open(false);
    screen.press("Recent");
    screen.press("Name");
    assert_eq!(screen.app.prefs.sort, Sort::Name);
    assert!(!screen.app.list.sorting && screen.app.run.is_none());
    // The favourite stays on top.
    assert_eq!(screen.names()[1..4], ["Hollowpine", "Dustline", "Emberfall"]);
    screen.press("Name");
    // Beside it, over a row: only closes it.
    screen.click(screen.place("Northwind"));
    assert!(!screen.app.list.sorting && screen.app.run.is_none());
}

#[test]
fn typing_looks_for_someone() {
    let mut screen = all();
    screen.open(false);
    screen.write("k");
    screen.write("e");
    assert_eq!(screen.app.list.search, "ke");
    assert!(screen.names().contains(&"Kestrel") && !screen.names().contains(&"Lowtide"));
    screen.write("zz");
    assert!(screen.has("No match"));
    screen.key(Key::Escape);
    assert!(screen.app.open && screen.app.list.search.is_empty());
    screen.key(Key::Escape);
    assert!(!screen.app.open);
}

#[test]
fn steam_is_found_once_its_there() {
    static STEAM: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut screen = all();
    let steam = screen.app.source.take().unwrap().folder;
    screen.app.local = Local::default();
    screen.app.find = || STEAM.lock().unwrap().clone().map(|folder| Source { folder, made_up: true });
    screen.open(false);
    screen.press("Kestrel");
    assert!(screen.has("Steam isn’t installed"));
    screen.press("Go back");
    *STEAM.lock().unwrap() = Some(steam.clone());
    screen.press("Kestrel");
    assert!(screen.app.run.is_some() && screen.app.halt.is_none(), "{:?}", screen.words());
    screen.app.cancel();
    // One that was moved.
    let mut screen = all();
    screen.app.source = Some(Source { folder: screen.folder.join("gone"), made_up: false });
    screen.app.find = || STEAM.lock().unwrap().clone().map(|folder| Source { folder, made_up: true });
    screen.open(false);
    assert!(screen.app.source.as_ref().unwrap().folder == steam);
}

#[test]
fn a_game_isnt_closed_without_asking() {
    let mut screen = all();
    std::fs::write(screen.folder.join("steam/made-up.json"), r#"{"signed_in":100200300,"playing":102,"names":{"101":"Ridgeline","102":"Orbiter"}}"#).unwrap();
    screen.open(false);
    screen.press("Lowtide");
    assert!(screen.has("Closes Orbiter") && screen.app.run.is_none());
    screen.press("Go back");
    assert!(screen.app.halt.is_none() && screen.has("Hollowpine"));
    // One that Steam noted no name for.
    std::fs::write(screen.folder.join("steam/made-up.json"), r#"{"signed_in":100200300,"playing":999}"#).unwrap();
    screen.open(false);
    assert!(screen.has("In a game"));
    screen.press("Lowtide");
    assert!(screen.has("Closes your game"), "{:?}", screen.words());
}

#[test]
fn a_wrong_password_leads_to_where_it_is_changed() {
    let mut screen = all();
    screen.open(false);
    screen.app.halt = Some(("a3".into(), Halt::Failed(Fail::WrongPassword)));
    screen.wait(0.3);
    assert!(screen.has("Moonmoth") && screen.has("Wrong password"));
    screen.press("Change it");
    assert!(matches!(&screen.app.settings.as_ref().unwrap().view, View::Form(form) if form.id.as_deref() == Some("a3")));
    assert!(screen.has("New password") && screen.has("Save"));
}

#[test]
fn the_menu_leads_to_the_settings() {
    let mut screen = all();
    screen.open(true);
    assert_eq!(screen.words(), ["Lock", "Settings", "Quit"]);
    screen.press("Settings");
    assert!(screen.app.settings.is_some() && screen.has("Username"));
    screen.press("Switching");
    screen.press("Appear offline");
    assert!(screen.app.prefs.appear_offline);
    // Locked, there's nothing left to lock.
    screen.open(true);
    screen.press("Lock");
    assert!(screen.app.lock.is_none());
    screen.open(true);
    assert_eq!(screen.words(), ["Settings", "Quit"]);
}

/// Someone who made an account invisible in Steam itself isn't shown to everyone by a switch here.
#[test]
fn only_what_was_hidden_here_is_shown_again() {
    let mut screen = all();
    let folder = screen.app.folder.join("a Steam");
    let hide = |who: u32| {
        let path = steam::local_config(&folder, who);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, steam::offline("\"UserLocalConfigStore\"\n{\n}\n", who, true).unwrap()).unwrap();
    };
    hide(1);
    assert!(steam::is_offline(&folder, 1) && !steam::is_offline(&folder, 2));
    let app = &mut screen.app;
    assert_eq!([Some(1), Some(2), None].map(|who| app.offline_for(&folder, who)), [None; 3]);
    app.prefs.appear_offline = true;
    assert_eq!([1, 2, 2].map(|who| app.offline_for(&folder, Some(who))), [Some(true); 3]);
    assert_eq!(app.prefs.made_offline, Some(vec![2]));
    app.prefs.appear_offline = false;
    assert_eq!([1, 2].map(|who| app.offline_for(&folder, Some(who))), [None, Some(false)]);
    // Once that's done, whatever's chosen in Steam stays there too.
    app.back_online(2);
    assert_eq!(app.offline_for(&folder, Some(2)), None);
    // From a version that didn't keep count.
    app.prefs.made_offline = None;
    assert_eq!(app.offline_for(&folder, Some(1)), Some(false));
}

#[test]
fn an_account_has_its_page() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    for words in ["Username", "hollowpine_demo", "Password", "Friend code", "100 200 301", "Favourite", "Ridgeline", "Switch"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    assert!(!screen.words().iter().any(|w| w.contains("Sign-in name") || w.contains("made up")));
    screen.press("Username");
    assert_eq!(*screen.copied.borrow(), ["hollowpine_demo"]);
    screen.press("Favourite");
    assert!(!screen.app.contents.accounts[1].favourite);
}

#[test]
fn taking_someone_away_is_asked_about() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Remove");
    assert!(screen.has("Remove Lowtide?"));
    screen.press("Keep");
    assert_eq!(screen.app.contents.accounts.len(), 11);
    screen.press("Remove");
    screen.press("Remove");
    assert_eq!(screen.app.contents.accounts.len(), 10);
    assert!(screen.app.account("a2").is_none());
}

#[test]
fn my_order_is_dragged() {
    let mut screen = all();
    screen.app.prefs.sort = Sort::Mine;
    screen.settings(Section::Accounts);
    let (from, to) = (screen.place("Lowtide"), screen.place("Kestrel"));
    screen.point(from);
    screen.button(from, true);
    for step in 1..=10 {
        screen.frame(vec![E::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
    }
    screen.wait(0.3);
    screen.button(to, false);
    screen.wait(0.3);
    let names: Vec<_> = screen.app.contents.accounts.iter().take(6).map(Account::title).collect();
    assert_eq!(names, ["Northwind", "Hollowpine", "Moonmoth", "Kestrel", "Lowtide", "Emberfall"]);
}

#[test]
fn someone_new_is_typed_in() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Add account");
    screen.press("Type it in");
    assert!(screen.has("Username") && screen.has("Drop a maFile"));
    screen.write("newaccount_demo");
    screen.key(Key::Enter);
    screen.write("also made up");
    // Beside the boxes, so that a key can be pasted.
    screen.click(pos2(640.0, 60.0));
    screen.ctx.memory_mut(|m| m.stop_text_input());
    screen.frame(vec![E::Paste(KEYS[1].into())]);
    screen.wait(0.4);
    assert!(screen.has(&guard::code(&Secret::new(KEYS[1]), NOW).unwrap()));
    screen.press("Add");
    let new = screen.app.contents.accounts.last().unwrap();
    assert_eq!((new.login.as_str(), new.password.show(), new.secret.show()), ("newaccount_demo", "also made up", KEYS[1]));
    // It's on disk too.
    let bytes = vault::read(&vault::file(&screen.app.folder)).unwrap();
    assert_eq!(vault::open(&bytes, "made up only").unwrap().0.accounts.len(), 12);
}

#[test]
fn an_edit_keeps_what_isnt_shown() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    let before = screen.app.contents.accounts[1].clone();
    screen.press("Password");
    screen.press("Save");
    assert_eq!(screen.app.contents.accounts[1], before);
}

#[test]
fn those_on_this_pc_can_be_added() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Add account");
    assert!(screen.has("4 accounts"));
    screen.press("On this PC");
    screen.press("Quarry");
    screen.press("Add 3");
    assert_eq!(screen.app.contents.accounts.len(), 14);
    assert!(!screen.app.contents.accounts.iter().any(|a| a.persona == "Quarry"));
}

#[test]
fn the_master_password_can_be_changed() {
    let mut screen = all();
    screen.settings(Section::Security);
    for (now, right) in [("not this one", false), ("made up only", true)] {
        screen.press("Master password");
        screen.write(now);
        screen.key(Key::Enter);
        screen.write("something else");
        screen.key(Key::Enter);
        screen.write("something else");
        screen.press("Change");
        assert_eq!(screen.has("Password changed. Older backups keep the old one"), right, "{:?}", screen.words());
        assert!(screen.app.lock.as_ref().unwrap().fits(if right { "something else" } else { "made up only" }));
        screen.key(Key::Escape);
    }
    let bytes = vault::read(&vault::file(&screen.app.folder)).unwrap();
    assert!(vault::open(&bytes, "something else").is_ok());
}

#[test]
fn enter_unlocks() {
    let mut screen = all();
    let (folder, mut lock) = (screen.app.folder.clone(), lock());
    vault::save(&folder, &mut screen.app.contents, &mut lock, NOW).unwrap();
    screen.app.lock_up();
    screen.app.door.start(&folder);
    screen.open(false);
    for (typed, right) in [("not this one", false), ("made up only", true)] {
        screen.write(typed);
        screen.key(Key::Enter);
        let since = std::time::Instant::now();
        while since.elapsed() < Duration::from_secs(60) {
            if screen.app.lock.is_some() || screen.has("Wrong password") {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            screen.frame(Vec::new());
        }
        assert_eq!((screen.app.lock.is_some(), screen.has("Wrong password")), (right, !right), "{:?}", screen.words());
    }
}

#[test]
fn enter_leads_through_choosing_a_master_password() {
    let mut screen = Screen::new(Vec::new(), 1.0);
    screen.app.lock_up();
    let folder = screen.app.folder.clone();
    screen.app.door.start(&folder);
    screen.open(false);
    for _ in 0..2 {
        assert!(screen.app.lock.is_none());
        screen.write("made up only");
        screen.key(Key::Enter);
    }
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.lock.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(Vec::new());
    }
    assert!(screen.app.lock.as_ref().is_some_and(|lock| lock.fits("made up only")));
}

#[test]
fn locking_leaves_nothing_on_the_page() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    screen.press("Security");
    screen.press("Lock now");
    assert!(screen.app.lock.is_none() && screen.app.contents.accounts.is_empty());
    assert!(screen.names().is_empty() && !screen.has("hollowpine_demo"));
}

#[test]
fn nobody_yet_is_something_to_press() {
    let mut screen = Screen::new(Vec::new(), 1.0);
    screen.open(false);
    screen.press("Add account");
    assert!(screen.app.settings.is_some() && screen.has("Type it in"));
}

#[test]
fn a_switch_goes_through_its_steps() {
    let mut screen = all();
    screen.open(false);
    screen.press("Lowtide");
    let mut seen = Vec::new();
    let began = Instant::now();
    while screen.app.run.is_some() && began.elapsed() < Duration::from_secs(30) {
        for says in ["Closing Steam", "Opening Steam"] {
            if screen.has(says) && !seen.contains(&says) {
                seen.push(says);
            }
        }
        std::thread::sleep(Duration::from_millis(15));
        screen.frame(Vec::new());
    }
    screen.wait(0.5);
    assert_eq!(seen, ["Closing Steam", "Opening Steam"]);
    // A favourite comes before whoever was there last.
    assert_eq!(screen.names()[..3], ["Lowtide", "Hollowpine", "Northwind"]);
}

#[test]
fn it_rests_when_nothing_moves() {
    let mut screen = all();
    screen.open(false);
    screen.wait(1.0);
    // Only the clock of the code.
    assert!(screen.delay > Duration::from_millis(1), "{:?}", screen.delay);
    screen.app.lock_up();
    screen.app.close();
    screen.wait(1.0);
    // Only the cursor in the password box, which comes or goes every half second. Any one frame may be just before that, so what counts
    // is how many there are when each comes no sooner than it was asked for.
    let (from, mut frames) = (screen.time, 0);
    while screen.time < from + 10.0 {
        screen.time += screen.delay.as_secs_f64().min(10.0);
        screen.frame(Vec::new());
        frames += 1;
    }
    assert!(frames <= 22, "{frames} in ten seconds");
}

#[test]
fn nothing_is_drawn_while_its_closed() {
    let mut screen = all();
    screen.open(false);
    screen.app.close();
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let ears = asked.clone();
    screen.ctx.set_request_repaint_callback(move |_| _ = ears.fetch_add(1, Ordering::Relaxed));
    let rests = |app: &mut App| {
        asked.store(0, Ordering::Relaxed);
        for _ in 0..50 {
            app.take_events();
            std::thread::sleep(Duration::from_millis(2));
        }
        asked.load(Ordering::Relaxed)
    };
    assert_eq!(rests(&mut screen.app), 0);
    screen.app.lock_up();
    assert_eq!(rests(&mut screen.app), 0, "locked");
}

// ---------------------------------------------------------------- confirmations

impl Screen {
    /// Frames until Steam has answered everything.
    pub fn settle(&mut self) {
        // By the clock, as a slow PC needs more rounds.
        let since = std::time::Instant::now();
        loop {
            self.wait(0.02);
            if !self.app.waiting.busy() {
                break;
            }
            assert!(since.elapsed() < Duration::from_secs(60), "it's never done");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Pictures and names come after.
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(3));
            self.wait(0.02);
        }
        assert!(!self.app.waiting.busy());
        self.wait(0.5);
    }

    pub fn site(&self, id: &str) -> Arc<swap::pretend::Pretend> {
        self.app.waiting.made_up[id].clone()
    }

    pub fn confirmations(&mut self) {
        self.open(false);
        self.press("Confirmations");
        self.settle();
    }

    /// Every place with these words, from the top left.
    pub fn places(&self, words: &str) -> Vec<Pos2> {
        self.texts.iter().filter(|(t, _)| t == words).map(|(_, at)| at.center()).collect()
    }

    pub fn scroll(&mut self, by: f32) {
        self.frame(vec![E::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, by), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() }]);
        self.wait(0.6);
    }

    /// Another account, chosen on the page itself.
    pub fn of(&mut self, name: &str) {
        let now = self.app.account(self.app.waiting.who()).unwrap().title().to_owned();
        self.press(&now);
        self.press(name);
        self.settle();
    }

    /// Northwind trades five cards for two fruits, with another account that's in here or with someone who has the same name.
    pub fn cards(&mut self, with: &str) -> Arc<swap::pretend::Pretend> {
        let account = self.app.account("a0").unwrap().clone();
        let site = local::waiting(self.app.source.as_ref().unwrap(), &account, self.app.now()).taking(Duration::from_millis(5));
        let art = |name: &str| format!("https://community.fastly.steamstatic.com/economy/image/{name}/96fx96f");
        let tag = |category: &str, called: &str, name: &str| serde_json::json!({ "category": category, "category_name": called, "name": name });
        let (cards, fruits) = (["Keeper", "Beacon", "Drifter", "Foghorn", "Lantern"], ["Moonfruit", "Retrofruit"]);
        for (n, name) in cards.iter().enumerate() {
            let name = format!("{name} (Trading Card)");
            site.describe(&format!("753/{}/0", n + 50), serde_json::json!({ "appid": "753", "name": name, "market_name": name, "name_color": "", "type": "Harbour Lights Trading Card", "descriptions": [{ "value": "" }],
                "tags": [tag("droprate", "Rarity", "Common"), tag("Game", "Game", "Harbour Lights"), tag("item_class", "Item Type", "Trading Card")] }));
        }
        for (n, name) in fruits.iter().enumerate() {
            let words = "<ul class=\"bb_ul\"><li><span style=\"color: #01cdfe\">Tastes of summer</span><br> <br> </li><li>\u{1F5FF}<br></li><li>Does not drop anymore. <br> </li></ul>";
            site.describe(&format!("2923300/{}/0", n + 60), serde_json::json!({ "appid": "2923300", "name": name, "market_name": name, "name_color": "ff71ce", "type": "", "descriptions": [{ "type": "html", "value": words }],
                "tags": [tag("rarity", "Type", "Fruit"), tag("type", "Rarity", "Rare")] }));
        }
        let (give, get) = (["cap", "key", "board", "crate", "ember"].map(art), ["gem", "mask"].map(art));
        let face = "https://avatars.fastly.steamstatic.com/ember.jpg";
        let folder = self.app.source.as_ref().unwrap().folder.join("items");
        for at in give.iter().chain(&get).map(String::as_str).chain([face]) {
            let name = at.trim_end_matches("/96fx96f").trim_end_matches(".jpg").rsplit('/').next().unwrap();
            site.show(at, std::fs::read(folder.join(format!("{name}.png"))).unwrap());
        }
        let give: Vec<_> = give.iter().zip(50..).map(|(at, class)| (753, class, at.as_str())).collect();
        let get: Vec<_> = get.iter().zip(60..).map(|(at, class)| (2_923_300, class, at.as_str())).collect();
        let html = swap::pretend::trade_page("Lowtide", face, &give, &get).replace("https://steamcommunity.com/profiles/1\"", with);
        site.put(serde_json::json!({ "id": "0", "nonce": "n", "creation_time": self.app.now() + 9, "type": 2, "type_name": "Trade Offer", "headline": "Lowtide", "summary": ["You will give up 5 items", "You will receive 2 items"], "icon": null }), &html);
        let site = Arc::new(site);
        self.app.waiting.made_up.insert("a0".into(), site.clone());
        site
    }

    /// Someone wants three of Northwind's things for nothing.
    pub fn gift(&mut self) {
        let account = self.app.account("a0").unwrap().clone();
        let site = local::waiting(self.app.source.as_ref().unwrap(), &account, self.app.now());
        let art = |name: &str| format!("https://community.fastly.steamstatic.com/economy/image/{name}/96fx96f");
        let all = ["cap", "gem", "key"].map(art);
        for (n, (name, wear)) in [("Harbour cap", "Field-Tested"), ("Night opal | Deep Water", "Factory New"), ("Brass key", "Worn")].iter().enumerate() {
            let name = format!("{name} ({wear})");
            site.describe(&format!("730/{}/0", n + 50), serde_json::json!({ "appid": "730", "name": name, "market_name": name, "name_color": "", "type": "Restricted Hat", "tags": [{ "category": "Exterior", "name": wear }] }));
        }
        let give: Vec<_> = all.iter().zip(50..).map(|(at, class)| (730, class, at.as_str())).collect();
        site.put(serde_json::json!({ "id": "0", "nonce": "n", "creation_time": self.app.now() + 9, "type": 2, "type_name": "Trade Offer", "headline": "Mossbear", "summary": ["You will give up 3 items"], "icon": null }), &swap::pretend::trade_page("Mossbear", "https://avatars.fastly.steamstatic.com/ember.jpg", &give, &[]));
        self.app.waiting.made_up.insert("a0".into(), Arc::new(site));
    }

    /// A big trade like people make them: 48 for 11, some more than once, from three games.
    pub fn full(&mut self) {
        const THINGS: [(&str, &str, &str, &str, &str); 16] = [
            ("Harbour cap | Salt Wind", "cap", "Mil-Spec Grade Hat", "Field-Tested", "4B69FF"),
            ("Brass key", "key", "Base Grade Key", "", "D2D2D2"),
            ("Longboard | Tidewater", "board", "Restricted Board", "Minimal Wear", "8847FF"),
            ("Harbour crate", "crate", "Base Grade Container", "", "B0C3D9"),
            ("Ember | Slow Burn", "ember", "Classified Charm", "Factory New", "D32CE6"),
            ("Night opal | Deep Water", "gem", "Covert Gem", "Factory New", "EB4B4B"),
            ("Fern mask | Lighthouse Keeper", "mask", "StatTrak™ Classified Lighthouse Mask", "Well-Worn", "CF6A32"),
            ("Moth | Paper Lantern", "moth", "Mil-Spec Grade Patch", "Battle-Scarred", "4B69FF"),
            ("Harbour cap | Red Buoy", "cap", "Industrial Grade Hat", "Battle-Scarred", "5E98D9"),
            ("Skeleton key", "key", "Remarkable Key", "", "8847FF"),
            ("Longboard | Late Ferry", "board", "Covert Board", "Factory New", "EB4B4B"),
            ("Winter crate", "crate", "Base Grade Container", "", "B0C3D9"),
            ("Ember | Beacon", "ember", "Restricted Charm", "Minimal Wear", "8847FF"),
            ("Morning opal", "gem", "High Grade Gem", "", "4B69FF"),
            ("Fern mask | Undergrowth", "mask", "Mil-Spec Grade Mask", "Field-Tested", "4B69FF"),
            ("Moth | Streetlight", "moth", "Restricted Patch", "Field-Tested", "8847FF"),
        ];
        let account = self.app.account("a0").unwrap().clone();
        let source = self.app.source.as_ref().unwrap();
        let site = local::waiting(source, &account, self.app.now());
        let art = |n: usize| format!("https://community.fastly.steamstatic.com/economy/image/{}/96fx96f", THINGS[n].1);
        for (n, (name, picture, kind, wear, colour)) in THINGS.iter().enumerate() {
            site.show(&art(n), std::fs::read(source.folder.join("items").join(format!("{picture}.png"))).unwrap());
            let (name, tags) = if wear.is_empty() { (name.to_string(), serde_json::json!([])) } else { (format!("{name} ({wear})"), serde_json::json!([{ "category": "Exterior", "name": wear }])) };
            site.describe(&format!("730/{}/0", n + 300), serde_json::json!({ "appid": "730", "name": name, "market_name": name, "name_color": colour, "type": kind, "tags": tags,
                "descriptions": [{ "value": format!("Exterior: {wear}") }, { "value": "Found on the quay after a storm, and never quite dry since." }, { "value": "The Harbour Collection" }] }));
        }
        let pick = |many: usize, step: usize, from: usize| -> Vec<(u64, u64, String)> { (0..many).map(|n| (n * n % 23 + n / 9 * step + from) % THINGS.len()).map(|n| (730, n as u64 + 300, art(n))).collect() };
        let (give, get) = (pick(48, 7, 0), pick(11, 5, 4));
        let give: Vec<_> = give.iter().map(|(game, class, at)| (*game, *class, at.as_str())).collect();
        let get: Vec<_> = get.iter().map(|(game, class, at)| (*game, *class, at.as_str())).collect();
        site.put(serde_json::json!({ "id": "0", "nonce": "n", "creation_time": self.app.now() + 9, "type": 2, "type_name": "Trade Offer", "headline": "Mossbear", "summary": ["You will give up 48 items", "You will receive 11 items"], "icon": "https://avatars.fastly.steamstatic.com/moth.jpg" }), &swap::pretend::trade_page("Mossbear", "https://avatars.fastly.steamstatic.com/moth.jpg", &give, &get));
        self.app.waiting.made_up.insert("a0".into(), Arc::new(site));
    }

    /// Hollowpine gets as much waiting as there could ever be, all with long names.
    pub fn fill(&mut self) {
        let account = self.app.account("a1").unwrap().clone();
        let site = local::waiting(self.app.source.as_ref().unwrap(), &account, self.app.now());
        let long = "Fern mask | Overgrown Lighthouse Keeper (Field-Tested)";
        let art = |name: &str| format!("https://community.fastly.steamstatic.com/economy/image/{name}/96fx96f");
        let pictures = ["mask", "gem", "cap"].map(art);
        let side = |from: u64, many: u64| -> Vec<(u64, u64, &str)> { (from..from + many).map(|n| (730, n, pictures[n as usize % 3].as_str())).collect() };
        for n in 100..230 {
            let more = "Worn by those who would rather not be seen between the ferns, by those who lost a bet, and by one who simply liked it a great deal more than was wise.";
            site.describe(&format!("730/{n}/0"), serde_json::json!({ "appid": "730", "name": long, "market_name": long, "name_color": "4B69FF", "type": "StatTrak™ Mil-Spec Grade Extraordinarily Long Kind of Mask",
                "descriptions": [{ "value": more }, { "value": more }, { "value": more }], "tags": [{ "category": "Exterior", "name": "Field-Tested" }] }));
        }
        let name = "Bartholomew the Exceptionally Longwinded Trader of Hollowpine";
        site.put(serde_json::json!({ "id": "0", "nonce": "n", "creation_time": self.app.now() + 9, "type": 2, "type_name": "Trade Offer", "headline": name, "summary": ["You will give up your items"], "icon": null }), &swap::pretend::trade_page(name, "https://avatars.fastly.steamstatic.com/moth.jpg", &side(100, 120), &side(220, 7)));
        for n in 0..24 {
            site.put(serde_json::json!({ "id": format!("9{n}"), "nonce": "n", "creation_time": 5, "type": 3, "type_name": "Market Listing", "headline": long, "summary": ["$1,234,567.89 ($1,073,537.30)"], "icon": art("mask") }), &swap::pretend::sale_page(long, &art("mask")));
        }
        self.app.waiting.made_up.insert("a1".into(), Arc::new(site));
    }

    /// The same as someone who isn't signed in, from their page.
    pub fn confirmations_of(&mut self, name: &str) {
        self.settings(Section::Accounts);
        self.press(name);
        self.row();
    }

    /// The row on an account's page. The same word is in the sidebar.
    pub fn row(&mut self) {
        self.row_now();
        self.settle();
    }

    /// The same without waiting for Steam.
    fn row_now(&mut self) {
        let place = self.places("Confirmations").into_iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        self.click(place);
    }

    /// Before anything was looked at.
    fn site_of(&mut self, id: &str) -> Arc<swap::pretend::Pretend> {
        let account = self.app.account(id).unwrap().clone();
        let site = Arc::new(local::waiting(self.app.source.as_ref().unwrap(), &account, self.app.now()));
        self.app.waiting.made_up.insert(id.into(), site.clone());
        site
    }
}

#[test]
fn a_trade_is_looked_into_and_approved() {
    let mut screen = all();
    screen.confirmations();
    for words in ["Trades", "Mossbear", "Selling", "Harbour crate", "$4.20", "Approve all", "Account", "Web API key"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    // The first one is there already.
    assert!(screen.has("You give") && screen.has("You get") && screen.has("Night opal"), "{:?}", screen.words());
    assert!(screen.site("a0").answered().is_empty());
    screen.press("Approve");
    screen.settle();
    assert_eq!(screen.site("a0").answered(), [("1".to_owned(), true)]);
    assert!(screen.has("Approved") && screen.has("Harbour crate") && !screen.has("Mossbear"));
    // The note stays clear of the two buttons.
    let note = screen.place("Approved");
    assert!(screen.place("Decline").y - note.y > 36.0 && screen.place("Decline").x < note.x && note.x < screen.place("Approve").x);
    // It knows how many are left once it's back.
    screen.open(false);
    assert!(screen.app.page == Page::Main && screen.has("3"));
}

#[test]
fn a_double_click_on_one_answers_nothing() {
    let mut screen = all();
    screen.confirmations();
    let row = screen.place("Web API key");
    screen.point(row);
    for pressed in [true, false] {
        screen.button(row, pressed);
    }
    screen.wait(0.1);
    let at = screen.place("Approve");
    for pressed in [true, false] {
        screen.button(at, pressed);
    }
    screen.settle();
    assert!(screen.site("a0").answered().is_empty() && screen.has("Did you ask for it?"));
    // And two clicks on the button answer once.
    let at = screen.place("Decline");
    screen.point(at);
    for pressed in [true, false, true, false] {
        screen.button(at, pressed);
    }
    screen.settle();
    assert_eq!(screen.site("a0").answered(), [("4".to_owned(), false)]);
}

#[test]
fn all_sales_take_a_second_press() {
    let mut screen = all();
    screen.confirmations();
    screen.press("Approve all");
    assert!(screen.site("a0").answered().is_empty());
    screen.press("Cancel");
    assert!(screen.has("Approve all") && !screen.has("Approve 2"));
    // One that's in it can still be looked at alone.
    screen.press("Approve all");
    screen.press("Web API key");
    assert!(!screen.has("Approve 2") && screen.has("Decline"));
    screen.press("Approve all");
    screen.press("Approve 2");
    screen.settle();
    assert_eq!(screen.site("a0").answered(), [("2".to_owned(), true), ("3".to_owned(), true)]);
    assert!(screen.has("Mossbear") && screen.has("Web API key") && !screen.has("Selling"));
}

#[test]
fn getting_nothing_is_said() {
    let mut screen = all();
    screen.confirmations_of("Hollowpine");
    assert!(screen.has("You give") && screen.has("You get nothing") && !screen.has("You get"));
    screen.press("Decline");
    screen.settle();
    assert_eq!(screen.site("a1").answered(), [("5".to_owned(), false)]);
}

#[test]
fn a_trade_that_cant_be_read_says_so() {
    use swap::pretend::{Upset, page};
    let mut screen = all();
    screen.site_of("a0").upset(Upset { at: "details", done: false, instead: Ok(page(r#"{"success":true,"html":"<p>something new</p>"}"#)) });
    screen.confirmations();
    assert!(!screen.has("You get nothing") && screen.words().iter().any(|w| w.contains("can’t be shown")));
    // Opened again, it's read again.
    screen.press("Web API key");
    screen.press("Mossbear");
    screen.settle();
    assert!(screen.has("You get") && !screen.words().iter().any(|w| w.contains("can’t be shown")));
}

#[test]
fn no_answer_is_said_and_looked_up() {
    use swap::{pretend::Upset, web::Silence};
    let mut screen = all();
    screen.confirmations();
    screen.press("Web API key");
    screen.site("a0").upset(Upset { at: "multiajaxop", done: true, instead: Err(Silence) });
    screen.press("Decline");
    screen.settle();
    assert!(screen.has("No answer from Steam. This is what’s left") && screen.has("Mossbear") && !screen.has("Web API key"));
    screen.site("a0").upset(Upset { at: "getlist", done: false, instead: Err(Silence) });
    screen.press("Accounts");
    screen.press("Confirmations");
    screen.settle();
    assert!(screen.has("Can’t reach Steam"));
    screen.press("Try again");
    screen.settle();
    assert!(screen.has("Mossbear"));
}

#[test]
fn what_comes_up_next_isnt_answered_by_accident() {
    let mut screen = all();
    screen.confirmations();
    let at = screen.place("Approve");
    screen.point(at);
    for pressed in [true, false] {
        screen.button(at, pressed);
    }
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        screen.frame(Vec::new());
        if screen.app.waiting.many("a0") == Some(3) {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    // The next one has come up under the same button.
    screen.wait(0.4);
    for pressed in [true, false] {
        screen.button(at, pressed);
    }
    screen.settle();
    assert_eq!(screen.site("a0").answered(), [("1".to_owned(), true)]);
}

#[test]
fn an_item_says_what_it_is() {
    let mut screen = all();
    screen.confirmations();
    assert!(!screen.has("Factory New"));
    screen.point(screen.place("Night opal"));
    for words in ["Counter-Strike 2", "Covert Gem", "Factory New", "Said to be darker than the night it was found in."] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    screen.point(screen.place("Decline"));
    assert!(!screen.has("Factory New"));
}

#[test]
fn another_of_these_accounts_is_known_by_its_number() {
    let mut screen = all();
    let id = screen.app.local.facts["a2"].steam.unwrap();
    screen.cards(&format!("https://steamcommunity.com/profiles/{id}\""));
    screen.confirmations();
    assert!(screen.has("Your account") && screen.has("Give 5, get 2"), "{:?}", screen.words());
    // Under another name here, that's said along with it.
    screen.app.contents.accounts[2].name = "Spare".into();
    screen.wait(0.1);
    assert!(screen.has("Your account, Spare"));
    for with in [&format!("https://steamcommunity.com/profiles/{}\"", id + 5_000), "https://steamcommunity.com/id/lowtide\"", &format!("https://steamcommunity.com/profiles/{id}\" data-miniprofile=\"77\"")] {
        let mut screen = all();
        screen.cards(with);
        screen.confirmations();
        assert!(screen.has("Trade") && !screen.words().iter().any(|words| words.starts_with("Your account")), "{with}: only its name is the same");
    }
}

#[test]
fn both_sides_of_a_trade_are_in_view_with_short_names() {
    let mut screen = all();
    screen.cards("https://steamcommunity.com/id/lowtide\"");
    screen.confirmations();
    let end = screen.place("Approve").y - 30.0;
    for name in ["Keeper", "Beacon", "Drifter", "Foghorn", "Lantern", "Moonfruit", "Retrofruit"] {
        assert!(screen.has(name) && screen.place(name).y < end, "{name}: {:?}", screen.words());
    }
    screen.point(screen.place("Keeper"));
    for words in ["Keeper", "Harbour Lights", "Trading Card"] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
    assert!(!screen.has("Steam"));
    screen.point(screen.place("Moonfruit"));
    for words in ["Fruit", "Tastes of summer", "Does not drop anymore."] {
        assert!(screen.has(words), "{words} isn't in {:?}", screen.words());
    }
}

#[test]
fn a_full_trade_keeps_both_sides_in_view() {
    let mut screen = all();
    screen.full();
    screen.confirmations();
    let of = |screen: &Screen, words: &str| screen.places(words).into_iter().filter(|at| at.x > 394.0).collect::<Vec<_>>();
    // The same thing is one line, and the heads still say how many there are in all.
    assert!(screen.has("48") && screen.has("11") && of(&screen, "Harbour cap").len() == 2 && of(&screen, "×4").len() > 1);
    let heads = [screen.place("You give"), screen.place("You get")];
    let last = of(&screen, "Paper Lantern").into_iter().find(|at| at.x > heads[1].x).unwrap();
    for _ in 0..12 {
        assert_eq!([screen.place("You give"), screen.place("You get")], heads);
        // All that's got fits, so it stays where it is.
        assert!(of(&screen, "Paper Lantern").iter().any(|at| (at.y - last.y).abs() < 1.0 && at.x > heads[1].x));
        screen.scroll(-60.0);
    }
    // What's under the head can't be pointed at.
    screen.point(heads[0] + vec2(0.0, 4.0));
    assert!(!screen.has("The Harbour Collection"));
    screen.point(of(&screen, "Fern mask").into_iter().find(|at| at.x > heads[1].x).unwrap());
    assert!(screen.has("The Harbour Collection") && screen.has("Well-Worn"));
}

#[test]
fn a_trade_for_nothing_says_so() {
    let mut screen = all();
    screen.gift();
    screen.confirmations();
    assert!(screen.has("You get nothing") && screen.has("Deep Water") && !screen.has("You get"), "{:?}", screen.words());
    // Two beside each other, as there's nothing on the other side.
    assert!((screen.place("Harbour cap").y - screen.place("Night opal").y).abs() < 1.0);
}

#[test]
fn nothing_is_approved_before_all_of_it_is_there() {
    use swap::{pretend::Upset, web::Silence};
    let mut screen = all();
    let site = screen.cards("https://steamcommunity.com/id/lowtide\"");
    screen.confirmations();
    // One picture is on its way again.
    let which = screen.app.waiting.pictures.keys().find(|at| at.contains("/gem/")).unwrap().clone();
    let had = screen.app.waiting.pictures.remove(&which).unwrap();
    screen.wait(1.0);
    screen.press("Approve");
    screen.settle();
    assert!(site.answered().is_empty() && screen.has("Lowtide"));
    screen.app.waiting.pictures.insert(which, had);
    screen.wait(0.1);
    screen.press("Approve");
    screen.settle();
    assert_eq!(site.answered(), [("0".to_owned(), true)]);
    // Neither before any of it was asked for, nor while something further down isn't there.
    let thing = |n: u64| swap::confirm::Thing { picture: format!("{n}"), name: None, which: Some((730, n, 0)) };
    let inside = swap::confirm::Inside { give: vec![thing(1), thing(2)], ..Default::default() };
    assert_eq!(confirm_page::Waiting::default().coming(&inside), (true, false));
    // What never comes is said, and doesn't hold it up for good.
    let mut screen = all();
    let site = screen.cards("https://steamcommunity.com/id/lowtide\"");
    site.upset(Upset { at: "itemclasshover/2923300/61", done: false, instead: Err(Silence) });
    screen.confirmations();
    assert!(screen.words().iter().any(|words| words.contains("can’t be shown")) && !screen.has("Retrofruit") && screen.has("No name"));
    // Above what's in it, where it's seen before anything is pressed.
    let bar = screen.texts.iter().find(|(words, _)| words.contains("can’t be shown")).unwrap().1.top();
    assert!(bar < screen.place("You give").y && screen.has("Give 2 items"));
    screen.wait(1.0);
    screen.press("Decline");
    screen.settle();
    assert_eq!(site.answered(), [("0".to_owned(), false)]);
}

#[test]
fn a_click_as_the_last_item_comes_doesnt_approve() {
    let mut screen = all();
    let site = slowly(&mut screen, "a0", 250);
    screen.open(false);
    screen.press("Confirmations");
    let coming = |screen: &Screen| screen.app.waiting.still_coming();
    let mut waited = false;
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if coming(&screen) == Some(false) {
            break;
        }
        waited |= coming(&screen) == Some(true);
        std::thread::sleep(Duration::from_millis(4));
        screen.frame(Vec::new());
    }
    assert!(waited && coming(&screen) == Some(false));
    // This is the first moment that all of it is there.
    let at = screen.place("Approve");
    let quick = |screen: &mut Screen| [true, false].into_iter().for_each(|pressed| screen.button(at, pressed));
    quick(&mut screen);
    screen.settle();
    assert!(site.answered().is_empty(), "{:?}", site.answered());
    // A moment later it counts.
    quick(&mut screen);
    screen.settle();
    assert_eq!(site.answered(), [("1".to_owned(), true)]);
}

#[test]
fn looking_again_only_asks_for_names_it_hasnt_got() {
    use swap::pretend::{Upset, page};
    let mut screen = all();
    let site = screen.site_of("a0");
    // One of them doesn't come.
    site.upset(Upset { at: "itemclasshover", done: false, instead: Ok(page("Too many")) });
    screen.confirmations();
    let names = |site: &swap::pretend::Pretend| site.log().iter().filter(|path| path.contains("itemclasshover")).count();
    assert_eq!((names(&site), screen.app.waiting.abouts.len()), (3, 2));
    for asked in [1, 0] {
        screen.click(pos2(366.0, 30.0));
        screen.settle();
        assert_eq!((names(&site), screen.app.waiting.abouts.len()), (asked, 3));
    }
}

#[test]
fn a_huge_trade_fits() {
    let mut screen = all();
    screen.fill();
    screen.confirmations_of("Hollowpine");
    screen.settle();
    // All of it is there without having been scrolled through.
    assert!((100..227).all(|n| screen.app.waiting.abouts.contains_key(&(730, n, 0))));
    let area = Rect::from_min_size(Pos2::ZERO, screen.size());
    let long = "Fern mask";
    for _ in 0..40 {
        for at in screen.places(long) {
            // The list beside it has some of the same name.
            if at.x < 394.0 || !(150.0..500.0).contains(&at.y) {
                continue;
            }
            screen.point(at);
            let card: Vec<_> = screen.texts.iter().filter(|(t, _)| t == "Counter-Strike 2" || t == "Wear" || t.starts_with("Worn by")).collect();
            assert!(card.len() >= 3, "no card at {at:?}: {:?}", screen.words());
            assert!(card.iter().all(|(_, place)| area.shrink(8.0).contains_rect(*place) && !place.contains(at)), "{card:?}");
        }
        screen.scroll(-220.0);
    }
    screen.settle();
    // All of it is named by the time it's been scrolled through.
    assert!(screen.places(long).iter().filter(|at| at.x > 394.0).count() > 6);
}

#[test]
fn without_a_key_it_can_be_set_up() {
    let mut screen = all();
    screen.confirmations_of("Lowtide");
    assert!(screen.has("Not set up yet") && screen.has("Use a maFile"));
}

#[test]
fn signing_in_is_kept_in_the_store_and_locking_forgets_the_rest() {
    let mut screen = all();
    screen.confirmations();
    let kept = screen.app.contents.accounts[0].session.clone();
    assert!(!kept.is_empty());
    let bytes = vault::read(&vault::file(&screen.app.folder)).unwrap();
    assert!(vault::open(&bytes, "made up only").unwrap().0.accounts[0].session == kept);
    assert!(!bytes.windows(kept.show().len()).any(|part| part == kept.show().as_bytes()));
    // Whatever arrives after locking is dropped.
    screen.press("Mossbear");
    screen.app.lock_up();
    std::thread::sleep(Duration::from_millis(60));
    screen.wait(0.5);
    assert!(screen.app.waiting.many("a0").is_none() && screen.app.page == Page::Main);
    assert!(!screen.has("Mossbear") && screen.app.contents.accounts.is_empty());
}

#[test]
fn another_key_takes_its_way_of_approving_along() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    screen.press("Password");
    screen.press("My phone");
    screen.press("Save");
    screen.press("Save anyway");
    let account = &screen.app.contents.accounts[1];
    assert!(account.secret.is_empty() && account.identity.is_empty());
}

#[test]
fn the_same_key_again_keeps_its_way_of_approving() {
    let mut screen = all();
    screen.app.contents.accounts[1].device = "android:made-up".into();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    let before = screen.app.contents.accounts[1].clone();
    // The second is the same one in hex.
    for key in [before.secret.show(), "000102030405060708090a0b0c0d0e0f10111213"] {
        screen.press("Password");
        let y = screen.place("Should match the code in your Steam app").y - 38.0;
        screen.click(pos2(801.0, y));
        assert!(screen.has("Drop a maFile"));
        screen.click(pos2(600.0, 520.0));
        screen.frame(vec![E::Paste(key.into())]);
        screen.wait(0.5);
        screen.press("Save");
        let account = &screen.app.contents.accounts[1];
        assert!(account.secret.show() == key && account.identity == before.identity && account.device == before.device);
    }
}

#[test]
fn it_rests_while_the_confirmations_are_open() {
    let mut screen = all();
    screen.confirmations();
    screen.wait(1.0);
    assert!(screen.delay >= Duration::from_millis(5), "{:?}", screen.delay);
}

/// On the big name at the top of their page, which is the one furthest to the right.
fn press_name(screen: &mut Screen, name: &str) {
    let at = screen.texts.iter().filter(|(t, _)| t == name).max_by(|a, b| a.1.left().total_cmp(&b.1.left())).unwrap().1.center();
    screen.click(at);
}

#[test]
fn a_nickname_is_typed_over_the_name() {
    let mut screen = all();
    let name = |screen: &Screen, at: usize| screen.app.contents.accounts[at].name.clone();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    press_name(&mut screen, "Lowtide");
    screen.write("  Trading ");
    screen.key(Key::Enter);
    assert_eq!(name(&screen, 2), "Trading");
    // Who that is on Steam is still there on the page, and the list says whose it is by the username.
    assert!(screen.has("lowtide_demo") && screen.words().iter().any(|w| w.ends_with("·  Lowtide")), "{:?}", screen.words());
    let bytes = vault::read(&vault::file(&screen.app.folder)).unwrap();
    assert_eq!(vault::open(&bytes, "made up only").unwrap().0.accounts[2].name, "Trading");
    // Typing again starts over, and Escape forgets it without closing anything.
    press_name(&mut screen, "Trading");
    screen.write("Other");
    screen.key(Key::Escape);
    assert_eq!(name(&screen, 2), "Trading");
    assert!(screen.app.settings.is_some() && screen.has("Trading"));
    // Going to someone else keeps it, for the one it was typed for.
    press_name(&mut screen, "Trading");
    screen.write("Alt");
    screen.press("Kestrel");
    assert_eq!((name(&screen, 2).as_str(), name(&screen, 4).as_str()), ("Alt", ""));
    // So does another page.
    press_name(&mut screen, "Kestrel");
    screen.write("Bird");
    screen.press("General");
    assert_eq!(name(&screen, 4), "Bird");
    // With nothing in it, it's what Steam calls them again.
    screen.press("Accounts");
    screen.press("Bird");
    press_name(&mut screen, "Bird");
    screen.key(Key::Backspace);
    screen.key(Key::Enter);
    assert_eq!(name(&screen, 4), "");
    assert!(screen.has("Kestrel"));
    // Closing the window keeps it too.
    press_name(&mut screen, "Kestrel");
    screen.write("Last");
    screen.app.close();
    assert_eq!(name(&screen, 4), "Last");
}

#[test]
fn a_nickname_is_found_and_sorted_by() {
    let mut screen = Screen::new(nicknamed(), 1.0);
    screen.app.prefs.sort = Sort::Name;
    screen.open(false);
    let top = |screen: &Screen, name: &str| screen.place(name).y;
    assert!(top(&screen, "Trading") < top(&screen, "Alt 1") && top(&screen, "Alt 1") < top(&screen, "Alt 2") && top(&screen, "Alt 2") < top(&screen, "Dustline"));
    for looked_for in ["alt 2", "emberf"] {
        screen.write(looked_for);
        assert!(screen.has("Alt 2") && !screen.has("Alt 1"), "{:?}", screen.words());
        screen.key(Key::Escape);
    }
}

/// The one at the bottom, if there are several.
fn lowest(screen: &Screen, words: &str) -> Pos2 {
    screen.texts.iter().filter(|(t, _)| t == words).map(|(_, r)| r.center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
}

#[test]
fn the_recovery_code_is_copied_but_never_shown() {
    let mut screen = Screen::new(nicknamed(), 1.0);
    screen.settings(Section::Accounts);
    screen.press("Trading");
    assert!(screen.has("Kept here"));
    screen.press("Recovery code");
    assert!(screen.has("Copied"));
    screen.press("Recovery");
    screen.press("Kept here");
    assert!(screen.words().iter().all(|w| !w.contains("00000")));
    assert_eq!(*screen.copied.borrow(), ["R00000"; 2]);
}

#[test]
fn whoever_has_no_recovery_code_is_marked_until_its_typed() {
    let mut screen = Screen::new(nicknamed(), 1.0);
    let bare = |screen: &Screen| screen.app.contents.accounts.iter().filter(|a| a.lacks_recovery()).count();
    // One has theirs here, and one has their codes on a phone.
    assert_eq!(bare(&screen), 9);
    screen.settings(Section::Accounts);
    screen.press("Alt 1");
    assert!(screen.has("Missing"));
    screen.press("Recovery code");
    assert!(screen.has("Also missing") && screen.app.settings.as_ref().unwrap().in_use());
    // Not yet a whole one.
    screen.write("1");
    screen.write("x");
    screen.write("23");
    screen.press("Save");
    screen.key(Key::Enter);
    assert!(screen.app.contents.accounts[2].recovery.is_empty() && screen.has("Also missing"));
    screen.click(screen.place("R"));
    screen.key(Key::Backspace);
    screen.write("3");
    screen.write("456");
    screen.key(Key::Enter);
    assert_eq!(screen.app.contents.accounts[2].recovery.show(), "R12345");
    assert!(screen.has("Kept here") && screen.words().iter().all(|w| !w.contains("12345")));
    assert_eq!(bare(&screen), 8);
}

#[test]
fn a_recovery_code_is_pasted_whole() {
    for pasted in ["R54321", " r54321\r\n", "54321", "R-54 321"] {
        let mut screen = all();
        screen.settings(Section::Accounts);
        screen.press("Lowtide");
        screen.press("Recovery code");
        screen.write("9");
        screen.frame(vec![E::Paste(pasted.into())]);
        screen.wait(0.3);
        screen.press("Save");
        assert_eq!(screen.app.contents.accounts[2].recovery.show(), "R54321", "{pasted:?}");
    }
}

#[test]
fn a_recovery_code_half_typed_is_forgotten() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Recovery code");
    screen.write("123");
    // Another one that lacks it starts empty.
    screen.click(lowest(&screen, "Northwind"));
    assert!(!screen.has("1") && screen.has("Also missing"));
    screen.write("45");
    screen.key(Key::Escape);
    assert!(screen.app.open && screen.has("Missing"));
    screen.press("Recovery code");
    assert!(!screen.has("4"));
    screen.write("6");
    screen.app.lock_up();
    screen.wait(0.5);
    assert!(!matches!(screen.app.settings.as_ref().map(|s| &s.view), Some(View::Recovery(_))));
    assert!(screen.app.contents.accounts.iter().all(|a| a.recovery.is_empty()));
}

#[test]
fn one_that_is_kept_elsewhere_isnt_asked_for() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Recovery code");
    screen.press("It’s kept elsewhere");
    assert!(screen.has("Kept elsewhere") && !screen.app.contents.accounts[2].lacks_recovery());
    screen.press("Remove");
    assert!(!screen.has("You could be locked out"));
    screen.press("Keep");
    // It can be taken back.
    screen.press("Recovery");
    screen.press("I don’t have it");
    assert!(screen.has("Missing") && screen.app.contents.accounts[2].lacks_recovery());
}

#[test]
fn what_goes_with_someone_is_said_before() {
    let mut screen = Screen::new(nicknamed(), 1.0);
    screen.settings(Section::Accounts);
    // The only copy can still be copied.
    screen.press("Trading");
    screen.press("Remove");
    assert!(screen.has("Remove Trading?") && screen.has("This may be your only copy"));
    screen.press("Copy");
    assert_eq!(*screen.copied.borrow(), ["R00000"]);
    screen.press("Remove");
    assert!(screen.app.account("a1").is_none());
    // Without one it can still be typed.
    screen.press("Alt 1");
    screen.press("Remove");
    assert!(screen.has("You could be locked out"));
    screen.press("Add");
    assert!(screen.has("Also missing") && screen.app.account("a2").is_some());
    // Nothing goes with one whose codes are on a phone.
    screen.press("Kestrel");
    assert!(!screen.has("Missing"));
    screen.press("Remove");
    assert!(screen.has("Remove Kestrel?") && !screen.has("You could be locked out"));
}

#[test]
fn a_key_that_would_be_gone_for_good_is_asked_about() {
    let mut screen = Screen::new(nicknamed(), 1.0);
    screen.settings(Section::Accounts);
    screen.press("Alt 1");
    screen.press("Password");
    screen.press("My phone");
    let at = screen.place("Save");
    screen.click(at);
    assert!(screen.has("You could be\nlocked out") && !screen.app.contents.accounts[2].secret.is_empty());
    // Thought better of it.
    screen.press("In Swap");
    assert!(!screen.has("Save anyway"));
    screen.press("My phone");
    screen.press("Save");
    screen.press("Save anyway");
    assert!(screen.app.contents.accounts[2].secret.is_empty());
    // With a recovery code there's a way back, and it stays.
    screen.press("Trading");
    screen.press("Password");
    screen.press("My phone");
    screen.press("Save");
    let account = &screen.app.contents.accounts[1];
    assert!(account.secret.is_empty() && account.recovery.show() == "R00000");
}

#[test]
fn a_recovery_code_goes_with_the_key_its_for() {
    let form = |screen: &mut Screen| {
        screen.settings(Section::Accounts);
        screen.press("Trading");
        screen.press("Password");
        let y = screen.place("Should match the code in your Steam app").y - 38.0;
        screen.click(pos2(801.0, y));
        screen.click(pos2(600.0, 520.0));
    };
    // Another key without one: said first.
    let mut screen = Screen::new(nicknamed(), 1.0);
    form(&mut screen);
    screen.frame(vec![E::Paste(KEYS[0].into())]);
    screen.wait(0.4);
    screen.press("Save");
    assert!(screen.has("Its recovery code\ngoes too") && screen.app.contents.accounts[1].recovery.show() == "R00000");
    screen.press("Save anyway");
    let account = &screen.app.contents.accounts[1];
    assert!(account.recovery.is_empty() && account.lacks_recovery() && account.secret.show() == KEYS[0]);
    // With its own there's nothing to say.
    let mut screen = Screen::new(nicknamed(), 1.0);
    form(&mut screen);
    let file = format!(r#"{{"shared_secret":"{}","revocation_code":"R11111","account_name":"hollowpine_demo"}}"#, KEYS[0]);
    screen.frame(vec![E::Paste(file)]);
    screen.wait(0.4);
    screen.press("Save");
    assert_eq!(screen.app.contents.accounts[1].recovery.show(), "R11111");
}

#[test]
fn a_shortcut_is_heard_and_taken_away_again() {
    let mut screen = all();
    screen.settings(Section::General);
    let strike = |screen: &mut Screen, key: Key, modifiers: egui::Modifiers| {
        screen.frame(vec![E::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        screen.wait(0.4);
    };
    screen.press("Shortcut");
    strike(&mut screen, Key::C, egui::Modifiers::CTRL);
    assert!(screen.app.prefs.shortcut.is_none() && screen.has("Press the keys"));
    strike(&mut screen, Key::S, egui::Modifiers::CTRL | egui::Modifiers::ALT);
    assert_eq!(screen.app.prefs.shortcut, Some((keys::CTRL | keys::ALT, 0x53)));
    let keys_shown = |screen: &Screen| ["Ctrl", "Alt", "S"].iter().all(|key| screen.has(key));
    assert!(keys_shown(&screen));
    assert_eq!(Prefs::load(&screen.app.folder.join("settings.json")).shortcut, screen.app.prefs.shortcut);
    assert_eq!(screen.app.asked, screen.app.prefs.shortcut);
    // Leaving the page while it listens gives the old ones back.
    screen.press("Shortcut");
    assert!(screen.app.asked.is_none());
    screen.press("Security");
    assert_eq!(screen.app.asked, screen.app.prefs.shortcut);
    screen.press("General");
    // Escape leaves it as it was, and the window open.
    screen.press("Shortcut");
    screen.key(Key::Escape);
    assert!(keys_shown(&screen) && screen.app.settings.is_some());
    let cross = pos2(SETTINGS.x - 24.0 - 22.0, screen.place("Shortcut").y);
    screen.click(cross);
    assert!(screen.app.prefs.shortcut.is_none() && !screen.has("Ctrl"));
    // Someone else has them.
    screen.app.prefs.shortcut = Some((3, 0x53));
    screen.tell.send(Event::Refused).unwrap();
    screen.wait(0.4);
    assert!(screen.app.prefs.shortcut.is_none() && screen.has("Another app has those keys"));
}

#[test]
fn it_locks_when_closed_if_asked_but_keeps_what_was_copied() {
    let mut screen = all();
    screen.open(false);
    screen.app.close();
    assert!(screen.app.lock.is_some());
    screen.app.prefs.shut = true;
    screen.open(false);
    assert!(screen.app.lock.is_some());
    screen.app.close();
    assert!(screen.app.lock.is_none() && screen.app.contents.accounts.is_empty());
}

#[test]
fn covered_codes_show_only_while_pointed_at() {
    let mut screen = all();
    screen.app.prefs.covered = true;
    screen.open(false);
    let code = guard::code(&Secret::new(KEYS[0]), NOW).unwrap();
    assert!(!screen.has(&code) && screen.has("•••••"));
    screen.point(screen.place("•••••"));
    assert!(screen.has(&code));
    screen.press(&code);
    assert_eq!(*screen.copied.borrow(), [code.clone()]);
    screen.settings(Section::Accounts);
    screen.point(pos2(5.0, 5.0));
    assert!(!screen.has(&code));
}

#[test]
fn the_wheel_goes_back_to_whoever_was_there_before() {
    let mut screen = all();
    screen.tell.send(Event::Middle).unwrap();
    screen.wait(0.2);
    assert!(!screen.app.back, "only if asked for");
    assert!(screen.app.settings.is_some(), "otherwise it's for the settings");
    screen.app.close();
    screen.app.prefs.wheel = true;
    screen.app.prefs.close_after = true;
    screen.tell.send(Event::Middle).unwrap();
    screen.frame(Vec::new());
    assert!(screen.app.back);
    screen.open(false);
    assert_eq!(screen.app.run.as_ref().map(|run| run.title.as_str()), Some("Hollowpine"));
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.run.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
        screen.frame(Vec::new());
    }
    assert!(screen.app.halt.is_none() && !screen.app.open, "it closes by itself");
}

#[test]
fn a_page_and_the_background_dont_go_together() {
    let mut screen = all();
    screen.settings(Section::Switching);
    screen.press("Open Steam in the background");
    assert!(screen.app.prefs.quiet);
    screen.press("Library");
    assert!(!screen.app.prefs.quiet && screen.app.prefs.then == Then::Library);
    screen.press("Open Steam in the background");
    assert!(screen.app.prefs.quiet && screen.app.prefs.then == Then::Nothing);
}

/// Everyone in the popup's list from the top down: their name, what's under it and when they were last used.
fn listed(screen: &Screen) -> Vec<(String, String, u64)> {
    let accounts = &screen.app.contents.accounts;
    screen.app.others("").iter().map(|i| (accounts[*i].title().into(), accounts[*i].login.clone(), screen.app.seen(&accounts[*i]).used)).collect()
}

#[test]
fn the_settings_fit_on_a_low_screen() {
    // 1366 x 768 at 125%, and 1920 x 1080 at 200%.
    for high in [566.0, 492.0] {
        let page = |section: Section| {
            let mut screen = all();
            screen.high = high;
            screen.settings(section);
            screen
        };
        let fits = |screen: &Screen, words: &str| {
            let rect = screen.texts.iter().find(|(t, _)| t == words).unwrap_or_else(|| panic!("no {words} at {high}: {:?}", screen.words())).1;
            assert!(rect.bottom() < high - 6.0, "{words} is cut off at {high}: {rect:?}");
        };
        for (section, last) in [(Section::Switching, None), (Section::General, None), (Section::Security, Some("Backups")), (Section::About, None)] {
            let mut screen = page(section);
            fits(&screen, "About");
            assert!(!screen.has("Quit"), "that's in the icon's menu");
            screen.frame(vec![E::PointerMoved(pos2(600.0, 300.0))]);
            screen.scroll(-300.0);
            screen.wait(0.5);
            let room = screen.texts.iter().filter(|(_, rect)| rect.left() > 200.0).map(|(_, rect)| rect.bottom()).fold(0.0, f32::max);
            assert!(room < high - 6.0, "{section:?} ends at {room} of {high}");
            if let Some(last) = last {
                fits(&screen, last);
            }
        }
        let mut screen = all();
        screen.high = high;
        screen.confirmations();
        fits(&screen, "Decline");
        fits(&screen, "Approve");
        let mut screen = page(Section::Accounts);
        screen.press("Add account");
        fits(&screen, "Type it in");
        screen.press("Type it in");
        fits(&screen, "Cancel");
    }
}

#[test]
fn whoever_is_out_of_order_has_a_star_and_a_line_below_them() {
    let mut screen = all();
    screen.app.contents.accounts[6].favourite = true;
    screen.open(false);
    let people = listed(&screen);
    let on_top = people.iter().take_while(|(_, login, _)| screen.app.contents.accounts.iter().any(|a| a.favourite && a.login == *login)).count();
    assert_eq!(on_top, 2);
    // Each part by itself goes from the last one used to the first.
    for part in [&people[..on_top], &people[on_top..]] {
        assert!(part.is_sorted_by(|a, b| a.2 >= b.2), "{part:?}");
    }
    assert!(people[on_top - 1].2 < people[on_top].2, "it's only worth testing if they'd be in another order otherwise");
    let top = |screen: &Screen, name: &str| screen.texts.iter().find(|(t, _)| t == name).unwrap().1.top();
    let apart = |screen: &Screen, people: &[(String, String, u64)], at: usize| top(screen, &people[at + 1].0) - top(screen, &people[at].0);
    // Names stand on whole dots.
    assert!((apart(&screen, &people, 0) - 48.0).abs() < 1.5);
    assert!((apart(&screen, &people, 1) - 48.0 - list::GAP).abs() < 1.5);
    // Without the setting there's nothing to explain.
    screen.app.prefs.favourites_first = false;
    screen.wait(0.5);
    let people = listed(&screen);
    assert!(people.is_sorted_by(|a, b| a.2 >= b.2));
    assert!((apart(&screen, &people, 1) - 48.0).abs() < 1.5);
}

#[test]
fn two_with_the_same_name_can_be_told_apart() {
    let mut screen = all();
    for at in [1, 2] {
        screen.app.contents.accounts[at].name = "Harbour".into();
    }
    screen.open(false);
    assert_eq!(screen.places("Harbour").len(), 2);
    assert!(screen.has("hollowpine_demo") && screen.has("lowtide_demo"));
    assert!(!screen.has("Counter-Strike 2"), "the last game says nothing about whose it is");
    screen.settings(Section::Accounts);
    assert!(screen.has("hollowpine_demo") && screen.has("lowtide_demo"));
    screen.confirmations();
    screen.press("Northwind");
    assert!(screen.has("hollowpine_demo"));
}

#[test]
fn it_only_makes_a_sound_once_thats_switched_on() {
    let mut screen = all();
    let code = guard::code(&Secret::new(KEYS[0]), NOW).unwrap();
    screen.open(false);
    screen.press(&code);
    assert!(!screen.copied.borrow().is_empty() && screen.heard.borrow().is_empty());
    screen.settings(Section::General);
    screen.press("Normal");
    screen.press("Favourites first");
    screen.app.copy("anything", "made up");
    screen.press("Quiet");
    screen.press("Off");
    screen.press("Favourites first");
    let heard: Vec<_> = screen.heard.borrow().iter().map(|file| file.as_ptr()).collect();
    let made = [(Sound::Copy, Volume::Normal), (Sound::Switch, Volume::Normal), (Sound::Copy, Volume::Normal), (Sound::Copy, Volume::Quiet)];
    assert_eq!(heard, made.map(|(which, volume)| sounds::wav(which, volume).as_ptr()));
}

#[test]
fn the_popup_grows_and_shrinks_on_its_lower_edge() {
    let mut screen = all();
    screen.open(false);
    let before = screen.size().y;
    let at = screen.place("Hollowpine");
    screen.point(at);
    screen.button(at, true);
    screen.button(at, false);
    assert!(screen.app.run.is_some());
    // The window is still as big as it was while what's in it gets smaller.
    let mut sizes = vec![screen.size().y];
    for _ in 0..60 {
        screen.frame(Vec::new());
        sizes.push(screen.size().y);
    }
    let small = screen.app.whole().y;
    assert!(small < before && sizes[..6].iter().all(|size| *size == before) && sizes[59] == small, "{sizes:?}");
    let steps = sizes.windows(2).filter(|two| two[0] != two[1]).count();
    assert_eq!(steps, 1, "the window itself changes once: {sizes:?}");
}

#[test]
fn everyone_glides_into_another_order() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    let place = |screen: &Screen, name: &str| screen.texts.iter().filter(|(t, r)| t == name && r.left() < 400.0).map(|(_, r)| r.top()).fold(f32::MAX, f32::min);
    let from = place(&screen, "Dustline");
    screen.app.sort_by(Sort::Name);
    screen.frame(Vec::new());
    screen.frame(Vec::new());
    screen.frame(Vec::new());
    screen.frame(Vec::new());
    let on_the_way = place(&screen, "Dustline");
    screen.wait(0.5);
    let to = place(&screen, "Dustline");
    assert!(to < on_the_way && on_the_way < from, "{from} {on_the_way} {to}");
}

#[test]
fn a_quick_press_copies_the_code_and_not_the_dots() {
    let mut screen = all();
    screen.app.prefs.covered = true;
    screen.open(false);
    let row = screen.place("Hollowpine");
    let end = pos2(screen.size().x - look::ROOM - 40.0, row.y + 8.0);
    screen.point(row);
    // No time for the dots to turn into the code.
    screen.button(end, true);
    screen.button(end, false);
    let copied = screen.copied.borrow().clone();
    assert_eq!(copied, [guard::code(&Secret::new(KEYS[1]), NOW).unwrap()]);
}

#[test]
fn a_popup_without_the_focus_goes_when_someone_clicks_beside_it() {
    let mut screen = all();
    screen.open(false);
    screen.tell.send(Event::Beside).unwrap();
    screen.app.take_events();
    assert!(!screen.app.open);
    // The settings are an ordinary window, and stay.
    screen.settings(Section::General);
    screen.tell.send(Event::Beside).unwrap();
    screen.app.take_events();
    assert!(screen.app.open && screen.app.settings.is_some());
}

#[test]
fn what_was_typed_cant_be_had_back_after_closing() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Password");
    for part in ["also ", "made ", "up"] {
        screen.write(part);
        screen.wait(1.5);
    }
    let dots = |screen: &Screen| screen.words().iter().any(|w| w.contains("••••"));
    assert!(dots(&screen));
    screen.app.close();
    // Someone else's, straight from the popup.
    screen.open(false);
    screen.app.halt = Some(("a3".into(), Halt::Failed(Fail::WrongPassword)));
    screen.wait(0.3);
    screen.press("Change it");
    screen.frame(vec![E::Key { key: Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND | egui::Modifiers::CTRL }]);
    screen.wait(0.2);
    assert!(screen.has("New password") && !dots(&screen), "{:?}", screen.words());
}

#[test]
fn locking_windows_counts_while_its_being_unlocked() {
    let mut screen = all();
    let (folder, mut lock) = (screen.app.folder.clone(), lock());
    vault::save(&folder, &mut screen.app.contents, &mut lock, NOW).unwrap();
    screen.app.lock_up();
    screen.open(false);
    screen.write("made up only");
    screen.frame(vec![E::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    screen.tell.send(Event::Locked).unwrap();
    for _ in 0..300 {
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(Vec::new());
    }
    assert!(screen.app.lock.is_none());
}

/// Presses without pointing at it first, the way a hand that's already there does.
fn strike(screen: &mut Screen, at: Pos2) {
    for pressed in [true, false] {
        screen.button(at, pressed);
    }
}

fn strike_words(screen: &mut Screen, words: &str) {
    let at = screen.place(words);
    strike(screen, at);
}

/// Steam takes this long over everything.
fn slowly(screen: &mut Screen, id: &str, milliseconds: u64) -> Arc<swap::pretend::Pretend> {
    let account = screen.app.account(id).unwrap().clone();
    let site = Arc::new(local::waiting(screen.app.source.as_ref().unwrap(), &account, screen.app.now()).taking(Duration::from_millis(milliseconds)));
    screen.app.waiting.made_up.insert(id.into(), site.clone());
    site
}

#[test]
fn it_still_locks_after_someone_was_taken_away_while_answering() {
    let mut screen = all();
    screen.confirmations();
    let site = slowly(&mut screen, "a0", 900);
    strike_words(&mut screen, "Decline");
    for words in ["Accounts", "Northwind", "Remove"] {
        screen.wait(0.35);
        strike_words(&mut screen, words);
    }
    screen.wait(0.35);
    assert!(screen.app.waiting.answering());
    strike_words(&mut screen, "Remove");
    assert!(screen.app.account("a0").is_none());
    while Arc::strong_count(&site) > 2 {
        std::thread::sleep(Duration::from_millis(10));
    }
    screen.wait(0.2);
    screen.app.prefs.shut = true;
    screen.app.close();
    assert!(screen.app.lock.is_none());
}

#[test]
fn whoever_is_taken_away_isnt_signed_in_any_further() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Remove");
    let (_send, news) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Password, stop: stop.clone(), news });
    screen.wait(0.1);
    screen.press("Remove");
    assert!(stop.load(Ordering::Relaxed));
}

#[test]
fn what_steam_says_about_who_it_was_before_isnt_taken_for_who_it_is_now() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    slowly(&mut screen, "a0", 150);
    screen.row_now();
    let old = screen.site("a0");
    screen.press("Accounts");
    screen.press("Northwind");
    screen.press("Password");
    screen.press("northwind_demo");
    screen.write("2");
    screen.press("Save");
    assert_ne!(screen.app.contents.accounts[0].login, "northwind_demo");
    assert_eq!(screen.app.local.facts.get("a0").and_then(|fact| fact.steam), None, "nor who that was");
    screen.press("Accounts");
    screen.press("Confirmations");
    screen.settle();
    // The key it's approved with went with who it belonged to.
    assert!(screen.has("Not set up yet"), "{:?}", screen.words());
    while Arc::strong_count(&old) > 1 {
        std::thread::sleep(Duration::from_millis(10));
    }
    screen.wait(0.3);
    assert!(screen.has("Not set up yet"), "{:?}", screen.words());
}

#[test]
fn a_sale_that_goes_while_all_are_asked_about_answers_nothing_else() {
    use swap::pretend::{Upset, page};
    let mut screen = all();
    screen.confirmations();
    screen.press("Approve all");
    let cancel = screen.place("Cancel");
    screen.site("a0").upset(Upset { at: "getlist", done: false, instead: Ok(page(r#"{"success":true,"conf":[{"id":"1","nonce":"n0","type":2,"headline":"Mossbear","creation_time":5}]}"#)) });
    strike(&mut screen, pos2(366.0, 30.0));
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.waiting.many("a0") == Some(1) && !screen.app.waiting.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
        screen.frame(Vec::new());
    }
    // The trade has come up under the pointer, with its own two buttons.
    screen.frame(Vec::new());
    assert!(screen.has("Decline"));
    strike(&mut screen, cancel);
    screen.settle();
    assert!(screen.site("a0").answered().is_empty());
}

#[test]
fn cancelling_after_the_open_one_went_shows_what_is_left() {
    use swap::pretend::{Upset, page};
    let mut screen = all();
    screen.confirmations();
    screen.press("Approve all");
    // Taken back in the meantime.
    screen.site("a0").upset(Upset { at: "getlist", done: false, instead: Ok(page(r#"{"success":true,"conf":[{"id":"2","nonce":"n1","type":3,"headline":"Harbour crate","creation_time":5},{"id":"3","nonce":"n2","type":3,"headline":"Other crate","creation_time":4}]}"#)) });
    screen.click(pos2(366.0, 30.0));
    screen.settle();
    assert!(screen.has("Approve 2"));
    screen.press("Cancel");
    assert!(!screen.has("Nothing waiting") && screen.has("Decline"), "{:?}", screen.words());
}

#[test]
fn the_accounts_to_choose_from_are_closed_after_going_elsewhere() {
    let mut screen = all();
    screen.confirmations();
    screen.press("Northwind");
    assert!(screen.has("Hollowpine"));
    screen.press("Accounts");
    screen.press("Confirmations");
    screen.settle();
    assert!(!screen.has("Hollowpine"), "{:?}", screen.words());
}

#[test]
fn an_answer_that_arrives_leaves_open_what_is_read_by_then() {
    let mut screen = all();
    screen.confirmations();
    slowly(&mut screen, "a0", 700);
    strike_words(&mut screen, "Approve");
    strike_words(&mut screen, "Web API key");
    assert!(screen.app.waiting.answering());
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.waiting.many("a0") == Some(3) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(Vec::new());
    }
    screen.settle();
    assert_eq!(screen.app.waiting.many("a0"), Some(3));
    assert!(screen.has("Register API Key"), "{:?}", screen.words());
}

#[test]
fn unlocking_goes_back_to_what_was_waiting() {
    let mut screen = all();
    screen.confirmations();
    let (contents, lock) = (screen.app.contents.clone(), lock());
    screen.app.lock_up();
    screen.wait(0.5);
    screen.app.unlocked(contents, lock, None);
    screen.settle();
    assert!(screen.has("Mossbear") && !screen.has("No account has its codes here"), "{:?}", screen.words());
}

#[test]
fn a_wrong_password_leads_there_from_their_page_too() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Moonmoth");
    screen.app.halt = Some(("a3".into(), Halt::Failed(Fail::WrongPassword)));
    screen.wait(0.3);
    screen.press("Change it");
    assert!(matches!(&screen.app.settings.as_ref().unwrap().view, View::Form(form) if form.id.as_deref() == Some("a3")));
    assert!(screen.app.halt.is_none() && screen.has("New password"));
}

#[test]
fn the_page_stays_with_whoever_it_was_about() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Remove");
    assert!(screen.has("Remove Northwind?"));
    // Someone else gets signed in meanwhile.
    screen.app.local.signed_in = steam::short(screen.app.contents.accounts[1].steam.unwrap());
    screen.wait(0.3);
    assert!(screen.has("Remove Northwind?"), "{:?}", screen.words());
}

#[test]
fn enter_on_a_code_only_copies_it() {
    let mut screen = all();
    screen.open(false);
    screen.write("o");
    screen.ctx.memory_mut(|m| m.request_focus(Id::unique(("row code", "a1"))));
    screen.wait(0.1);
    screen.key(Key::Enter);
    assert_eq!(*screen.copied.borrow(), [guard::code(&Secret::new(KEYS[1]), NOW).unwrap()]);
    assert!(screen.app.run.is_none() && screen.app.halt.is_none());
}

#[test]
fn enter_goes_to_the_one_the_arrows_are_at() {
    let mut screen = all();
    screen.open(false);
    screen.write("o");
    screen.key(Key::ArrowDown);
    // That's who's signed in already, so there's nowhere to go, and typing goes on.
    screen.key(Key::Enter);
    assert!(screen.app.run.is_none());
    screen.write("w");
    assert_eq!(screen.app.list.search, "ow");
    screen.key(Key::ArrowDown);
    screen.key(Key::Enter);
    assert_eq!(screen.app.run.as_ref().map(|run| run.title.as_str()), Some("Lowtide"));
}

#[test]
fn tab_gets_to_everyone_in_view() {
    let mut screen = all();
    screen.open(false);
    let mut been = Vec::new();
    for _ in 0..16 {
        screen.key(Key::Tab);
        been.extend(screen.ctx.memory(|m| m.focused()));
    }
    for id in ["a1", "a2", "a3"] {
        assert!(been.contains(&Id::unique(("row", id))) && been.contains(&Id::unique(("row code", id))), "{id}");
    }
}

#[test]
fn escape_closes_what_went_wrong_in_one_go() {
    let mut screen = all();
    std::fs::write(screen.folder.join("steam/made-up.json"), r#"{"signed_in":100200300,"playing":102,"names":{"102":"Orbiter"}}"#).unwrap();
    screen.open(false);
    screen.write("low");
    screen.key(Key::Enter);
    assert!(screen.has("Closes Orbiter"));
    screen.key(Key::Escape);
    assert!(!screen.app.open);
}

#[test]
fn the_arrows_dont_mind_a_popup_thats_still_moving() {
    for scale in [1.25, 1.35, 1.5, 1.75] {
        for many in 1..4 {
            let mut screen = Screen::new(accounts(many), scale);
            screen.open(false);
            screen.write("o");
            motion::begin(&screen.ctx, opening());
            for _ in 0..14 {
                screen.frame(vec![E::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
            }
        }
    }
}

/// Nothing can hide from them on Linux, and there the line isn't shown.
#[cfg(windows)]
#[test]
fn hiding_from_screenshots_is_only_shown_as_on_if_windows_does_it() {
    let mut screen = all();
    screen.settings(Section::Security);
    // There's no window here, so Windows can't.
    screen.press("Hide from screenshots");
    assert!(!screen.app.prefs.hidden && screen.has("Windows refused that"));
}

#[test]
fn how_many_wait_is_asked_once_each_time_it_opens() {
    let lists = |site: &swap::pretend::Pretend| site.log().iter().filter(|path| path.contains("getlist")).count();
    let mut screen = all();
    screen.open(false);
    // Nobody ever signed in for this one's, and only a press does that.
    assert!(screen.app.waiting.made_up.is_empty() && screen.app.waiting.many("a0").is_none());
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    screen.app.close();
    screen.app.waiting.forget();
    site.log();
    screen.open(false);
    screen.settle();
    assert_eq!((lists(&site), screen.app.waiting.many("a0")), (1, Some(4)));
    assert!(screen.has("4"));
    assert!(screen.app.settings.is_none() && screen.app.toast.is_none());
    // Right after that it isn't asked again, and staying open doesn't ask either.
    screen.wait(4.0);
    screen.open(false);
    screen.settle();
    assert_eq!((lists(&site), screen.app.waiting.many("a0")), (0, Some(4)));
    // Later it is, but not for the menu, nor if it's switched off.
    screen.app.waiting.calm = None;
    screen.open(true);
    screen.settle();
    assert_eq!(lists(&site), 0);
    screen.app.prefs.count = false;
    screen.app.keep_prefs();
    screen.open(false);
    screen.settle();
    assert_eq!(lists(&site), 0);
    screen.app.prefs.count = true;
    screen.app.keep_prefs();
    screen.open(false);
    screen.settle();
    assert_eq!(lists(&site), 1);
}

#[test]
fn asking_how_many_wait_never_takes_the_password_and_says_nothing_if_it_fails() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    screen.app.waiting.forget();
    // Steam has forgotten who this was.
    site.forget(true);
    site.log();
    screen.heard.borrow_mut().clear();
    screen.app.close();
    screen.open(false);
    screen.settle();
    let log = site.log();
    assert!(!log.is_empty() && !log.iter().any(|path| path.contains("Credentials") || path.contains("RSA")), "{log:?}");
    assert!(screen.app.waiting.many("a0").is_none() && screen.app.toast.is_none() && screen.heard.borrow().is_empty());
    // A press does sign in again.
    screen.confirmations();
    assert_eq!(screen.app.waiting.many("a0"), Some(4));
}

#[test]
fn how_many_wait_isnt_asked_while_its_locked_but_right_after() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    screen.app.close();
    let contents = screen.app.contents.clone();
    screen.app.lock_up();
    site.log();
    screen.open(false);
    screen.wait(0.5);
    assert!(site.log().is_empty());
    screen.app.unlocked(contents, lock(), None);
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(Vec::new());
    }
    screen.settle();
    assert_eq!(screen.app.waiting.many("a0"), Some(4));
}

/// With the password typed, so that Steam's files are read before the list is there.
#[test]
fn how_many_wait_is_asked_once_the_password_is_typed() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    screen.app.close();
    screen.app.lock_up();
    site.log();
    screen.open(false);
    unlock(&mut screen, "made up only");
    assert!(screen.app.lock.is_some(), "{:?}", screen.words());
    screen.settle();
    assert_eq!(screen.app.waiting.many("a0"), Some(4));
}

#[test]
fn the_wheel_pressed_while_its_locked_counts_once_its_open() {
    let mut screen = all();
    screen.app.prefs.wheel = true;
    assert!(screen.app.change(|_| {}));
    screen.app.lock_up();
    screen.tell.send(Event::Middle).unwrap();
    screen.open(false);
    assert!(screen.app.back && screen.app.run.is_none());
    unlock(&mut screen, "made up only");
    assert!(!screen.app.back, "or it would go back later, after someone else was chosen");
    assert_eq!(screen.app.run.as_ref().map(|run| run.title.as_str()), Some("Hollowpine"));
}

#[test]
fn the_page_opened_while_it_was_being_counted_still_gets_its_list() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 600);
    screen.confirmations();
    screen.app.close();
    screen.app.waiting.forget();
    site.forget(true);
    screen.open(false);
    assert!(screen.app.waiting.busy());
    screen.press("Confirmations");
    screen.settle();
    assert!(screen.app.waiting.many("a0") == Some(4) && screen.has("You get"));
}

#[test]
fn steam_is_left_alone_once_the_page_is_closed() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 30);
    screen.app.open_settings(Section::Confirmations);
    screen.app.open_waiting(Some("a0"));
    screen.frame(Vec::new());
    screen.app.close();
    std::thread::sleep(Duration::from_millis(500));
    screen.settle();
    std::thread::sleep(Duration::from_millis(200));
    let log = site.log();
    assert!(log.iter().any(|at| at.contains("getlist")) && !log.iter().any(|at| at.contains("details") || at.contains("image")), "{log:?}");
    // How many there are is known all the same, and the rest comes once it's looked at.
    assert_eq!(screen.app.waiting.many("a0"), Some(4));
    screen.confirmations();
    assert!(screen.has("You get"));
}

#[test]
fn the_wheel_moves_the_accounts_to_choose_from_and_not_whats_behind() {
    let mut screen = all();
    screen.fill();
    screen.confirmations_of("Hollowpine");
    let before = screen.places("Quickswap");
    screen.press("Hollowpine");
    screen.point(screen.place("Moonmoth"));
    screen.scroll(-300.0);
    assert!(screen.has("Voltaire"));
    screen.key(Key::Escape);
    assert_eq!(screen.places("Quickswap"), before);
}

#[test]
fn locking_keeps_a_nickname_that_was_being_typed() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    press_name(&mut screen, "Northwind");
    screen.write("Trading");
    screen.app.lock_up();
    let bytes = vault::read(&vault::file(&screen.app.folder)).unwrap();
    assert_eq!(vault::open(&bytes, "made up only").unwrap().0.accounts[0].name, "Trading");
}

#[test]
fn what_went_wrong_is_told_if_steam_is_in_front() {
    for (focused, open) in [(true, true), (false, false)] {
        let mut screen = all();
        let told = Rc::new(RefCell::new(Vec::new()));
        let ears = told.clone();
        screen.app.notify = Box::new(move |title, words| ears.borrow_mut().push((title, words)));
        screen.open(false);
        let (send, news) = mpsc::channel();
        screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Password, stop: Arc::default(), news });
        screen.focused = focused;
        screen.wait(0.5);
        // Losing the focus only counts a quarter of a second after opening, and that goes by the real clock.
        std::thread::sleep(Duration::from_millis(260));
        send.send(News::Done(Err(Fail::WrongPassword))).unwrap();
        screen.wait(0.5);
        assert_eq!(screen.app.open, open);
        let wanted: &[(String, String)] = if focused { &[] } else { &[("Lowtide".into(), "Wrong password".into())] };
        assert_eq!(*told.borrow(), wanted);
    }
}

#[test]
fn what_went_wrong_is_told_unless_their_own_page_shows_it() {
    for (page, focused) in [("Lowtide", true), ("Lowtide", false), ("Hollowpine", true), ("Security", true)] {
        let mut screen = all();
        let told = Rc::new(RefCell::new(0));
        let ears = told.clone();
        screen.app.notify = Box::new(move |_, _| *ears.borrow_mut() += 1);
        screen.settings(Section::Accounts);
        screen.press("Lowtide");
        let (send, news) = mpsc::channel();
        screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Password, stop: Arc::default(), news });
        // Their name is on their page too.
        let place = screen.places(page).into_iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        screen.click(place);
        screen.focused = focused;
        screen.wait(0.5);
        send.send(News::Done(Err(Fail::WrongPassword))).unwrap();
        screen.wait(0.5);
        assert_eq!(*told.borrow(), u32::from(page != "Lowtide" || !focused), "{page} {focused}");
    }
}

#[test]
fn an_answer_that_failed_is_told_if_something_else_is_in_front() {
    use swap::{pretend::Upset, web::Silence};
    for focused in [true, false] {
        let mut screen = all();
        let told = Rc::new(RefCell::new(0));
        let ears = told.clone();
        screen.app.notify = Box::new(move |_, _| *ears.borrow_mut() += 1);
        screen.confirmations();
        screen.site("a0").upset(Upset { at: "multiajaxop", done: false, instead: Err(Silence) });
        let place = screen.place("Decline");
        screen.point(place);
        screen.button(place, true);
        // Before there can be any answer.
        screen.focused = focused;
        screen.button(place, false);
        screen.settle();
        assert_eq!(*told.borrow(), u32::from(!focused));
    }
}

#[test]
fn all_four_orders_fit_in_a_small_popup() {
    for many in 2..5 {
        for signed_in in [100_200_300, 0] {
            let mut screen = Screen::new(accounts(many), 1.0);
            std::fs::write(screen.folder.join("steam/made-up.json"), format!(r#"{{"signed_in":{signed_in}}}"#)).unwrap();
            screen.open(false);
            screen.press("Recent");
            let sheet = Rect::from_min_size(Pos2::ZERO, screen.size()).shrink(ROOM);
            for words in ["Name", "Most played", "My order"] {
                assert!(sheet.shrink(8.0).contains(screen.place(words)), "{words} of {many} at {:?} in {sheet:?}", screen.place(words));
            }
            screen.press("My order");
            assert_eq!(screen.app.prefs.sort, Sort::Mine);
        }
    }
}

#[cfg(windows)]
#[test]
fn a_file_that_cant_be_read_for_now_isnt_a_new_start() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut screen = all();
    let folder = screen.app.folder.clone();
    vault::save(&folder, &mut screen.app.contents, &mut lock(), NOW).unwrap();
    screen.app.lock_up();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(vault::file(&folder)).unwrap();
    for copies in [true, false] {
        if !copies {
            std::fs::remove_dir_all(vault::backups(&folder)).unwrap();
        }
        screen.open(false);
        assert!(screen.has("Swap is locked") && !screen.has("Opens the last copy, as the file is damaged"), "{:?}", screen.words());
    }
    drop(held);
}

#[test]
fn a_code_stays_where_it_is_while_it_rolls_over() {
    let mut screen = all();
    screen.open(false);
    let code = guard::code(&Secret::new(KEYS[0]), NOW + 30).unwrap();
    let last = code.chars().last().unwrap().to_string();
    screen.app.frozen = Some(NOW + 30);
    screen.wait(0.27);
    let rolling = screen.texts.iter().find(|(t, _)| *t == last).unwrap().1.right();
    screen.wait(0.5);
    let resting = screen.texts.iter().find(|(t, _)| *t == code).unwrap().1.right();
    assert!((rolling - resting).abs() < 0.6, "{rolling} {resting}");
}

#[test]
fn a_code_in_the_list_ends_where_the_times_do() {
    let mut screen = all();
    screen.open(false);
    let time = screen.texts.iter().find(|(t, _)| t.ends_with(" d")).unwrap().1.right();
    screen.point(screen.place("Lowtide"));
    let code = guard::code(&Secret::new(KEYS[2]), NOW).unwrap();
    let row = screen.place("Lowtide").y;
    let code = screen.texts.iter().find(|(t, r)| *t == code && (r.center().y - row).abs() < 24.0).unwrap().1.right();
    assert!((code - time).abs() < 1.0, "{code} {time}");
}

#[cfg(windows)]
#[test]
fn choices_that_cant_be_read_yet_are_never_saved_over() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut screen = all();
    let path = screen.app.folder.join("settings.json");
    let mine = Prefs { lock_after: 5, shut: true, sort: Sort::Mine, ..Prefs::default() };
    mine.save(&path).unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
    let (_send, events) = mpsc::channel();
    screen.app = App { frozen: Some(NOW), ..App::with(screen.ctx.clone(), screen.app.window, screen.app.folder.clone(), None, events) };
    screen.app.prefs.covered = true;
    screen.app.chosen();
    assert!(screen.app.toast.as_ref().is_some_and(|toast| toast.bad));
    drop(held);
    assert_eq!(Prefs::load(&path), mine);
    // Once it can be read, both count.
    screen.app.chosen();
    let both = Prefs { covered: true, ..mine };
    assert_eq!((&screen.app.prefs, Prefs::load(&path)), (&both, both.clone()));
}

#[test]
fn enter_is_for_whoever_was_marked_when_the_order_changes() {
    let mut screen = all();
    screen.open(false);
    screen.write("o");
    for _ in 0..3 {
        screen.key(Key::ArrowDown);
    }
    let marked = screen.app.list.picked.clone().unwrap().0;
    // Someone further down turns out to have been here just now.
    let order = screen.app.others("o");
    let (before, last) = (order.iter().position(|i| screen.app.contents.accounts[*i].id == marked).unwrap(), screen.app.contents.accounts[*order.last().unwrap()].id.clone());
    screen.app.local.facts.get_mut(&last).unwrap().time = NOW;
    screen.frame(Vec::new());
    let now = screen.app.others("o").iter().position(|i| screen.app.contents.accounts[*i].id == marked).unwrap();
    assert_eq!((before, now), (3, 4));
    screen.key(Key::Enter);
    assert_eq!(screen.app.run.as_ref().map(|run| run.id.as_str()), Some(marked.as_str()));
    // Another search starts from the top again.
    screen.app.cancel();
}

#[test]
fn copied_is_only_said_where_it_was_copied() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Hollowpine");
    strike_words(&mut screen, "Username");
    screen.frame(Vec::new());
    assert!(screen.has("Copied"));
    strike_words(&mut screen, "Lowtide");
    screen.wait(0.1);
    assert!(screen.has("lowtide_demo") && !screen.has("Copied"), "{:?}", screen.words());
}

// ---------------------------------------------------------------- choosing files

/// What takes the place of Windows' own window: how many were opened, and what's chosen in them.
fn chooser(screen: &mut Screen) -> (Arc<std::sync::atomic::AtomicUsize>, mpsc::Sender<Vec<PathBuf>>) {
    let (choose, chosen) = mpsc::channel();
    let (many, chosen) = (Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::Mutex::new(chosen));
    let opened = many.clone();
    screen.app.ask = Arc::new(move |_, _| {
        opened.fetch_add(1, Ordering::Relaxed);
        chosen.lock().unwrap().recv().unwrap_or_default()
    });
    (many, choose)
}

/// Until the window is gone.
fn chosen(screen: &mut Screen) {
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if !screen.app.choosing.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!screen.app.choosing.load(Ordering::Relaxed));
    screen.wait(0.5);
}

fn key_file(screen: &Screen, name: &str, key: &str) -> PathBuf {
    let path = screen.folder.join(format!("{name}.maFile"));
    let text = serde_json::json!({ "shared_secret": key, "identity_secret": "CwsLCwsLCwsLCwsLCwsLCwsLCws=", "device_id": "android:made-up", "account_name": format!("{name}_demo") });
    std::fs::write(&path, text.to_string()).unwrap();
    path
}

#[test]
fn a_chosen_file_goes_to_the_page_that_asked() {
    let mut screen = all();
    let (_, choose) = chooser(&mut screen);
    screen.settings(Section::Accounts);
    screen.press("Add account");
    screen.press("maFile");
    choose.send(vec![key_file(&screen, "newone", KEYS[1])]).unwrap();
    chosen(&mut screen);
    let code = guard::code(&Secret::new(KEYS[1]), NOW).unwrap();
    assert!(screen.has("newone_demo") && screen.has(&code), "{:?}", screen.words());

    // For someone who has no key yet.
    screen.press("Kestrel");
    screen.press("Password");
    screen.press("In Swap");
    screen.press("Drop a maFile");
    choose.send(vec![key_file(&screen, "kestrel", KEYS[2])]).unwrap();
    chosen(&mut screen);
    screen.press("Save");
    assert_eq!(screen.app.contents.accounts[4].secret.show(), KEYS[2]);

    // And for the confirmations, which are looked up at once.
    screen.press("Confirmations");
    screen.settle();
    screen.of("Lowtide");
    screen.press("Use a maFile");
    choose.send(vec![key_file(&screen, "lowtide", KEYS[2])]).unwrap();
    chosen(&mut screen);
    screen.settle();
    assert!(!screen.app.contents.accounts[2].identity.is_empty() && !screen.has("Use a maFile"));

    // Choosing nothing changes nothing.
    screen.press("Accounts");
    screen.press("Add account");
    screen.press("maFile");
    choose.send(Vec::new()).unwrap();
    chosen(&mut screen);
    assert!(screen.has("Type it in") && screen.app.toast.as_ref().is_none_or(|toast| !toast.bad));
}

#[test]
fn a_file_for_someone_here_leads_to_them_however_its_written() {
    let mut everyone = accounts(11);
    everyone[2].login = "Lowtide_Demo".into();
    everyone[2].steam = Some(steam::long(100_200_302));
    let mut screen = Screen::new(everyone, 1.0);
    // By another way of writing the name, and by the number alone.
    for who in [r#""account_name":"lowtide_demo""#, r#""Session":{"SteamID":76561198060466030}"#] {
        screen.app.contents.accounts[2].identity = Secret::default();
        screen.settings(Section::Accounts);
        screen.press("Add account");
        let file = screen.folder.join("x.maFile");
        std::fs::write(&file, format!(r#"{{"shared_secret":"{}",{who},"identity_secret":"CwsLCwsLCwsLCwsLCwsLCwsLCws="}}"#, screen.app.contents.accounts[2].secret.show())).unwrap();
        screen.app.use_files(&chooser::Whose::Adding, &[file]);
        screen.wait(0.5);
        assert!(screen.has("1 account updated") && !screen.app.contents.accounts[2].identity.is_empty(), "{who}: {:?}", screen.words());
        assert!(matches!(&screen.app.settings.as_ref().unwrap().view, View::Show(Some(id)) if id == "a2"), "{who}");
    }
}

#[test]
fn it_locks_while_a_file_is_being_chosen() {
    for by_itself in [false, true] {
        let mut screen = all();
        let (many, choose) = chooser(&mut screen);
        screen.settings(Section::Accounts);
        screen.press("Add account");
        screen.press("maFile");
        assert!(screen.app.chooser.is_some());
        if by_itself {
            screen.app.prefs.lock_after = 0;
        }
        screen.tell.send(if by_itself { Event::Due } else { Event::Locked }).unwrap();
        screen.wait(0.2);
        assert!(screen.app.lock.is_none() && screen.app.contents.accounts.is_empty() && screen.names().is_empty());
        // Unlocked again before the window is gone: there's still no second one, and what's chosen in the first goes nowhere.
        screen.app.unlocked(Contents { accounts: accounts(11), ..Default::default() }, lock(), None);
        screen.app.prefs.lock_after = 15;
        screen.wait(0.5);
        screen.press("Add account");
        screen.press("maFile");
        assert!(screen.app.chooser.is_none() && many.load(Ordering::Relaxed) == 1);
        choose.send(vec![key_file(&screen, "newone", KEYS[1])]).unwrap();
        chosen(&mut screen);
        assert!(screen.has("Type it in") && !screen.has("newone_demo"), "{:?}", screen.words());
        assert_eq!(screen.app.contents.accounts.len(), 11);
        // From here on it works as before.
        screen.press("maFile");
        choose.send(Vec::new()).unwrap();
        chosen(&mut screen);
        assert_eq!(many.load(Ordering::Relaxed), 2);
    }
}

#[test]
fn a_file_for_a_page_thats_gone_is_left_alone() {
    let mut screen = all();
    let (many, choose) = chooser(&mut screen);
    screen.settings(Section::Accounts);
    screen.press("Add account");
    screen.press("maFile");
    // The window can take a moment to come, and until then everything can be pressed.
    screen.press("maFile");
    assert_eq!(many.load(Ordering::Relaxed), 1);
    screen.press("Hollowpine");
    let before = screen.app.contents.accounts.clone();
    choose.send(vec![key_file(&screen, "hollowpine", KEYS[2])]).unwrap();
    chosen(&mut screen);
    assert!(screen.app.contents.accounts == before && screen.has("hollowpine_demo"));
    screen.press("Add account");
    screen.press("maFile");
    screen.app.close();
    assert!(screen.app.chooser.is_none());
    choose.send(Vec::new()).unwrap();
}

fn popup_open() -> Screen {
    let mut s = Screen::new(accounts(11), 1.0);
    s.open(false);
    s
}

/// A new version, as if it had been found.
pub fn found(s: &Screen, stage: renew::Stage) {
    s.app.updates.pretend("9.8.7", &["Signs in quicker", "Longer nicknames"], stage);
}

#[test]
fn a_new_version_is_told_about_on_the_corner() {
    let mut s = popup_open();
    let (words, size, rests) = (s.words().len(), s.size(), s.delay);
    found(&s, renew::Stage::Found);
    s.wait(0.5);
    // Only the badge: the popup keeps its size and its words.
    assert_eq!((s.words().len(), s.size()), (words, size));
    // Codes change with the clock, and nothing else is drawn for.
    assert!(!s.delay.is_zero(), "it rests: {:?}, before {rests:?}", s.delay);
    // The half of it that's outside the popup counts as well, and doesn't close it.
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    assert_eq!(s.words(), ["Swap 9.8.7", "Signs in quicker", "Longer nicknames", "Later", "Update"]);
    s.press("Update");
    assert_eq!(s.app.updates.stage(), renew::Stage::Getting(0));
    for (stage, words) in [
        (renew::Stage::Getting(62), &["Getting 9.8.7", "62%", "Stop"][..]),
        (renew::Stage::Ready, &["Got 9.8.7", "Waits until it’s free", "Stop"]),
        (renew::Stage::Starting, &["Starting 9.8.7", "One moment"]),
        (renew::Stage::Trouble("It didn’t start. The old one is back".into()), &["Didn’t update", "It didn’t start. The old one is back", "Later", "Again"]),
        (renew::Stage::Done, &["Swap is up to date", "This is the new version", "OK"]),
    ] {
        found(&s, stage.clone());
        s.wait(0.5);
        assert_eq!(s.words(), words);
        assert!(!s.delay.is_zero(), "{stage:?} wants another frame");
        let sheet = Rect::from_min_size(Pos2::ZERO, s.size()).shrink(ROOM + 7.0);
        assert!(s.texts.iter().all(|(_, rect)| sheet.contains_rect(*rect)), "{stage:?} sticks out");
    }
    // Once it's been read that it's up to date, that goes.
    s.press("OK");
    s.wait(0.5);
    assert_ne!(s.app.updates.stage(), renew::Stage::Done);
    assert_eq!((s.app.page, s.size()), (Page::Main, size));
}

/// The badge goes, and it can still be had from the menu and from the About page.
#[test]
fn later_leaves_it_one_press_away() {
    let mut s = popup_open();
    let size = s.size();
    found(&s, renew::Stage::Found);
    s.wait(0.5);
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    s.press("Later");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page, s.size()), (renew::Stage::Quiet, Page::Main, size));
    assert!(!s.app.updates.dot());
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    assert!(!notice::on_badge(&s.app.updates, sheet, sheet.right_top()));
    s.open(true);
    assert_eq!(s.words()[0], "Update to 9.8.7");
    s.press("Update to 9.8.7");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page), (renew::Stage::Getting(0), Page::News));
    // Stopped, it's as left alone as before.
    s.press("Stop");
    found(&s, renew::Stage::Quiet);
    s.wait(0.5);
    assert!(s.words().contains(&"Update") && s.words().contains(&"Later"));
    s.settings(Section::About);
    assert!(s.words().contains(&"Swap 9.8.7") && s.words().contains(&"Update"), "{:?}", s.words());
    // Escape goes back to the popup first.
    s.app.close();
    s.open(false);
    s.app.page = Page::News;
    s.wait(0.3);
    s.key(Key::Escape);
    assert_eq!(s.app.page, Page::Main);
}

/// The bar and Alt + F4 can ask for it, also when nothing is drawn.
#[test]
fn closing_a_window_leaves_swap_running() {
    let mut s = popup_open();
    for big in [false, true] {
        if big {
            s.settings(Section::General);
        }
        let mut input = RawInput::default();
        input.viewports.entry(input.viewport_id).or_default().events.push(egui::ViewportEvent::Close);
        let out = s.ctx.clone().run_logic(&input, |ctx| s.app.asked_to_close(ctx));
        assert!(out.viewport_commands.values().flatten().any(|command| *command == egui::ViewportCommand::CancelClose), "all of Swap would end");
        assert!(s.app.settings.is_none());
    }
}

/// Every time it opens until there's an answer, and never after.
#[test]
fn it_asks_once_how_someone_wants_new_versions() {
    const ASKS: &str = "Keep Swap up to date?";
    for (answer, on, auto) in [("Automatically", true, true), ("Just tell me", true, false), ("No", false, false)] {
        let mut s = Screen::new(accounts(11), 1.0);
        s.open(false);
        let (small, page) = (s.size(), s.app.page);
        assert!(!s.words().contains(&ASKS));
        s.app.updates.pretend_new();
        for _ in 0..2 {
            s.app.close();
            s.open(false);
            assert_eq!(s.size() - small, vec2(0.0, 114.0));
            assert!(s.words().contains(&ASKS) && s.app.page == page);
            assert!(!s.app.updates.on() && !s.app.folder.join("updates.json").exists(), "nothing goes online before that");
        }
        // Beside its buttons nothing happens, and the popup stays.
        s.press(ASKS);
        assert!(s.app.updates.asks() && s.words().contains(&ASKS) && s.app.page == page);
        s.press(answer);
        s.wait(0.5);
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, auto));
        assert!(!s.words().contains(&ASKS) && s.app.page == page);
        s.app.close();
        s.open(false);
        assert!(!s.words().contains(&ASKS) && s.size() == small);
        s.settings(Section::About);
        s.press("Update automatically");
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, !auto));
    }
}

#[test]
fn looking_for_versions_is_off_until_its_switched_on() {
    let mut s = Screen::new(accounts(11), 1.0);
    s.settings(Section::About);
    let said = s.app.folder.join("updates.json");
    assert!(!s.app.updates.on() && !said.exists());
    s.press("Tell me about new versions");
    assert!(s.app.updates.on() && std::fs::read_to_string(&said).unwrap().contains("\"on\": true"));
    found(&s, renew::Stage::Found);
    s.wait(0.5);
    assert!(s.words().contains(&"Longer nicknames") && !s.words().iter().any(|words| words.starts_with("New in")));
    s.press("Tell me about new versions");
    assert!(!s.app.updates.on());
}

/// Not in the middle of anything, and it's locked before the new one starts.
#[test]
fn a_new_version_waits_and_finds_it_locked() {
    let mut s = popup_open();
    assert!(s.app.is_free());
    let (_send, news) = mpsc::channel();
    s.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: super::Stage::Password, stop: Arc::default(), news });
    assert!(!s.app.is_free());
    s.app.run = None;
    s.settings(Section::Accounts);
    assert!(s.app.is_free());
    s.press("Add account");
    s.press("Type it in");
    assert!(!s.app.is_free(), "an account that's typed would be lost");
    s.app.close();
    s.open(false);
    s.app.prefs.shortcut = Some((3, 0x53));
    s.app.ask_for_keys();
    assert!(s.app.asked.is_some() && s.app.lock.is_some());
    assert!(s.app.change(|_| {}));
    let before = std::fs::read(vault::file(&s.app.folder)).unwrap();
    found(&s, renew::Stage::Starting);
    s.app.lend();
    assert!(s.app.lock.is_none() && s.app.asked.is_none() && s.app.contents.accounts.is_empty());
    s.app.lock = Some(lock());
    assert!(!s.app.change(|contents| contents.accounts.clear()), "the files are the new one's");
    s.app.lock = None;
    s.app.keep_prefs();
    assert_eq!(std::fs::read(vault::file(&s.app.folder)).unwrap(), before);
    found(&s, renew::Stage::Trouble("It didn’t start. The old one is back".into()));
    s.app.lend();
    assert!(s.app.asked.is_some() && s.app.lock.is_none(), "it stays locked");
}

// ---------------------------------------------------------------- not doing the same work twice

/// Written an hour ago, so that it's relied on.
fn long_ago(file: &Path, minutes: u64) {
    let at = std::time::SystemTime::now() - Duration::from_secs(minutes * 60);
    std::fs::File::options().write(true).open(file).unwrap().set_modified(at).unwrap();
}

#[test]
fn only_what_steam_changed_is_read_again() {
    let mut screen = all();
    let face = |n: u32| steam::avatar(&screen.folder.join("steam"), steam::long(100_200_300 + n)).unwrap();
    let (first, second) = (face(0), face(1));
    (0..15).map(face).for_each(|file| long_ago(&file, 60));
    let games = steam::local_config(&screen.folder.join("steam"), 100_200_300);
    long_ago(&games, 60);
    let faces = |screen: &Screen| ["a0", "a1"].map(|id| screen.app.local.facts[id].face.clone().unwrap());
    screen.open(false);
    let before = faces(&screen);
    let minutes = screen.app.local.facts["a0"].minutes;
    screen.app.close();
    // One gets another picture and plays some more.
    std::fs::copy(&second, &first).unwrap();
    long_ago(&first, 30);
    let text = std::fs::read_to_string(&games).unwrap();
    let at = text.find("\"Playtime\"").unwrap() + 10;
    let at = at + text[at..].find('"').unwrap() + 1;
    std::fs::write(&games, [&text[..at], "7", &text[at..]].concat()).unwrap();
    screen.open(false);
    let after = faces(&screen);
    assert!(Arc::ptr_eq(&before[1], &after[1]), "that one is the same");
    assert!(*before[0] != *after[0] && *after[0] == *after[1]);
    assert!(screen.app.local.facts["a0"].minutes > minutes);
    // Somebody Steam has no picture of any more.
    std::fs::remove_file(&first).unwrap();
    screen.app.close();
    screen.open(false);
    assert!(screen.app.local.facts["a0"].face.is_none());
}

#[test]
fn locking_leaves_nothing_of_what_was_read() {
    let mut screen = all();
    screen.open(false);
    let shelf = Arc::downgrade(&screen.app.shelf);
    assert!(shelf.upgrade().is_some());
    screen.app.lock_up();
    assert!(shelf.upgrade().is_none());
}

#[test]
fn a_page_without_a_code_rests() {
    let mut screen = all();
    let waits = |screen: &mut Screen, section| {
        screen.settings(section);
        screen.wait(1.0);
        let waits = screen.delay;
        screen.app.close();
        waits
    };
    for section in [Section::Switching, Section::General, Section::Security, Section::About, Section::Confirmations] {
        assert_eq!(waits(&mut screen, section), Duration::MAX, "{section:?}");
    }
    assert!(waits(&mut screen, Section::Accounts) <= Duration::from_millis(1005), "a code goes by the clock");
}

#[test]
fn the_big_pictures_go_with_the_settings() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    for name in ["Hollowpine", "Lowtide", "Northwind"] {
        screen.click(screen.texts.iter().find(|(words, _)| words == name).unwrap().1.center());
        // Those of whoever is shown, and of nobody else.
        let kept = screen.app.settings.as_ref().unwrap().banners.values().flatten().count();
        assert!(kept <= 3, "{name}: {kept}");
    }
    let big = |screen: &Screen| screen.app.faces.keys().filter(|(name, _)| name.starts_with("banner ") || name.starts_with("game ")).count();
    assert!(big(&screen) > 0);
    screen.app.close();
    assert_eq!(big(&screen), 0);
    assert!(!screen.app.faces.is_empty(), "the popup still needs those");
}

#[test]
fn where_it_was_opened_is_written_down_once_it_closes() {
    let mut screen = all();
    let path = screen.app.folder.join("settings.json");
    // Nothing is known of a place here, so what's written down is what differs.
    screen.app.prefs.anchor = Some((7, 9));
    screen.app.keep_prefs();
    let before = std::fs::read(&path).unwrap();
    screen.open(false);
    assert!(screen.app.elsewhere, "the popup doesn't wait for that");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    screen.tell.send(Event::Closed).unwrap();
    screen.wait(0.1);
    assert!(!screen.app.elsewhere);
    assert!(Prefs::load(&path).anchor.is_none());
    // The same place again isn't written down again.
    std::fs::remove_file(&path).unwrap();
    screen.open(false);
    screen.tell.send(Event::Closed).unwrap();
    screen.wait(0.1);
    assert!(!path.exists());
}

/// It opens its popup where this one's is.
#[test]
fn a_new_version_hears_where_it_was_opened() {
    let mut screen = all();
    let path = screen.app.folder.join("settings.json");
    screen.app.prefs.anchor = Some((7, 9));
    screen.app.keep_prefs();
    screen.open(false);
    found(&screen, renew::Stage::Ready);
    let ctx = screen.ctx.clone();
    eframe::App::logic(&mut screen.app, &ctx, &mut eframe::Frame::_new_kittest());
    assert_ne!(screen.app.updates.stage(), renew::Stage::Ready, "it's being put in place");
    assert!(Prefs::load(&path).anchor.is_none());
}

// ---------------------------------------------------------------- odd moments

#[test]
fn a_list_thats_being_written_is_waited_for() {
    let mut screen = all();
    let list = steam::logins(&screen.folder.join("steam"));
    let text = std::fs::read(&list).unwrap();
    for half in [300, 0] {
        std::fs::write(&list, &text[..half]).unwrap();
        let (path, all) = (list.clone(), text.clone());
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(path, all).unwrap();
        });
        screen.open(false);
        writer.join().unwrap();
        assert!(screen.app.local.facts["a2"].remembered, "or it would ask for a password that it doesn't need");
        screen.app.close();
    }
}

/// Runs until the switch is over.
fn see_through(screen: &mut Screen) {
    let began = Instant::now();
    while screen.app.run.is_some() && began.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(15));
        screen.frame(Vec::new());
    }
    screen.wait(0.5);
}

#[test]
fn someone_elses_number_isnt_kept_for_who_was_typed_in() {
    let mut accounts = accounts(3);
    accounts[2].login = "newaccount_demo".into();
    let mut screen = Screen::new(accounts, 1.0);
    // While it asks for the password, somebody Steam remembers is chosen instead. The made-up one signs in number 1.
    let list = steam::logins(&screen.folder.join("steam"));
    let text = std::fs::read_to_string(&list).unwrap().replace("76561198060466030", &steam::long(1).to_string());
    std::fs::write(&list, text).unwrap();
    screen.open(false);
    screen.app.switch_to("a2", true, false);
    see_through(&mut screen);
    assert_eq!(screen.app.account("a2").unwrap().steam, None);
    assert_eq!(screen.app.halt, Some(("a2".into(), Halt::Failed(Fail::WrongAccount))));
}

#[test]
fn steam_that_moved_is_followed_while_the_old_one_is_still_there() {
    static STEAM: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut screen = all();
    let steam = screen.app.source.take().unwrap().folder;
    // Copied to another drive, and Windows knows where it is now.
    let old = screen.folder.join("old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("steam.exe"), "").unwrap();
    screen.app.source = Some(Source { folder: old, made_up: false });
    *STEAM.lock().unwrap() = Some(steam.clone());
    screen.app.find = || STEAM.lock().unwrap().clone().map(|folder| Source { folder, made_up: true });
    screen.open(false);
    assert!(screen.app.source.as_ref().unwrap().folder == steam);
}

#[test]
fn another_game_is_noticed() {
    let mut screen = all();
    let play = |screen: &Screen, app: u32| std::fs::write(screen.folder.join("steam/made-up.json"), format!(r#"{{"signed_in":100200300,"playing":{app},"names":{{"101":"Ridgeline","102":"Orbiter"}}}}"#)).unwrap();
    play(&screen, 101);
    screen.open(false);
    play(&screen, 102);
    // Even before anyone has looked again.
    screen.press("Lowtide");
    assert!(!screen.has("Closes Ridgeline"), "{:?}", screen.words());
    screen.press("Go back");
    screen.app.frozen = None;
    screen.app.looked = Instant::now().checked_sub(LOOKS).unwrap();
    screen.frame(Vec::new());
    assert!(screen.app.looking.is_some(), "it has to look again");
}

#[test]
fn steam_is_left_alone_for_as_long_as_it_said_on_the_page() {
    use swap::pretend::{Upset, status};
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    let again = |screen: &mut Screen| {
        screen.app.close();
        screen.app.waiting.calm = screen.app.waiting.calm.filter(|until| *until > Instant::now() + Duration::from_secs(60));
        site.log();
        screen.open(false);
        screen.settle();
        site.log().iter().filter(|path| path.contains("getlist")).count()
    };
    assert_eq!(again(&mut screen), 1);
    site.upset(Upset { at: "getlist", done: false, instead: Ok(swap::web::Answer { wait: Some(900), ..status(429) }) });
    screen.press("Confirmations");
    screen.settle();
    assert!(screen.has("Too many tries. Wait 15 min"));
    assert_eq!(again(&mut screen), 0);
    // Once it does answer again, it's counted as before.
    screen.confirmations();
    assert!(screen.has("Mossbear"));
    assert_eq!(again(&mut screen), 1);
}

#[test]
fn each_of_very_many_gets_its_picture() {
    let mut screen = all();
    let account = screen.app.account("a0").unwrap().clone();
    let site = local::waiting(screen.app.source.as_ref().unwrap(), &account, screen.app.now());
    let art = std::fs::read(screen.app.source.as_ref().unwrap().folder.join("items/cap.png")).unwrap();
    for n in 0..200 {
        let at = format!("https://community.fastly.steamstatic.com/economy/image/card{n}/96fx96f");
        site.show(&at, art.clone());
        site.put(serde_json::json!({ "id": format!("9{n}"), "nonce": "n", "creation_time": 1000 - n, "type": 3, "type_name": "Market Listing", "headline": format!("Card {n}"), "summary": ["$0.03 ($0.01)"], "icon": at }), &swap::pretend::sale_page("Card", &at));
    }
    screen.app.waiting.made_up.insert("a0".into(), Arc::new(site));
    screen.confirmations();
    let has = |screen: &Screen, n: usize| screen.app.waiting.pictures.contains_key(&format!("https://community.fastly.steamstatic.com/economy/image/card{n}/96fx96f"));
    assert!(has(&screen, 0) && !has(&screen, 199));
    screen.app.waiting.scroll_to_end();
    screen.wait(0.5);
    screen.settle();
    assert!(screen.has("Card 199") && has(&screen, 199), "{:?}", screen.words());
}

#[test]
fn an_answer_on_its_way_is_waited_for_after_locking() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 5);
    screen.confirmations();
    let contents = screen.app.contents.clone();
    site.stall(Duration::from_millis(1500));
    screen.press("Approve");
    assert!(screen.app.waiting.answering());
    screen.app.lock_up();
    screen.wait(0.2);
    screen.app.unlocked(contents, lock(), None);
    screen.settle();
    // What was answered isn't there to be answered again.
    assert!(!screen.has("Mossbear") && screen.has("Harbour crate"), "{:?}", screen.words());
    assert_eq!(site.answered(), [("1".to_owned(), true)]);
}

// ---------------------------------------------------------------- what's typed or chosen goes where it belongs

/// Types the master password and waits until it's known whether it fits.
pub fn unlock(screen: &mut Screen, password: &str) {
    screen.write(password);
    for pressed in [true, false] {
        screen.frame(vec![E::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
    }
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.door.trying_is_over() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(Vec::new());
    }
    screen.wait(0.5);
}

#[test]
fn a_damaged_file_isnt_taken_for_a_wrong_password() {
    let mut screen = all();
    let (folder, mut lock) = (screen.app.folder.clone(), lock());
    vault::save(&folder, &mut screen.app.contents, &mut lock, NOW).unwrap();
    // Its beginning is whole, so without the password nothing can be seen of it.
    let mut bytes = std::fs::read(vault::file(&folder)).unwrap();
    let end = bytes.len() - 300;
    bytes[end..].fill(0);
    std::fs::write(vault::file(&folder), &bytes).unwrap();
    screen.app.lock_up();
    screen.open(false);
    unlock(&mut screen, "made up indeed");
    assert!(screen.app.lock.is_none() && screen.has("Wrong password"), "{:?}", screen.words());
    unlock(&mut screen, "made up only");
    assert!(screen.app.lock.is_some(), "{:?}", screen.words());
    assert_eq!(screen.app.contents.accounts.len(), 11);
    // The damaged one is kept, and there's a whole one again.
    assert!(screen.app.change(|contents| contents.accounts[0].favourite = true));
    let there = vault::read(&vault::file(&folder)).unwrap();
    assert!(vault::open(&there, "made up only").unwrap().0.accounts[0].favourite);
    assert!(std::fs::read_dir(vault::backups(&folder)).unwrap().flatten().any(|e| std::fs::read(e.path()).unwrap() == bytes));
}

#[test]
fn an_older_master_password_never_opens_a_copy_in_its_place() {
    let mut screen = all();
    let (folder, mut old) = (screen.app.folder.clone(), lock());
    vault::save(&folder, &mut screen.app.contents, &mut old, NOW).unwrap();
    let mut new = Lock::new("another made up").unwrap().replacing(&old);
    vault::save(&folder, &mut screen.app.contents, &mut new, NOW).unwrap();
    screen.app.lock_up();
    screen.open(false);
    unlock(&mut screen, "made up only");
    assert!(screen.app.lock.is_none() && screen.has("Wrong password"));
}

#[test]
fn a_pasted_password_leaves_the_end_of_its_line_behind() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Password");
    // The way a whole line comes from a text file or a table. A blank of its own stays.
    screen.frame(vec![E::Paste("made up too \r\n".into())]);
    screen.wait(0.3);
    screen.press("Save");
    assert_eq!(screen.app.contents.accounts[2].password.show(), "made up too ");
}

#[test]
fn someone_elses_file_isnt_put_in_this_account() {
    let mut screen = all();
    let (_, choose) = chooser(&mut screen);
    screen.settings(Section::Accounts);
    screen.press("Kestrel");
    screen.press("Password");
    screen.press("In Swap");
    screen.press("Drop a maFile");
    choose.send(vec![key_file(&screen, "lowtide", KEYS[2])]).unwrap();
    chosen(&mut screen);
    assert!(screen.has("That file is for lowtide_demo"), "{:?}", screen.words());
    screen.press("Save");
    assert!(screen.app.contents.accounts[4].secret.is_empty());
}

#[test]
fn a_nickname_isnt_undone_by_going_straight_to_the_form() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    press_name(&mut screen, "Lowtide");
    screen.write("Trading");
    // So quick that both come in one frame.
    let pos = screen.place("Password");
    let button = |pressed| E::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    screen.point(pos);
    screen.frame(vec![button(true), button(false)]);
    screen.wait(0.5);
    assert_eq!(screen.app.contents.accounts[2].name, "Trading");
    screen.press("Save");
    assert_eq!(screen.app.contents.accounts[2].name, "Trading");
}

#[test]
fn whoever_gets_signed_in_isnt_noted_with_someone_else() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.app.switch_to("a2", true, false);
    assert!(screen.app.run.is_some());
    // Meanwhile it becomes another account.
    screen.press("Password");
    press_name(&mut screen, "lowtide_demo");
    screen.write("2");
    screen.press("Save");
    assert_ne!(screen.app.contents.accounts[2].login, "lowtide_demo");
    let (send, news) = mpsc::channel();
    screen.app.run.as_mut().unwrap().news = news;
    send.send(News::Done(Ok(Some(100_200_302)))).unwrap();
    screen.wait(0.3);
    let account = &screen.app.contents.accounts[2];
    assert_eq!((account.steam, account.used), (None, 0));
}

#[test]
fn files_without_a_name_dont_vanish_without_a_word() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Add account");
    let files = [("one", KEYS[1]), ("two", KEYS[2])].map(|(name, key)| {
        let path = screen.folder.join(name);
        std::fs::write(&path, key).unwrap();
        path
    });
    screen.app.use_files(&chooser::Whose::Adding, &files);
    screen.wait(0.3);
    assert!(screen.app.toast.as_ref().is_some_and(|toast| toast.bad), "{:?}", screen.words());
}

#[test]
fn nobodys_name_is_left_over_the_lock() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.app.say("Kestrel removed");
    screen.wait(0.3);
    assert!(screen.has("Kestrel removed"));
    screen.app.lock_up();
    screen.wait(0.1);
    assert!(!screen.has("Kestrel removed"), "{:?}", screen.words());
}

#[test]
fn what_is_pasted_to_look_for_isnt_taken_for_a_key() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Add account");
    screen.press("Type it in");
    screen.press("Search");
    screen.frame(vec![E::Paste("Lowtide".into())]);
    screen.wait(0.3);
    assert_eq!(screen.app.list.search, "Lowtide");
    assert!(screen.app.toast.is_none(), "{:?}", screen.words());
}

#[test]
fn another_picture_is_never_shown_as_the_one_before_it() {
    let mut screen = all();
    let ctx = screen.ctx.clone();
    let picture = |ink: u8| Arc::new(image::RgbaImage::from_pixel(8, 8, image::Rgba([ink, 0, 0, 255])));
    // Memory that was given back is used again soon.
    for ink in 0..200u8 {
        let one = picture(ink);
        let first = screen.app.texture(&ctx, "a0", &one, 8.0).id();
        drop(one);
        let second = screen.app.texture(&ctx, "a0", &picture(ink + 1), 8.0).id();
        assert_ne!(first, second, "after {ink}");
    }
}

#[test]
fn any_name_and_any_number_of_them_can_be_shown_and_moved() {
    let names = ["", " ", "🔒🔒", "שלום עולם", "مرحبا", "a\u{301}\u{200f}\u{202e}", "日本", "İ", "ﬃ"];
    for many in [0, 1, 150] {
        let account = |at: usize| Account { id: format!("z{at}"), login: format!("made{at}"), name: names[at % names.len()].repeat(1 + at / 9), secret: Secret::new(KEYS[at % 3]), favourite: at % 4 == 0, ..Default::default() };
        let mut screen = Screen::new((0..many).map(account).collect(), 1.0);
        for sort in Sort::ALL {
            screen.app.prefs.sort = sort;
            screen.open(false);
            screen.write("made");
            screen.key(Key::ArrowUp);
            screen.key(Key::ArrowDown);
            screen.write("zzz");
            screen.app.close();
            screen.settings(Section::Accounts);
            screen.write("x");
            screen.app.close();
        }
        if many == 0 {
            continue;
        }
        screen.settings(Section::Accounts);
        let before: Vec<String> = screen.app.contents.accounts.iter().map(|a| a.id.clone()).collect();
        let first = pos2(300.0, 85.0 + list::ROW / 2.0 + 6.0 + list::ROW / 2.0);
        screen.button(first, true);
        for _ in 0..1200 {
            screen.frame(vec![E::PointerMoved(pos2(300.0, 900.0))]);
        }
        screen.button(pos2(300.0, 900.0), false);
        screen.wait(0.3);
        let after: Vec<String> = screen.app.contents.accounts.iter().map(|a| a.id.clone()).collect();
        assert_eq!(after.last(), before.first(), "of {many}");
        assert_eq!(after.len(), many);
    }
}

#[test]
fn unlocked_the_list_is_whole_the_first_time_its_seen() {
    let mut screen = all();
    let (folder, mut lock) = (screen.app.folder.clone(), lock());
    vault::save(&folder, &mut screen.app.contents, &mut lock, NOW).unwrap();
    screen.app.lock_up();
    screen.open(false);
    screen.write("made up only");
    screen.frame(vec![E::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.lock.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(Vec::new());
    }
    // That was the very first frame with it.
    assert!(screen.app.lock.is_some());
    assert!(screen.app.looking.is_none() && screen.app.local.signed_in.is_some());
    assert!(screen.app.local.facts.values().any(|fact| fact.face.is_some()));
}

#[test]
fn tab_goes_down_the_whole_column_and_takes_it_along() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    let last = Id::unique(("account", "a10"));
    for _ in 0..40 {
        screen.key(Key::Tab);
        if screen.ctx.memory(|m| m.has_focus(last)) {
            break;
        }
    }
    assert!(screen.ctx.memory(|m| m.has_focus(last)), "Tab gets there");
    let name = screen.app.contents.accounts[10].persona.clone();
    assert!(screen.texts.iter().any(|(words, rect)| *words == name && rect.bottom() < SETTINGS.y), "and it's in sight");
    screen.key(Key::Enter);
    assert!(matches!(&screen.app.settings.as_ref().unwrap().view, View::Show(Some(id)) if id == "a10"));
}

#[test]
fn what_is_copied_from_a_box_goes_the_way_of_every_secret() {
    let mut s = Screen::new(accounts(3), 1.0);
    s.settings(Section::Accounts);
    s.app.edit("a0");
    s.wait(0.5);
    // The password has the focus, as it's what is missing.
    s.write("made up, too");
    let ctrl = |s: &mut Screen, event: E| {
        let all = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        s.frame(vec![E::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: all }]);
        s.frame(vec![event]);
        s.ctx.output(|out| out.commands.iter().any(|command| matches!(command, egui::OutputCommand::CopyText(_))))
    };
    assert!(!ctrl(&mut s, E::Copy));
    assert!(s.copied.borrow().is_empty(), "dots aren't copied");
    let Some(settings::View::Form(form)) = s.app.settings.as_mut().map(|settings| &mut settings.view) else { panic!() };
    form.show_it();
    s.frame(Vec::new());
    for (event, many) in [(E::Copy, 1), (E::Cut, 2)] {
        assert!(!ctrl(&mut s, event), "Windows gets nothing of it unmarked");
        assert_eq!(*s.copied.borrow(), vec!["made up, too"; many]);
    }
}

#[test]
fn the_menu_opens_in_place_of_the_settings() {
    let mut s = Screen::new(accounts(3), 1.0);
    s.settings(Section::Accounts);
    s.app.edit("a0");
    s.wait(0.5);
    s.open(true);
    assert!(s.app.settings.is_none() && s.app.lock.is_some());
    assert!(s.has("Quit"), "{:?}", s.words());
    // And from there everything goes on as usual.
    s.open(false);
    assert!(s.has("Hollowpine"), "{:?}", s.words());
    s.settings(Section::General);
    assert!(s.has("General"));
}

// ---------------------------------------------------------------- used as someone new would

fn busy_with(screen: &Screen, app: u32) {
    std::fs::write(screen.folder.join("steam/made-up.json"), format!(r#"{{"signed_in":100200300,"playing":{app},"names":{{"102":"Orbiter"}}}}"#)).unwrap();
}

/// Two clicks at the same place of the screen, this many frames apart. The popup is held at its lower edge.
fn double_click(screen: &mut Screen, at: Pos2, apart: usize) {
    let low = if screen.app.settings.is_some() { None } else { Some(screen.size().y - at.y) };
    screen.point(at);
    strike(screen, at);
    (0..apart).for_each(|_| screen.frame(Vec::new()));
    let at = low.map_or(at, |low| pos2(at.x, screen.size().y - low));
    strike(screen, at);
    screen.wait(0.5);
}

#[test]
fn a_double_click_never_answers_what_it_brought_up() {
    for apart in [3, 8, 14] {
        // On their own page the button that closes the game comes up right under the pointer.
        let mut s = all();
        busy_with(&s, 102);
        s.settings(Section::Accounts);
        s.press("Lowtide");
        let at = s.place("Switch");
        double_click(&mut s, at, apart);
        assert!(s.app.run.is_none() && s.has("Closes Orbiter"), "{apart}");
        // Read, it's one press.
        s.press("Switch");
        assert!(s.app.run.is_some());
        // With no game it's on its way, and not cancelled again.
        let mut s = all();
        s.settings(Section::Accounts);
        s.press("Lowtide");
        let at = s.place("Switch");
        double_click(&mut s, at, apart);
        assert!(s.app.run.as_ref().is_some_and(|run| !run.stop.load(Ordering::Relaxed)), "{apart}");
        // And nobody is taken away without having been asked about.
        let mut s = all();
        s.settings(Section::Accounts);
        s.press("Lowtide");
        let at = pos2(SETTINGS.x - 24.0 - 50.0, s.place("Remove").y);
        double_click(&mut s, at, apart);
        assert!(s.app.contents.accounts.len() == 11 && s.has("Remove Lowtide?"), "{apart}");
        s.press("Remove");
        assert_eq!(s.app.contents.accounts.len(), 10);
        // The same in the popup, whoever it was.
        for name in ["Lowtide", "Kestrel", "Emberfall", "Farorbit"] {
            let mut s = all();
            busy_with(&s, 102);
            s.open(false);
            let at = s.place(name);
            double_click(&mut s, at, apart);
            assert!(s.app.run.is_none() && s.has("Closes Orbiter"), "{name} {apart}");
        }
    }
}

#[test]
fn a_master_password_that_was_pasted_can_be_typed() {
    let mut s = Screen::new(Vec::new(), 1.0);
    s.app.lock_up();
    s.open(false);
    assert!(s.has("Choose a master password"));
    // The way a whole line comes from a text file.
    s.frame(vec![E::Paste("correct horse\n".into())]);
    s.key(Key::Enter);
    s.frame(vec![E::Paste("correct horse\n".into())]);
    unlock(&mut s, "");
    assert!(s.app.lock.as_ref().unwrap().fits("correct horse"));
    // The same line opens it again, and so does typing it. A blank that was typed is one.
    for (events, opens) in [(E::Paste("correct horse\r\n".into()), true), (E::Text("correct horse".into()), true), (E::Text("correct horse ".into()), false)] {
        s.app.lock_up();
        s.open(false);
        let how = format!("{events:?}");
        s.frame(vec![events]);
        unlock(&mut s, "");
        assert_eq!(s.app.lock.is_some(), opens, "{how}");
    }
    s.app.door.forget(&s.ctx.clone());
    s.write("correct horse");
    unlock(&mut s, "");
    // Another one, chosen the same way.
    s.settings(Section::Security);
    s.press("Master password");
    for line in ["correct horse\n", "battery staple\n", "battery staple\n"] {
        s.frame(vec![E::Paste(line.into())]);
        s.key(Key::Enter);
    }
    assert!(s.app.lock.as_ref().unwrap().fits("battery staple"), "{:?}", s.words());
    // One with a blank at its end from before this still opens.
    let (folder, mut lock) = (s.app.folder.clone(), Lock::new("with a blank ").unwrap());
    vault::save(&folder, &mut s.app.contents, &mut lock, NOW).unwrap();
    s.app.lock_up();
    s.open(false);
    s.frame(vec![E::Paste("with a blank\n".into())]);
    unlock(&mut s, "");
    assert!(s.app.lock.is_some());
}

fn line_id(words: &str) -> Id {
    if words == "Edit" { Id::unique(("does", words)) } else { Id::unique(("item", words)) }
}

#[test]
fn a_key_thats_held_presses_once() {
    let mut s = all();
    s.settings(Section::Accounts);
    s.press("Lowtide");
    let hold = |s: &mut Screen, line: &str, key: Key| {
        s.ctx.memory_mut(|m| m.request_focus(line_id(line)));
        s.wait(0.1);
        for _ in 0..6 {
            s.frame(vec![E::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
            s.wait(0.05);
        }
        s.frame(vec![E::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Default::default() }]);
    };
    hold(&mut s, "Favourite", Key::Space);
    assert!(s.app.contents.accounts[2].favourite);
    // The form that opens isn't saved by the same press.
    hold(&mut s, "Edit", Key::Enter);
    assert!(s.has("New password") && s.has("Save"), "{:?}", s.words());
    // One step back at a time.
    hold(&mut s, "Edit", Key::Escape);
    assert!(s.app.settings.is_some() && s.has("Username"));
    // If the popup closes with it, nobody hears it being let go, and it still counts the next time.
    s.app.close();
    for _ in 0..2 {
        s.open(false);
        s.frame(vec![E::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        assert!(!s.app.open);
    }
}

#[test]
fn tab_never_gets_to_what_cant_be_seen() {
    let mut s = all();
    // 1920 x 1080 at 200%.
    s.high = 492.0;
    for section in [Section::Accounts, Section::Switching, Section::General, Section::Security, Section::About] {
        s.settings(section);
        for back in [false, true] {
            for _ in 0..40 {
                let modifiers = egui::Modifiers { shift: back, ..Default::default() };
                s.frame(vec![E::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers }]);
                s.frame(vec![E::Key { key: Key::Tab, physical_key: None, pressed: false, repeat: false, modifiers }]);
                s.wait(0.3);
                let Some(at) = s.ctx.memory(|m| m.focused()).and_then(|id| s.ctx.read_response(id)) else { continue };
                assert!(at.rect.top() > -1.0 && at.rect.bottom() < 493.0, "{section:?}: {:?}", at.rect);
            }
        }
    }
}

#[test]
fn tab_gets_to_everyone_on_this_pc() {
    let mut s = Screen::new(accounts(1), 1.0);
    let known = s.app.local.users[0].clone();
    s.app.looked = Instant::now();
    s.settings(Section::Accounts);
    s.app.local.users = (0..30).map(|n| (steam::User { id: known.0.id + 1000 + n, login: format!("user_{n}"), persona: format!("User {n}"), ..known.0.clone() }, None)).collect();
    s.app.settings.as_mut().unwrap().view = View::Here(Vec::new());
    s.wait(0.5);
    let last = Id::unique(("user", known.0.id + 1029));
    for _ in 0..80 {
        s.key(Key::Tab);
        if s.ctx.memory(|m| m.has_focus(last)) {
            break;
        }
    }
    assert!(s.ctx.memory(|m| m.has_focus(last)), "Tab gets there");
    s.wait(0.3);
    assert!(s.has("User 29"));
    s.key(Key::Space);
    assert!(s.has("Add 29"));
}

/// Whether that was written without its end being cut off, and where.
fn whole_words(screen: &Screen, words: &str) -> Option<Rect> {
    fn find(shape: &Shape, words: &str) -> Option<Rect> {
        match shape {
            Shape::Vec(all) => all.iter().find_map(|shape| find(shape, words)),
            Shape::Text(t) => (t.galley.text() == words && !t.galley.elided).then(|| t.visual_bounding_rect()),
            _ => None,
        }
    }
    screen.paper.shapes.iter().find_map(|shape| find(&shape.shape, words))
}

#[test]
fn what_went_wrong_can_be_read_to_its_end() {
    let others = ["Steam’s list of accounts is damaged", "Another program is using Steam’s files", "One of Steam’s files is damaged", "Windows wouldn’t change who Steam signs in", "Couldn’t save: the disk didn’t keep what was written."];
    let fails = [Fail::WrongPassword, Fail::WrongCode, Fail::NeedsPassword, Fail::WontClose, Fail::NoSteam, Fail::WrongAccount, Fail::Slow];
    for fail in fails.into_iter().chain(others.map(|why| Fail::Other(why.into()))) {
        let mut s = all();
        s.open(false);
        s.app.halt = Some(("a2".into(), Halt::Failed(fail.clone())));
        s.wait(0.5);
        let button = s.texts.iter().find(|(words, _)| words == "Go back").unwrap().1;
        let there = whole_words(&s, &says(&fail)).unwrap_or_else(|| panic!("{fail:?} is cut off in the popup"));
        assert!(there.bottom() < button.top() - 6.0, "{fail:?}: {there:?}");
        s.app.open_settings(Section::Accounts);
        s.wait(0.5);
        s.press("Lowtide");
        let code = s.texts.iter().find(|(words, _)| words.ends_with(" s")).unwrap().1;
        let there = whole_words(&s, &says(&fail)).unwrap_or_else(|| panic!("{fail:?} is cut off on the page"));
        assert!(there.bottom() < code.top() - 10.0, "{fail:?}: {there:?}");
    }
}

#[test]
fn once_steam_is_there_their_page_can_switch_too() {
    let mut s = all();
    let source = s.app.source.take();
    s.settings(Section::Accounts);
    s.press("Lowtide");
    s.press("Switch");
    assert!(s.has("Steam isn’t installed") && s.app.run.is_none());
    s.app.source = source;
    s.press("Switch");
    assert!(s.app.run.is_some() && !s.has("Steam isn’t installed"));
}

#[test]
fn nobody_on_this_pc_isnt_everyone_being_here() {
    let mut s = Screen::new(Vec::new(), 1.0);
    (s.app.source, s.app.local) = (None, Local::default());
    s.settings(Section::Accounts);
    assert!(s.has("Steam isn’t installed") && !s.has("Everyone’s here"), "{:?}", s.words());
}

#[test]
fn what_was_looked_for_cant_be_had_back_after_locking() {
    let mut s = all();
    let (folder, mut lock) = (s.app.folder.clone(), lock());
    vault::save(&folder, &mut s.app.contents, &mut lock, NOW).unwrap();
    s.settings(Section::Accounts);
    s.press("Search");
    for part in ["ho", "llow", "pine"] {
        s.write(part);
        s.wait(1.5);
    }
    s.app.lock_up();
    s.wait(0.3);
    unlock(&mut s, "made up only");
    s.press("Search");
    for _ in 0..3 {
        for pressed in [true, false] {
            s.frame(vec![E::Key { key: Key::Z, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::COMMAND | egui::Modifiers::CTRL }]);
        }
        assert_eq!(s.app.list.search, "");
    }
}

#[test]
fn after_a_mistake_the_keyboard_is_where_it_was_made() {
    let mut s = all();
    let (folder, mut lock) = (s.app.folder.clone(), lock());
    vault::save(&folder, &mut s.app.contents, &mut lock, NOW).unwrap();
    s.app.lock = Some(lock);
    let all_of_it = E::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND | egui::Modifiers::CTRL };
    s.settings(Section::Security);
    s.press("Master password");
    for part in ["not that one", "battery staple", "battery stable"] {
        s.write(part);
        s.key(Key::Enter);
    }
    // The last two aren't the same.
    s.frame(vec![all_of_it.clone()]);
    s.write("battery staple");
    s.key(Key::Enter);
    assert!(s.has("That isn’t the current password"), "{:?}", s.words());
    s.frame(vec![all_of_it.clone()]);
    s.write("made up only");
    (0..3).for_each(|_| s.key(Key::Enter));
    assert!(s.app.lock.as_ref().unwrap().fits("battery staple"));
    // Someone who's here already, and then without a password.
    s.settings(Section::Accounts);
    s.press("Add account");
    s.press("Type it in");
    s.write("LOWTIDE_demo");
    s.key(Key::Enter);
    s.key(Key::Enter);
    s.write("made up");
    s.key(Key::Enter);
    assert!(s.has("LOWTIDE_demo is already here"));
    s.frame(vec![all_of_it]);
    s.write("someone_new");
    s.key(Key::Enter);
    s.key(Key::Enter);
    let new = &s.app.contents.accounts[11];
    assert_eq!((new.login.as_str(), new.password.show()), ("someone_new", "made up"));
}

#[test]
fn what_steam_says_can_be_read_to_its_end() {
    let long = "You’ve been making too many requests recently. Please wait a few minutes and try your request again later.";
    let mut s = all();
    s.open(false);
    s.site_of("a0").upset(swap::pretend::Upset { at: "getlist", done: false, instead: Ok(swap::pretend::page(format!(r#"{{"success":false,"detail":"{long}"}}"#))) });
    s.confirmations();
    let there = whole_words(&s, long).unwrap_or_else(|| panic!("cut off: {:?}", s.words()));
    let button = s.texts.iter().find(|(words, _)| words == "Try again").unwrap().1;
    assert!(there.left() > 392.0 && there.right() < SETTINGS.x && there.bottom() < button.top() - 9.0, "{there:?} above {button:?}");
}

#[test]
fn another_one_under_the_same_number_has_to_be_seen_first() {
    let mut screen = all();
    screen.confirmations();
    assert!(screen.has("Night opal"), "{:?}", screen.words());
    screen.press("Accounts");
    // The same number, but now it's for something else.
    let account = screen.app.account("a0").unwrap().clone();
    let site = Arc::new(swap::pretend::Pretend::new(account.clone(), account.steam.unwrap(), NOW).taking(Duration::from_millis(300)));
    let art = "https://community.fastly.steamstatic.com/economy/image/cap/96fx96f";
    site.put(serde_json::json!({ "id": "1", "nonce": "other", "creation_time": NOW, "type": 2, "type_name": "Trade Offer", "headline": "Mossbear", "summary": ["You will give up your items"], "icon": null }), &swap::pretend::trade_page("Mossbear", "https://avatars.fastly.steamstatic.com/ember.jpg", &[(730, 77, art)], &[]));
    screen.app.waiting.made_up.insert("a0".into(), site.clone());
    screen.press("Confirmations");
    let yes = screen.place("Approve");
    screen.point(yes);
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if screen.app.waiting.many("a0") == Some(1) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        screen.frame(Vec::new());
    }
    assert_eq!(screen.app.waiting.many("a0"), Some(1));
    strike(&mut screen, yes);
    assert!(!screen.app.waiting.answering(), "nobody has seen this one");
    screen.settle();
    assert!(site.answered().is_empty() && screen.has("Give 1, get 0") && screen.has("You get nothing"), "{:?}", screen.words());
}

/// Puts this in a file and uses it there.
fn use_file(screen: &mut Screen, whose: chooser::Whose, text: &str) {
    let file = screen.folder.join("x.maFile");
    std::fs::write(&file, text).unwrap();
    screen.app.use_files(&whose, &[file]);
    screen.wait(0.5);
}

#[test]
fn an_encrypted_file_is_said_to_be_one() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    screen.press("Add account");
    // Nothing but base64, the way Steam Desktop Authenticator writes them once it has a password.
    let sealed = swap::web::base64(&(0..1600u32).map(|n| (n * 7919 >> 3) as u8).collect::<Vec<_>>());
    use_file(&mut screen, chooser::Whose::Adding, &sealed);
    assert!(screen.has("That file is encrypted. Turn that off in its own app first"), "{:?}", screen.words());
    for other in ["", "{}", "just some words", "steam://open"] {
        use_file(&mut screen, chooser::Whose::Adding, other);
        assert!(screen.has("There’s no key in that file"), "{other}: {:?}", screen.words());
    }
}

#[test]
fn a_file_without_a_name_isnt_put_in_someone_elses_account() {
    let mut everyone = accounts(11);
    everyone[2].steam = Some(steam::long(100_200_302));
    let mut screen = Screen::new(everyone, 1.0);
    screen.settings(Section::Accounts);
    screen.press("Lowtide");
    screen.press("Password");
    let file = |number: u32| format!(r#"{{"shared_secret":"{}","Session":{{"SteamID":{}}}}}"#, KEYS[1], steam::long(number));
    use_file(&mut screen, chooser::Whose::Form(Some("a2".into())), &file(100_200_399));
    assert!(screen.has("That file is for someone else"), "{:?}", screen.words());
    assert!(!screen.has(&guard::code(&Secret::new(KEYS[1]), NOW).unwrap()));
    use_file(&mut screen, chooser::Whose::Form(Some("a2".into())), &file(100_200_302));
    assert!(screen.has(&guard::code(&Secret::new(KEYS[1]), NOW).unwrap()), "{:?}", screen.words());
}

#[test]
fn a_file_with_another_key_isnt_called_nothing_new() {
    let mut screen = all();
    screen.settings(Section::Accounts);
    let file = |key: &str| format!(r#"{{"shared_secret":"{key}","account_name":"northwind_demo"}}"#);
    for (key, says) in [(KEYS[0], "Nothing new"), (KEYS[1], "Northwind has another key here. Change it under Edit")] {
        screen.press("Add account");
        use_file(&mut screen, chooser::Whose::Adding, &file(key));
        assert!(screen.has(says), "{:?}", screen.words());
        assert_eq!(screen.app.contents.accounts[0].secret.show(), KEYS[0]);
    }
}

#[test]
fn a_letter_thats_as_quick_as_the_popup_counts() {
    let mut s = Screen::new(accounts(3), 1.0);
    s.app.lock_up();
    vault::save(&s.app.folder.clone(), &mut s.app.contents, &mut Lock::new("made up words").unwrap(), NOW).unwrap();
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(vec![E::Text("m".into())]);
    s.tell.send(Event::Shown).unwrap();
    s.frame(vec![E::Text("a".into())]);
    unlock(&mut s, "de up words");
    assert!(s.app.lock.is_some(), "{:?}", s.words());
}

#[test]
fn it_can_only_be_replaced_unasked_while_its_locked_and_nothing_goes_on() {
    let mut s = Screen::new(accounts(3), 1.0);
    s.open(false);
    assert!(!s.app.is_shut());
    s.app.lock_up();
    s.frame(Vec::new());
    assert!(!s.app.is_shut(), "someone's looking at it");
    s.key(Key::Escape);
    assert!(s.app.is_shut());
    s.open(false);
    s.write("made");
    assert!(!s.app.is_shut(), "someone's typing");
    s.key(Key::Escape);
    assert!(s.app.is_shut());
}

// ---------------------------------------------------------------- the card by the clock

type Cards = Rc<RefCell<Vec<(String, Option<card::Told>)>>>;

/// With the cards on, and everything closed. What would have been shown is written down.
fn watching() -> (Screen, Arc<swap::pretend::Pretend>, Cards) {
    let mut screen = all();
    let cards = Cards::default();
    let told = cards.clone();
    screen.app.card = Box::new(move |whose, card| told.borrow_mut().push((whose.into(), card)));
    screen.open(false);
    let site = slowly(&mut screen, "a0", 1);
    screen.confirmations();
    screen.press("Notify me");
    assert!(screen.app.prefs.cards);
    screen.app.close();
    (screen, site, cards)
}

impl Screen {
    /// Half a minute later.
    fn next_look(&mut self) {
        (self.app.waiting.watched, self.app.waiting.calm) = (None, None);
        self.tell(Event::Due);
        self.settle();
    }
}

#[test]
fn a_card_knows_at_once_what_was_chosen_for_it() {
    let mut screen = all();
    let liked = Rc::new(std::cell::Cell::new((false, false)));
    let told = liked.clone();
    screen.app.cards_like = Box::new(move |private, still| told.set((private, still)));
    screen.settings(Section::General);
    screen.press("Animations");
    assert_eq!(liked.get(), (false, true));
    // There's no window here to leave out, so what its row does once Windows agreed.
    screen.app.prefs.hidden = true;
    screen.app.chosen();
    assert_eq!(liked.get(), (true, true));
}

/// Another one, made of one that's there.
fn one_more(site: &swap::pretend::Pretend, id: &str, kind: u64, headline: &str, summary: &str) {
    let face = "https://avatars.fastly.steamstatic.com/ember.jpg";
    let art = |name: &str| format!("https://community.fastly.steamstatic.com/economy/image/{name}/96fx96f");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steam/items");
    let show = |at: &str, name: &str| site.show(at, std::fs::read(folder.join(format!("{name}.png"))).unwrap());
    let (cap, key, gem) = (art("cap"), art("key"), art("gem"));
    [("cap", &cap), ("key", &key), ("gem", &gem)].into_iter().for_each(|(name, at)| show(at, name));
    show(face, "ember");
    let page = if kind == 2 { swap::pretend::trade_page(headline, face, &[(730, 1, &cap), (730, 2, &key), (730, 1, &cap), (730, 2, &key)], &[(730, 3, &gem)]) } else { String::new() };
    let icon = match kind {
        2 => Some(face.to_owned()),
        3 => Some(cap.clone()),
        _ => None,
    };
    site.put(serde_json::json!({ "id": id, "nonce": format!("n{id}"), "type": kind, "type_name": "Made up", "headline": headline, "summary": [summary], "creation_time": NOW, "icon": icon }), &page);
}

/// The last one that was told, and nothing after it.
fn last(cards: &Cards) -> card::Look {
    cards.borrow().last().and_then(|(_, told)| told.as_ref().map(|told| told.look.clone())).expect("a card was told last")
}

fn many_told(cards: &Cards) -> usize {
    cards.borrow().iter().filter(|(_, told)| told.is_some()).count()
}

#[test]
fn a_new_confirmation_goes_on_a_card_once() {
    let (mut screen, site, cards) = watching();
    screen.next_look();
    assert_eq!(many_told(&cards), 0, "those that were there before are no news");
    one_more(&site, "77", 2, "Quarry", "You will give up your Harbour cap and 3 other items");
    site.log();
    screen.next_look();
    let look = last(&cards);
    assert_eq!((look.title.as_str(), look.under.as_str()), ("Trade with Quarry", "To confirm on Northwind"));
    let [give, get] = look.sides.expect("what's in it");
    assert_eq!((give.many, give.first.len(), get.many), (4, 3, 1));
    // Those that are drawn have their picture. The third place says how many more there are.
    assert!(give.first[0].is_some() && give.first[1].is_some() && get.first[0].is_some() && look.picture.is_some());
    assert!(!screen.app.open && screen.app.settings.is_none(), "nothing opens by itself");
    assert!(!site.log().iter().any(|path| path.contains("ajaxop") || path.contains("Credentials")) && site.answered().is_empty());
    // Only once.
    screen.next_look();
    screen.next_look();
    assert_eq!(many_told(&cards), 1);
}

#[test]
fn nothing_is_asked_of_steam_unless_the_cards_are_on() {
    let mut screen = all();
    screen.open(false);
    let site = slowly(&mut screen, "a0", 1);
    screen.confirmations();
    screen.app.close();
    site.log();
    assert!(!screen.app.prefs.cards && screen.app.next_watch() == Duration::MAX);
    screen.next_look();
    assert!(site.log().is_empty());
}

#[test]
fn nothing_is_asked_while_its_locked_and_a_card_goes_then() {
    let (mut screen, site, cards) = watching();
    one_more(&site, "77", 2, "Quarry", "");
    screen.next_look();
    assert_eq!(many_told(&cards), 1);
    screen.app.lock_up();
    assert!(cards.borrow().last().unwrap().1.is_none(), "it names someone");
    site.log();
    screen.next_look();
    assert!(site.log().is_empty() && screen.app.lock.is_none());
}

#[test]
fn looking_for_news_never_puts_off_the_locking() {
    let (mut screen, _site, _cards) = watching();
    let long = Duration::from_secs(60 * screen.app.prefs.lock_after);
    let Some(before) = Instant::now().checked_sub(long - Duration::from_secs(1)) else { return };
    screen.app.active = before;
    screen.next_look();
    assert!(screen.app.active == before && screen.app.lock.is_some());
    let Some(before) = Instant::now().checked_sub(long) else { return };
    screen.app.active = before;
    screen.next_look();
    assert!(screen.app.lock.is_none());
}

#[test]
fn a_card_goes_once_its_answered_elsewhere_and_two_become_one() {
    let (mut screen, site, cards) = watching();
    one_more(&site, "77", 3, "Harbour cap", "$4.20");
    screen.next_look();
    let look = last(&cards);
    assert_eq!((look.title.as_str(), look.under.as_str(), look.sides.is_none()), ("Harbour cap", "$4.20", true));
    // The first is still there, as nobody has been at the PC.
    one_more(&site, "78", 3, "Brass key", "$0.10");
    one_more(&site, "79", 2, "Quarry", "");
    screen.next_look();
    let look = last(&cards);
    assert_eq!((look.title.as_str(), look.under.as_str()), ("3 to confirm", "1 trade and 2 sales"));
    // On the phone they were all answered.
    site.take(&["77", "78", "79"]);
    screen.next_look();
    assert!(cards.borrow().last().unwrap().1.is_none());
    // Something about the account itself says to be careful.
    one_more(&site, "80", 5, "Change phone number", "");
    screen.next_look();
    let look = last(&cards);
    assert!(look.careful && look.under == "Only if you asked for it");
    one_more(&site, "81", 3, "Brass key", "$0.10");
    screen.next_look();
    assert!(last(&cards).careful && last(&cards).under == "One is about your account");
}

#[test]
fn pressing_the_card_opens_it_and_answers_nothing() {
    let (mut screen, site, cards) = watching();
    one_more(&site, "77", 2, "Quarry", "");
    screen.next_look();
    let press = cards.borrow().last().unwrap().1.as_ref().unwrap().press.clone();
    press();
    screen.frame(Vec::new());
    screen.settle();
    assert!(screen.app.open && screen.app.looked_at(), "{:?}", screen.words());
    assert_eq!(screen.app.waiting.opened_id(), Some("77"));
    assert!(screen.has("Quarry") && screen.has("Approve") && site.answered().is_empty());
    assert!(cards.borrow().last().unwrap().1.is_none());
}

#[test]
fn no_card_comes_over_the_open_popup_or_for_a_trade_that_cant_be_read_whole() {
    let (mut screen, site, cards) = watching();
    screen.open(false);
    one_more(&site, "77", 2, "Quarry", "");
    screen.next_look();
    assert_eq!((many_told(&cards), screen.app.waiting.many("a0")), (0, Some(5)));
    screen.app.close();
    // Steam won't say what's in it: nothing is claimed about that.
    one_more(&site, "78", 2, "Fernhill", "");
    site.upset(swap::pretend::Upset { at: "details/78", done: false, instead: Err(swap::web::Silence) });
    screen.next_look();
    let look = last(&cards);
    assert!(look.title == "Trade with Fernhill" && look.sides.is_none() && look.picture.is_some());
}

#[test]
fn a_steam_that_wants_to_be_left_alone_is() {
    let (mut screen, site, cards) = watching();
    site.upset(swap::pretend::Upset { at: "getlist", done: false, instead: Ok(swap::pretend::status(429)) });
    screen.next_look();
    site.log();
    screen.app.waiting.watched = None;
    screen.tell(Event::Due);
    screen.settle();
    assert!(site.log().is_empty() && many_told(&cards) == 0);
}

#[test]
fn about_leads_to_the_site_the_source_and_someone_to_write_to() {
    let mut s = Screen::new(accounts(11), 1.0);
    s.settings(Section::About);
    let new = &*format!("New in {VERSION}");
    for link in ["Website", "Source code", new, "Contact"] {
        s.press(link);
    }
    s.wait(0.5);
    // A PC without anything to write mail with still says where to.
    assert!(s.words().contains(&popup::links::CONTACT) && !s.words().contains(&"Contact"), "{:?}", s.words());
}

/// The log is written before a version goes out, and its first line has to fit into its row.
#[test]
fn the_log_starts_with_this_version() {
    let (version, line) = popup::links::newest(CHANGELOG).expect("CHANGELOG.md has no newest version");
    assert_eq!(version, VERSION, "CHANGELOG.md doesn't have this version yet");
    assert!(line.chars().count() <= 60 && !line.contains(['*', '`', '[', '#']), "{line}");
}

#[test]
fn the_wheel_opens_the_settings_wherever_it_was() {
    // While it's closed, over the popup, over its menu, and over the popup as it's going.
    for before in 0..4 {
        let mut s = all();
        if before > 0 {
            s.open(before == 2);
        }
        if before == 3 {
            s.app.close();
        }
        s.tell.send(Event::Middle).unwrap();
        s.frame(Vec::new());
        assert!(s.app.settings.is_some(), "{before}");
        s.tell.send(Event::Shown).unwrap();
        s.wait(1.0);
        assert!(s.app.settings.is_some() && s.app.settings.as_ref().unwrap().section == Section::Accounts, "{before}");
        // Once more, and they stay on the page they're on.
        s.app.settings.as_mut().unwrap().section = Section::About;
        s.tell.send(Event::Middle).unwrap();
        s.wait(1.0);
        assert!(s.app.settings.is_some() && !(s.app.settings.as_ref().unwrap().section == Section::Accounts), "{before}");
    }
}
