//! Someone who presses anything, in any order, while Steam changes under their hands. Nothing may fall over, nothing may be seen while
//! it's locked, nothing is answered twice, what's written down has to be what's shown, and everything has to come to rest again.
//! `MONKEYS=500 cargo test monkey -- --nocapture` for a long one.

use super::tests::{KEYS, NAMES, NOW, Screen, nicknamed};
use super::*;
use eframe::egui::Event as E;
use settings::Section;

/// Whatever reaches out of here is pressed as well, and would end the test itself or change the PC.
pub static STAYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const PASSWORD: &str = "made up only";

/// Small, and the same for the same start.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % below.max(1)
    }

    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.roll(of.len())]
    }
}

/// Says what was done if it ends badly.
struct Diary(u64, Vec<String>);

impl Drop for Diary {
    fn drop(&mut self) {
        if std::thread::panicking() {
            println!("start {}: {}", self.0, self.1.join(" | "));
        }
    }
}

fn button(at: Pos2, pressed: bool) -> E {
    E::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn press(screen: &mut Screen, at: Pos2) {
    screen.frame(vec![E::PointerMoved(at)]);
    screen.frame(vec![E::PointerMoved(at), button(at, true)]);
    screen.frame(vec![button(at, false)]);
}

fn key(screen: &mut Screen, key: Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        screen.frame(vec![E::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
    }
}

fn whole(screen: &mut Screen, diary: &Diary) {
    let last = diary.1.last();
    if screen.app.lock.is_none() {
        screen.frame(Vec::new());
    }
    let app = &screen.app;
    if app.lock.is_none() {
        assert!(app.contents.accounts.is_empty(), "after {last:?}");
        let shown = screen.words().into_iter().find(|word| NAMES.iter().any(|name| word.to_lowercase().contains(&name.to_lowercase())));
        assert_eq!(shown, None, "seen while it's locked, after {last:?}");
    }
    let mut ids: Vec<&str> = app.contents.accounts.iter().map(|account| account.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), app.contents.accounts.len(), "two are one after {last:?}");
    for site in app.waiting.made_up.values() {
        let answered = site.answered();
        let once: std::collections::HashSet<&str> = answered.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(once.len(), answered.len(), "answered twice, after {last:?}: {answered:?}");
    }
}

/// Someone signs in elsewhere, starts a game, or Steam has something new to ask.
fn change(screen: &mut Screen, dice: &mut Dice) -> String {
    let (what, which) = (dice.roll(6), dice.roll(100));
    let sites: Vec<_> = screen.app.waiting.made_up.values().cloned().collect();
    match what {
        0 | 1 => {
            let file = screen.app.source.as_ref().unwrap().folder.join("made-up.json");
            let mut all: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            let users: Vec<u64> = steam::read_users(&screen.app.source.as_ref().unwrap().folder).iter().filter_map(|user| steam::short(user.id)).map(u64::from).collect();
            if what == 0 {
                all["signed_in"] = if which % 5 == 0 { 0.into() } else { (*dice.one(&users)).into() };
            } else {
                all["playing"] = [0, 101, 102][which % 3].into();
            }
            std::fs::write(file, all.to_string()).unwrap();
        }
        2 | 3 if !sites.is_empty() => {
            let kind = [2, 3, 5, 6, 9][which % 5];
            dice.one(&sites).put(
                serde_json::json!({ "id": format!("m{}", screen.app.now() + which as u64 + sites.len() as u64 * 1000 + dice.roll(1 << 30) as u64), "nonce": "n", "creation_time": NOW, "type": kind, "type_name": "Made up", "headline": "Someone", "summary": ["A line"], "icon": null }),
                "<p>Words</p>",
            );
        }
        4 if !sites.is_empty() => dice.one(&sites).forget(which % 2 == 0),
        5 if !sites.is_empty() => {
            let at = *dice.one(&["getlist", "details", "ajaxop", "Token"]);
            let instead = if which % 2 == 0 { Err(swap::web::Silence) } else { Ok(swap::pretend::status([429, 500, 403][which % 3])) };
            dice.one(&sites).upset(swap::pretend::Upset { at, done: which % 4 < 2, instead });
        }
        _ => return "nothing changes".into(),
    }
    format!("Steam {what} {which}")
}

/// One of many things someone may do.
fn act(screen: &mut Screen, dice: &mut Dice) -> String {
    let size = screen.size();
    let anywhere = pos2(dice.roll(size.x as usize) as f32, dice.roll(size.y as usize) as f32);
    let word = if screen.texts.is_empty() { None } else { Some(dice.one(&screen.texts).clone()) };
    // Locked, it's soon opened again, or there'd be little to do.
    if screen.app.lock.is_none() && screen.app.door.trying_is_over() && dice.roll(3) == 0 {
        if !screen.app.open && screen.app.settings.is_none() {
            screen.open(false);
        }
        super::tests::unlock(screen, PASSWORD);
        return "unlock".into();
    }
    match dice.roll(24) {
        0..=8 => {
            let Some((word, place)) = word else { return "nothing to press".into() };
            press(screen, place.center());
            format!("press {word:?} at {:?}", place.center())
        }
        9..=11 => {
            press(screen, anywhere);
            format!("press {anywhere:?}")
        }
        12 => {
            let to = pos2(dice.roll(size.x as usize) as f32, dice.roll(size.y as usize) as f32);
            screen.frame(vec![E::PointerMoved(anywhere)]);
            screen.frame(vec![button(anywhere, true)]);
            for step in 1..=6 {
                screen.frame(vec![E::PointerMoved(anywhere + (to - anywhere) * step as f32 / 6.0)]);
            }
            screen.frame(vec![button(to, false)]);
            format!("drag {anywhere:?} to {to:?}")
        }
        13 => {
            let lines = dice.roll(61) as f32 - 30.0;
            screen.frame(vec![E::PointerMoved(anywhere)]);
            screen.frame(vec![E::MouseWheel { source: egui::MouseWheelSource::Wheel, unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: Default::default() }]);
            format!("wheel {lines}")
        }
        14..=15 => {
            let which = *dice.one(&[Key::Tab, Key::Tab, Key::Enter, Key::Space, Key::Escape, Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::Backspace, Key::Delete, Key::F, Key::Z]);
            let modifiers = *dice.one(&[egui::Modifiers::NONE, egui::Modifiers::NONE, egui::Modifiers::COMMAND, egui::Modifiers::SHIFT, egui::Modifiers { ctrl: true, alt: true, ..Default::default() }]);
            key(screen, which, modifiers);
            format!("key {which:?} {modifiers:?}")
        }
        16..=17 => {
            let text = *dice.one(&["Hollow", "Zoë’s 夜 one", "", " ", "someone_new", "a very long name that goes on and on and on", KEYS[1]]);
            screen.frame(vec![if dice.roll(2) == 0 { E::Text(text.into()) } else { E::Paste(format!("{text}\r\n")) }]);
            format!("type {text:?}")
        }
        18 => {
            let menu = dice.roll(4) == 0;
            screen.open(menu);
            format!("open, menu {menu}")
        }
        19 => {
            let which = dice.roll(6);
            screen.tell([Event::Beside, Event::Closed, Event::Middle, Event::Locked, Event::Due, Event::Refused].into_iter().nth(which).unwrap());
            screen.frame(Vec::new());
            format!("event {which}")
        }
        20 => {
            if screen.app.lock.is_none() || screen.app.settings.is_some() {
                return "no other page".into();
            }
            let section = *dice.one(&[Section::Accounts, Section::Accounts, Section::Confirmations, Section::Switching, Section::General, Section::Security, Section::About]);
            screen.app.open_settings(section);
            format!("settings {}", section as usize)
        }
        _ => change(screen, dice),
    }
}

fn run(start: u64, long: usize) {
    let mut dice = Dice(start.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut diary = Diary(start, Vec::new());
    let mut screen = Screen::new(nicknamed(), *dice.one(&[1.0, 1.25, 1.5, 2.0]));
    // It would ask for frames for as long as this draws, which goes on here once it's closed.
    screen.ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
    // A window of Windows' own would stay open.
    let file = screen.folder().join("new.maFile");
    std::fs::write(&file, serde_json::json!({ "account_name": "someone_else", "shared_secret": KEYS[2] }).to_string()).unwrap();
    let again = std::sync::atomic::AtomicUsize::new(0);
    screen.app.ask = Arc::new(move |_, _| if again.fetch_add(1, Ordering::Relaxed) % 2 == 0 { vec![file.clone()] } else { Vec::new() });
    screen.open(false);
    assert!(screen.app.change(|_| {}));
    for _ in 0..long {
        let did = act(&mut screen, &mut dice);
        diary.1.push(did);
        // Sometimes the next one comes before the last has settled.
        screen.wait(if dice.roll(3) == 0 { 1.0 } else { dice.roll(20) as f32 / 60.0 });
        whole(&mut screen, &diary);
    }
    diary.1.push("the end".into());
    let since = Instant::now();
    while screen.app.run.is_some() || screen.app.waiting.answering() || screen.app.waiting.busy() || screen.app.looking.is_some() || !screen.app.door.trying_is_over() || screen.app.choosing.load(Ordering::Relaxed) {
        assert!(since.elapsed() < Duration::from_secs(90), "it's never done");
        std::thread::sleep(Duration::from_millis(10));
        screen.frame(Vec::new());
    }
    for _ in 0..6 {
        key(&mut screen, Key::Escape, Default::default());
        screen.wait(0.5);
    }
    // These go by the clock on the wall, which is far behind here.
    (screen.app.toast, screen.app.copied) = (None, None);
    screen.frame(vec![E::PointerGone]);
    whole(&mut screen, &diary);
    screen.wait(6.0);
    if screen.delay() < Duration::from_millis(900) {
        diary.1.push(format!("open {}, settings {}, shows {:?}, again because of {:?}", screen.app.open, screen.app.settings.is_some(), screen.words(), screen.ctx.repaint_causes()));
        panic!("it never rests");
    }
    assert!(!screen.app.open && screen.app.settings.is_none(), "Escape closes it");
    if screen.app.lock.is_some() {
        let (saved, _) = vault::open(&vault::read(&vault::file(&screen.app.folder)).unwrap(), PASSWORD).unwrap();
        assert!(saved == screen.app.contents, "what's written down is what's shown");
    }
}

#[test]
fn a_monkey_breaks_nothing() {
    STAYS.store(true, Ordering::Relaxed);
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let (many, first) = (number("MONKEYS").unwrap_or(4), number("MONKEY").unwrap_or(1));
    let next = std::sync::atomic::AtomicU64::new(first);
    let fell = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|all| {
        for _ in 0..4 {
            all.spawn(|| {
                loop {
                    let start = next.fetch_add(1, Ordering::Relaxed);
                    if start >= first + many {
                        return;
                    }
                    if std::panic::catch_unwind(|| run(start, 80)).is_err() {
                        fell.lock().unwrap().push(start);
                    }
                }
            });
        }
    });
    let fell = fell.lock().unwrap();
    assert!(fell.is_empty(), "these fell, try each with MONKEY=<start> MONKEYS=1: {fell:?}");
}
