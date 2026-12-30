//! A small card by the clock, for what someone should know now, such as a battery that's nearly empty. Windows has messages of its own, but
//! holds them back all day on a PC where another bar has taken the place of its own. The same file in every app that has something to say.
//!
//! It has a window and a thread to itself, and nothing of it is left once it's gone. It never takes the focus. While a game or a film fills
//! the screen it waits, and it only goes by itself once there's someone to have seen it.

use crate::{
    look::{self, ROOM},
    motion,
    paper::Paper,
    platform,
    taskbar::Screen,
};
use eframe::egui::{self, Color32, Event, PointerButton, Pos2, Rect, Vec2, pos2, vec2};
use std::{
    cell::RefCell,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Accessibility::NotifyWinEvent, Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// How far from the edges of the screen, in gaps.
const APART: i32 = 2;
/// While it can't be shown yet, how often that's looked at.
const PATIENCE: Duration = Duration::from_secs(5);
/// How often it's looked at whether someone's there, and how long it stays at least after it was pointed at.
const LOOK: Duration = Duration::from_millis(500);
const AFTER: Duration = Duration::from_millis(1500);

static PRIVATE: AtomicBool = AtomicBool::new(false);
static STILL: AtomicBool = AtomicBool::new(false);

/// Whether screenshots and recordings leave the cards out, and whether they come and go without moving. What Windows can't leave out isn't
/// shown at all then.
pub fn like(private: bool, still: bool) {
    PRIVATE.store(private, Relaxed);
    STILL.store(still, Relaxed);
}

/// Goes away.
const AWAY: u32 = WM_APP + 1;

pub struct Card {
    /// In words, for whoever has the screen read out.
    pub says: String,
    /// Without the room for its shadow.
    pub size: Vec2,
    /// How long it's there, from when someone's there to see it.
    pub stays: Duration,
    /// All of it, the sheet too. True if it may go now.
    pub draw: Box<dyn FnMut(&mut egui::Ui, Rect) -> bool>,
}

/// Made right before it's shown, so that it says how things are by then. None if there's nothing left to say. Again if something came in
/// between before anyone saw it.
type Make = Box<dyn FnMut() -> Option<Card> + Send>;

struct Line {
    waiting: Vec<(String, Make)>,
    running: bool,
    /// What the one that's there is about, and its window: nothing yet while it's being made.
    there: Option<(String, isize)>,
}

static LINE: Mutex<Line> = Mutex::new(Line { waiting: Vec::new(), running: false, there: None });

/// One after the other. If one about the same is still waiting, this takes its place; if it's there, it goes.
pub fn show(about: &str, make: impl FnMut() -> Option<Card> + Send + 'static) {
    let mut line = LINE.lock().unwrap();
    away(&mut line, about);
    match line.waiting.iter_mut().find(|(other, _)| other == about) {
        Some(old) => old.1 = Box::new(make),
        None => line.waiting.push((about.into(), Box::new(make))),
    }
    if !std::mem::replace(&mut line.running, true) {
        std::thread::spawn(run);
    }
}

/// It isn't so any more. Whether it's waiting or there, it goes.
pub fn take_back(about: &str) {
    let mut line = LINE.lock().unwrap();
    away(&mut line, about);
    line.waiting.retain(|(other, _)| other != about);
}

#[cfg(not(test))]
use platform::is_taken as taken;

/// The test decides it itself. A machine that nobody sits at always says no one may be disturbed.
#[cfg(test)]
fn taken() -> bool {
    tests::TAKEN.load(std::sync::atomic::Ordering::Relaxed)
}

fn away(line: &mut Line, about: &str) {
    match line.there.as_ref().filter(|(there, _)| there == about) {
        // It finds out when it has its window.
        Some((_, 0)) => line.there = None,
        Some((_, window)) => _ = unsafe { PostMessageW(*window as HWND, AWAY, 0, 0) },
        None => {}
    }
}

fn run() {
    loop {
        let (about, mut make) = {
            let mut line = LINE.lock().unwrap();
            if line.waiting.is_empty() {
                line.running = false;
                return;
            }
            if taken() {
                drop(line);
                std::thread::sleep(PATIENCE);
                continue;
            }
            let next = line.waiting.remove(0);
            line.there = Some((next.0.clone(), 0));
            next
        };
        let seen = make().is_none_or(|card| Shown::go(card, &about));
        let mut line = LINE.lock().unwrap();
        line.there = None;
        // It waits again, unless there's news about the same by now.
        if !seen && !line.waiting.iter().any(|(other, _)| *other == about) {
            line.waiting.insert(0, (about, make));
        }
    }
}

thread_local! {
    /// What came in for the window since it was drawn last.
    static CAME: RefCell<Came> = const { RefCell::new(Came { events: Vec::new(), away: false, moved: false }) };
}

#[derive(Default)]
struct Came {
    /// In the screen's dots, from the corner of the window.
    events: Vec<Event>,
    away: bool,
    /// The screen isn't what it was.
    moved: bool,
}

unsafe extern "system" fn hear(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || pos2((l & 0xFFFF) as i16 as f32, (l >> 16 & 0xFFFF) as i16 as f32);
    let button = |button, pressed| Event::PointerButton { pos: at(), button, pressed, modifiers: egui::Modifiers::NONE };
    let event = match message {
        WM_MOUSEMOVE => {
            let mut ask = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            unsafe { TrackMouseEvent(&mut ask) };
            Event::PointerMoved(at())
        }
        WM_MOUSELEAVE => Event::PointerGone,
        WM_LBUTTONDOWN => button(PointerButton::Primary, true),
        WM_LBUTTONUP => button(PointerButton::Primary, false),
        WM_RBUTTONDOWN => button(PointerButton::Secondary, true),
        WM_RBUTTONUP => button(PointerButton::Secondary, false),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            CAME.with_borrow_mut(|came| came.moved = true);
            return 0;
        }
        AWAY | WM_CLOSE => {
            CAME.with_borrow_mut(|came| came.away = true);
            return 0;
        }
        // A click on it leaves the keyboard where it is.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // This can call back in here.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    };
    CAME.with_borrow_mut(|came| came.events.push(event));
    0
}

struct Shown {
    window: HWND,
    ctx: egui::Context,
    paper: Paper,
    card: Card,
    since: Instant,
    place: POINT,
    size: SIZE,
    scale: f32,
    picture: Option<Sheet>,
}

/// The dots that Windows shows, which it takes from a picture of its own kind.
struct Sheet {
    screen: HDC,
    picture: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
}

impl Sheet {
    fn new(size: SIZE) -> Option<Self> {
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.cx, biHeight: -size.cy, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut bits = ptr::null_mut();
            let screen = CreateCompatibleDC(ptr::null_mut());
            let picture = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if picture.is_null() {
                DeleteDC(screen);
                return None;
            }
            Some(Self { screen, picture, before: SelectObject(screen, picture), bits: bits.cast() })
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.screen, self.before);
            DeleteObject(self.picture);
            DeleteDC(self.screen);
        }
    }
}

impl Shown {
    /// Until it's gone again. False if it had to go before anyone was there to see it.
    fn go(card: Card, about: &str) -> bool {
        unsafe {
            let (class, own) = (platform::wide(&format!("{}Card", platform::name())), GetModuleHandleW(ptr::null()));
            // The second time it's there already.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), hInstance: own, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..std::mem::zeroed() });
            let window = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), platform::wide(&card.says).as_ptr(), WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), own, ptr::null());
            if window.is_null() {
                return true;
            }
            if PRIVATE.load(Relaxed) && SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) == 0 {
                DestroyWindow(window);
                return true;
            }
            CAME.take();
            {
                let mut line = LINE.lock().unwrap();
                if line.there.is_none() {
                    // It isn't so any more.
                    DestroyWindow(window);
                    return true;
                }
                line.there = Some((about.into(), window as isize));
            }
            motion::settle(STILL.load(Relaxed));
            let ctx = egui::Context::default();
            look::style(&ctx);
            let mut shown = Self { window, ctx, paper: Paper::default(), card, since: Instant::now(), place: POINT { x: 0, y: 0 }, size: SIZE { cx: 0, cy: 0 }, scale: 1.0, picture: None };
            let seen = shown.stay();
            DestroyWindow(window);
            seen
        }
    }

    /// Into the corner by the clock, on the screen that's in use, or on the one where it is.
    fn settle(&mut self, first: bool) {
        unsafe {
            let mut at = POINT { x: self.place.x + self.size.cx / 2, y: self.place.y + self.size.cy / 2 };
            if first {
                GetCursorPos(&mut at);
            }
            let Screen { work, whole, gap, room, own } = Screen::at(at.x, at.y, ROOM);
            self.scale = room as f32 / ROOM;
            let size = ((self.card.size + Vec2::splat(2.0 * ROOM)) * self.scale).round();
            self.size = SIZE { cx: size.x as i32, cy: size.y as i32 };
            let edge = gap * APART - room;
            // Other bars than Windows' own leave a gap of theirs above them, so with it the two are about the same.
            let theirs = if !own && work.bottom < whole.bottom { gap } else { 0 };
            self.place = POINT { x: work.right - self.size.cx - edge, y: work.bottom - self.size.cy - edge + theirs };
            self.picture = Sheet::new(self.size);
        }
    }

    /// Draws it, unless nothing has changed since. True if it may go, and how long until it wants to be drawn again.
    fn draw(&mut self, events: Vec<Event>) -> (bool, Duration) {
        let whole = vec2(self.size.cx as f32, self.size.cy as f32) / self.scale;
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, whole)), time: Some(self.since.elapsed().as_secs_f64()), focused: true, events, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().native_pixels_per_point = Some(self.scale);
        let sheet = Rect::from_min_size(Pos2::ZERO, whole).shrink(ROOM);
        let (draw, mut done) = (&mut self.card.draw, false);
        let out = self.ctx.run_ui(input, |ui| done |= draw(ui, sheet));
        self.paper.take(out.textures_delta, out.shapes);
        let (_, _, dots) = self.paper.draw(&self.ctx, whole, self.scale, Color32::TRANSPARENT);
        if let Some(picture) = &self.picture {
            let long = (self.size.cx * self.size.cy) as usize;
            // It's as big as it was asked to be, and nobody else writes there.
            let to = unsafe { std::slice::from_raw_parts_mut(picture.bits, long * 4) };
            for (to, [r, g, b, solid]) in to.chunks_exact_mut(4).zip(dots) {
                to.copy_from_slice(&[b, g, r, solid]);
            }
        }
        (done, out.viewport_output.values().map(|view| view.repaint_delay).min().unwrap_or(Duration::MAX).max(motion::BEAT))
    }

    /// Shows what was drawn: this much of it, and as far up as it belongs by then.
    fn put(&self, there: f32) {
        let Some(picture) = &self.picture else { return };
        let place = POINT { x: self.place.x, y: self.place.y + (10.0 * self.scale * (1.0 - there)).round() as i32 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (there * 255.0).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe { UpdateLayeredWindow(self.window, ptr::null_mut(), &place, &self.size, picture.screen, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA) };
    }

    fn stay(&mut self) -> bool {
        self.settle(true);
        let long = if motion::calm() { 0.0 } else { motion::SMOOTH };
        let (_, mut again) = self.draw(Vec::new());
        self.put(0.0);
        let pointer = || {
            let mut at = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut at) };
            (at.x, at.y)
        };
        let start = pointer();
        unsafe {
            ShowWindow(self.window, SW_SHOWNOACTIVATE);
            SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            // Whoever has the screen read out hears it now.
            NotifyWinEvent(EVENT_SYSTEM_ALERT, self.window, OBJID_ALERT, 0);
        }
        // The first picture can take a while, and that isn't part of it.
        let began = Instant::now();
        let mut drawn = Instant::now();
        let (mut until, mut going): (Option<Instant>, Option<Instant>) = (None, None);
        let (mut over, mut looked, mut put, mut fresh, mut seen) = (false, Instant::now(), 0.0, false, true);
        loop {
            let now = Instant::now();
            let part = |since: Instant| if long > 0.0 { motion::ease(now.duration_since(since).as_secs_f32() / long) } else { 1.0 };
            let (come, gone) = (part(began), going.map_or(0.0, part));
            if going.is_some() && gone >= 1.0 {
                return seen;
            }
            let there = come * (1.0 - gone);
            if there != put || fresh {
                self.put(there);
                (put, fresh) = (there, false);
            }
            // How long nothing has to be done.
            let mut rest = if come < 1.0 || going.is_some() { motion::BEAT } else { until.map_or(LOOK, |until| until.saturating_duration_since(now).min(LOOK)) };
            rest = rest.min(again.saturating_sub(now.duration_since(drawn)).max(Duration::from_millis(1)));
            // A press or a letting go is never left waiting for the next look.
            unsafe { MsgWaitForMultipleObjectsEx(0, ptr::null(), rest.as_millis().clamp(1, 1000) as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
            let mut message: MSG = unsafe { std::mem::zeroed() };
            while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe { DispatchMessageW(&message) };
            }
            let Came { mut events, away, moved } = CAME.take();
            let now = Instant::now();
            if moved {
                self.settle(false);
            }
            if moved || !events.is_empty() || now.duration_since(drawn) >= again {
                for event in &mut events {
                    match event {
                        Event::PointerMoved(at) | Event::PointerButton { pos: at, .. } => {
                            *at = (at.to_vec2() / self.scale).to_pos2();
                            over = Rect::from_min_size(Pos2::ZERO, self.card.size + Vec2::splat(2.0 * ROOM)).shrink(ROOM).contains(*at);
                        }
                        Event::PointerGone => over = false,
                        _ => {}
                    }
                }
                let done;
                (done, again) = self.draw(events);
                (drawn, fresh) = (now, true);
                if done && going.is_none() {
                    going = Some(now);
                }
            }
            if over && let Some(until) = &mut until {
                *until = (*until).max(now + AFTER);
            }
            if until.is_none() && (over || pointer() != start) {
                until = Some(now + self.card.stays);
            }
            let mut ends = away || until.is_some_and(|until| now >= until);
            // A game that has begun meanwhile, or Windows was locked.
            if !ends && going.is_none() && now.duration_since(looked) >= LOOK {
                looked = now;
                if taken() {
                    (ends, seen) = (true, until.is_some());
                }
            }
            if ends && going.is_none() {
                going = Some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A game fills the screen.
    pub static TAKEN: AtomicBool = AtomicBool::new(false);

    /// The card that's there, by its words.
    fn there() -> Option<HWND> {
        let window = unsafe { FindWindowW(platform::wide(&format!("{}Card", platform::name())).as_ptr(), ptr::null()) };
        (!window.is_null() && unsafe { IsWindowVisible(window) } != 0).then_some(window)
    }

    fn until(what: &str, holds: impl Fn() -> bool) {
        let since = Instant::now();
        while !holds() {
            assert!(since.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn a_card(stays: u64, pressed: &'static AtomicUsize) -> Card {
        let draw = move |ui: &mut egui::Ui, sheet: Rect| {
            look::sheet(ui.painter(), sheet);
            let gone = ui.interact(sheet, egui::Id::unique("card"), egui::Sense::click()).clicked();
            pressed.fetch_add(gone.into(), Relaxed);
            gone
        };
        Card { says: "A card".into(), size: vec2(200.0, 60.0), stays: Duration::from_millis(stays), draw: Box::new(draw) }
    }

    /// One test, as there's one corner.
    #[test]
    fn a_card_comes_waits_for_someone_and_goes() {
        static PRESSED: AtomicUsize = AtomicUsize::new(0);
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let _alone = crate::taskbar::SHOWING.lock();
        // Nor any window of the other tests.
        let _turn = crate::platform::tests::TURN.lock();
        TAKEN.store(true, Relaxed);
        show("one", || Some(a_card(300, &PRESSED)));
        std::thread::sleep(Duration::from_millis(500));
        assert!(there().is_none(), "it waits for the game to be over");
        TAKEN.store(false, Relaxed);
        until("it comes", || there().is_some());
        let window = there().unwrap();
        assert_ne!(unsafe { GetForegroundWindow() }, window, "it never takes the focus");
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(window, &mut rect) };
        let Screen { work, gap, room, .. } = Screen::at(rect.left, rect.top, ROOM);
        assert!((rect.right - room - (work.right - 2 * gap)).abs() <= 1, "beside the edge");
        // Nobody has moved the mouse, so nobody's there.
        std::thread::sleep(Duration::from_millis(1200));
        assert!(there().is_some(), "it waits to be seen");
        // Meanwhile there's another to say, and one that's no longer so.
        show("two", || {
            MADE.fetch_add(1, Relaxed);
            Some(a_card(60_000, &PRESSED))
        });
        show("three", || {
            MADE.fetch_add(10, Relaxed);
            None
        });
        show("four", || panic!("it was taken back"));
        take_back("four");
        assert_eq!(MADE.load(Relaxed), 0, "one after the other");
        unsafe {
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            SetCursorPos(at.x + 5, at.y + 5);
        }
        until("the next one comes", || MADE.load(Relaxed) == 1 && there().is_some());
        // A click, as Windows tells it.
        let middle = 60 << 16 | 100;
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            unsafe { PostMessageW(there().unwrap(), message, 0, middle) };
            std::thread::sleep(Duration::from_millis(100));
        }
        until("it was pressed", || PRESSED.load(Relaxed) == 1 && there().is_none());
        until("nothing is left", || !LINE.lock().unwrap().running);
        assert_eq!(MADE.load(Relaxed), 11);
        // It's no longer so while it's being made.
        show("six", || {
            take_back("six");
            Some(a_card(60_000, &PRESSED))
        });
        until("nobody sees it", || !LINE.lock().unwrap().running);
        assert!(there().is_none());
        show("five", || Some(a_card(60_000, &PRESSED)));
        until("it comes again", || there().is_some());
        take_back("five");
        until("and goes", || there().is_none() && !LINE.lock().unwrap().running);
    }
}
