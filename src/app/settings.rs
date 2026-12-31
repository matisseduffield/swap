//! The settings: an ordinary window with a sidebar. The pages about one account are in `account`, those for adding in `adding`.

use super::*;
use list::part;

mod account;
mod adding;
mod recovery;

pub(super) use adding::Form;

const SIDE: f32 = 192.0;
const COLUMN: f32 = 236.0;
const EDGE: f32 = 24.0;
const BAR: Color32 = Color32::from_rgb(0x1B, 0x1D, 0x1F);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Accounts,
    /// What Steam wants a yes for.
    Confirmations,
    /// How Steam starts, and what happens then.
    Switching,
    General,
    Security,
    About,
}

/// What's beside the list of accounts.
pub(super) enum View {
    /// Someone, or whoever is first.
    Show(Option<String>),
    Add,
    /// Those Steam knows here, but for the ones that are left out.
    Here(Vec<u64>),
    Form(Form),
    /// Someone's recovery code, while it's typed.
    Recovery(recovery::Typed),
}

/// Another master password on its way.
#[derive(Default)]
struct Change {
    old: Zeroizing<String>,
    new: Zeroizing<String>,
    again: Zeroizing<String>,
    /// Whether a whole line was pasted as the old one.
    line: bool,
    problem: Option<&'static str>,
    fresh: bool,
}

pub struct Settings {
    pub section: Section,
    pub(super) view: View,
    change: Option<Change>,
    scroll: f32,
    advanced: bool,
    /// Whether taking someone away has been asked about.
    sure: bool,
    /// The wide pictures of what someone plays, and who that is.
    pub(super) banners: HashMap<u32, Option<Arc<image::RgbaImage>>>,
    whose: String,
    naming: Option<Naming>,
    /// Whether the next keys pressed are to open Swap from now on.
    listening: bool,
}

/// A nickname while it's typed.
struct Naming {
    id: String,
    text: String,
    fresh: bool,
}

fn turned() -> Id {
    Id::unique("page turned")
}

fn rolled() -> Id {
    Id::unique("page scroll")
}

fn boxes() -> [Id; 3] {
    ["old", "new", "again"].map(|name| Id::unique(("change", name)))
}

impl Settings {
    pub fn at(section: Section) -> Self {
        Self { section, view: View::Show(None), change: None, scroll: 0.0, advanced: false, sure: false, banners: HashMap::new(), whose: String::new(), naming: None, listening: false }
    }

    pub fn listening(&self) -> bool {
        self.listening
    }

    /// Whether it's their own page that's shown.
    pub fn shows(&self, id: &str) -> bool {
        self.section == Section::Accounts && matches!(&self.view, View::Show(Some(shown)) if shown == id)
    }

    /// Something's being typed or chosen that isn't saved yet.
    pub fn in_use(&self) -> bool {
        !matches!(self.view, View::Show(_)) || self.change.is_some() || self.naming.is_some() || self.sure || self.listening
    }

    /// Everything typed or shown.
    pub fn forget(&mut self, ctx: &egui::Context) {
        *self = Self::at(self.section);
        forget_typing(ctx, account::nickname_box());
        boxes().into_iter().chain(adding::boxes()).for_each(|id| forget_typing(ctx, id));
    }

    /// Starts a page from its top.
    fn turn(&mut self, ctx: &egui::Context) {
        (self.scroll, self.advanced, self.sure, self.change, self.listening) = (0.0, false, false, None, false);
        boxes().into_iter().chain(adding::boxes()).for_each(|id| forget_typing(ctx, id));
        motion::jump(ctx, rolled(), 0.0);
        motion::begin(ctx, turned());
    }
}

/// What's at the right of a line on a card.
pub(super) enum End<'a> {
    Value(&'a str),
    /// There's something, and it isn't shown.
    Stars,
    Switch(bool),
    More,
    Nothing,
}

pub(super) struct Line<'a> {
    pub icon: Icon,
    pub colour: Color32,
    pub words: &'a str,
    pub end: End<'a>,
    /// Whether there's one above it on the same card.
    pub below: bool,
}

/// One line of a card, with a coloured drawing in front.
pub(super) fn line(ui: &egui::Ui, rect: Rect, line: &Line<'_>) -> egui::Response {
    let answer = press(ui, rect, Id::unique(("line", line.words)), line.words);
    let (ctx, painter) = (ui.ctx(), ui.painter());
    if line.below {
        painter.hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
    }
    let lit = near(ctx, &answer);
    glow(painter, rect.shrink(4.0), 9.0, 12, lit);
    focused(painter, rect.shrink(4.0), 9.0, &answer);
    let tile = if rect.height() < 45.0 { 24.0 } else { 26.0 };
    badge(painter, rect.left_center() + vec2(12.0 + tile / 2.0, 0.0), line.icon, line.colour, tile);
    write(painter, rect.left_center() + vec2(12.0 + tile + 12.0, 0.0), line.words, medium(14.0), rect.width() * 0.6, TEXT);
    let end = rect.right_center() - vec2(13.0, 0.0);
    match line.end {
        End::Value(value) => {
            write_to(painter, end, value, medium(13.5), rect.width() * 0.55, QUIET.lerp_to_gamma(TEXT, lit));
        }
        End::Stars => stars(painter, end, QUIET.lerp_to_gamma(TEXT, lit)),
        End::Switch(on) => toggle(ui, end - vec2(17.0, 0.0), answer.id, on),
        End::More => draw(painter, end - vec2(5.0, 0.0), Icon::Right, 14.0, 1.6, QUIET.lerp_to_gamma(TEXT, lit)),
        End::Nothing => {}
    }
    answer
}

pub(super) fn card(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, round(13.0), CARD);
}

/// A few words next to each other, one of which counts. Gives back what was pressed.
pub(super) fn segments(ui: &egui::Ui, end: Pos2, name: &str, words: &[&str], on: usize) -> Option<usize> {
    let sizes: Vec<f32> = words.iter().map(|w| layout(ui.painter(), w, bold(12.5), 200.0, TEXT).size().x.ceil() + 22.0).collect();
    let all = Rect::from_min_max(pos2(end.x - sizes.iter().sum::<f32>() - 6.0, end.y - 15.0), pos2(end.x, end.y + 15.0));
    ui.painter().rect_filled(all, round(9.0), Color32::from_black_alpha(90));
    let (mut left, mut pressed) = (all.left() + 3.0, None);
    for (at, (word, wide)) in words.iter().zip(sizes).enumerate() {
        let rect = Rect::from_min_size(pos2(left, all.top() + 3.0), vec2(wide, 24.0));
        left += wide;
        let answer = press(ui, rect, Id::unique((name, at)), word);
        let there = motion::turn(ui.ctx(), answer.id.with("on"), at == on, motion::QUICK);
        if there > 0.0 {
            let grown = Rect::from_center_size(rect.center(), rect.size() * (0.8 + 0.2 * there));
            ui.painter().rect_filled(grown, round(7.0), Color32::from_rgb(0x4A, 0x50, 0x54).gamma_multiply(there));
        }
        focused(ui.painter(), rect, 7.0, &answer);
        write_mid(ui.painter(), rect.center(), word, bold(12.5), wide, QUIET.lerp_to_gamma(TEXT, there.max(near(ui.ctx(), &answer))));
        if answer.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}

fn title(ui: &egui::Ui, room: Rect, words: &str) {
    write(ui.painter(), room.min + vec2(0.0, 13.0), words, bold(20.0), room.width() - 40.0, TEXT);
}

impl App {
    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.settings_window(ui));
    }

    fn settings_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // On a low screen the bar leaves less than that.
        let all = Rect::from_min_size(Pos2::ZERO, vec2(SETTINGS.x, SETTINGS.y.min(ctx.content_rect().height())));
        ui.painter().rect_filled(all, 0.0, look::PANEL);
        if ui.interact(all, Id::unique("window"), Sense::drag()).drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let close = pos2(all.right() - 28.0, 28.0);
        if self.lock.is_none() {
            self.draw_door(ui, all);
        } else {
            let side = all.with_max_x(SIDE);
            self.sidebar(ui, side);
            let Some(section) = self.settings.as_ref().map(|s| s.section) else { return };
            let gone = motion::run(&ctx, turned(), motion::SMOOTH).map_or(1.0, |at| motion::ease(at / motion::SMOOTH));
            let room = Rect::from_min_max(pos2(SIDE, 0.0), all.max);
            if section != Section::Accounts {
                self.keep_nickname();
            }
            if section == Section::Accounts {
                self.accounts(ui, room, gone);
            } else if section == Section::Confirmations {
                self.confirmations_page(ui, room, gone);
            } else {
                let mut page = part(ui, room);
                page.multiply_opacity(gone);
                // These are as high as the window usually is, so there's only something to scroll on a low screen.
                let mut scroll = self.settings.as_ref().map_or(0.0, |s| s.scroll);
                let at = roll(ui, rolled(), &mut scroll, room, SETTINGS.y, 46.0);
                if let Some(settings) = &mut self.settings {
                    settings.scroll = scroll;
                }
                let whole = Rect::from_min_size(room.min - vec2(0.0, at), vec2(room.width(), SETTINGS.y));
                let inner = whole.shrink2(vec2(EDGE, 18.0)).translate(vec2(0.0, motion::near(&ctx, 7.0 * (1.0 - gone))));
                match section {
                    Section::Switching => self.switching(&page, inner),
                    Section::General => self.general(&page, inner),
                    Section::Security => self.security(&mut page, inner),
                    _ => self.about(&page, inner),
                }
                scroll_bar(ui.painter(), room.with_max_x(room.right() - 1.0), SETTINGS.y, at);
            }
        }
        let over_banner = self.lock.is_some() && self.settings.as_ref().is_some_and(|s| s.section == Section::Accounts && matches!(s.view, View::Show(_)));
        let dark = motion::turn(&ctx, Id::unique("dark cross"), over_banner, motion::SMOOTH);
        ui.painter().circle_filled(close, 14.0, Color32::from_black_alpha((95.0 * dark) as u8));
        if icon_button(ui, close, 30.0, Icon::Cross, "Close").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) && !self.step_back() {
            self.close();
        }
        // Under what it's about, and above the buttons at the foot of a page.
        let (left, foot) = match self.settings.as_ref().filter(|_| self.lock.is_some()) {
            Some(s) if s.section == Section::Confirmations => (SIDE + confirm_page::COLUMN, 60.0),
            Some(s) if s.section == Section::Accounts => (SIDE + COLUMN, if matches!(s.view, View::Form(_) | View::Here(_) | View::Recovery(_)) { 48.0 } else { 0.0 }),
            Some(_) => (SIDE, 0.0),
            None => (0.0, 0.0),
        };
        self.draw_toast(ui, Rect::from_min_max(pos2(left, 0.0), all.max - vec2(0.0, foot)));
    }

    /// Escape closes what's open on a page first. False if there was nothing.
    fn step_back(&mut self) -> bool {
        if self.lock.is_none() {
            return false;
        }
        let ctx = self.ctx.clone();
        if self.settings.as_mut().is_some_and(|settings| settings.naming.take().is_some()) {
            forget_typing(&ctx, account::nickname_box());
            return true;
        }
        if self.list.escape(&ctx) {
            return true;
        }
        let Some(settings) = &mut self.settings else { return false };
        if std::mem::take(&mut settings.sure) || std::mem::take(&mut settings.listening) {
            return true;
        }
        if settings.section == Section::Confirmations {
            return self.step_out();
        }
        let back = match &settings.view {
            _ if settings.section != Section::Accounts => settings.change.is_some().then_some(None),
            View::Form(form) => Some(Some(form.id.clone().map_or(View::Add, |id| View::Show(Some(id))))),
            View::Recovery(typed) => Some(Some(View::Show(Some(typed.id.clone())))),
            View::Here(_) => Some(Some(View::Add)),
            _ => None,
        };
        let Some(view) = back else { return false };
        settings.turn(&ctx);
        if let Some(view) = view {
            settings.view = view;
        }
        true
    }

    fn sidebar(&mut self, ui: &egui::Ui, side: Rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(side, 0.0, BAR);
        painter.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0, white(14)));
        write(painter, pos2(18.0, 28.0), TITLE, bold(16.0), 100.0, TEXT);
        let place = |top: f32| Rect::from_min_size(pos2(10.0, top), vec2(SIDE - 21.0, 34.0));
        let now = self.settings.as_ref().map(|s| s.section);
        let rows = [
            (Section::Accounts, 55.0, Icon::Person, VIOLET, "Accounts"),
            (Section::Confirmations, 91.0, Icon::Tick, BLUE, "Confirmations"),
            (Section::Switching, 127.0, Icon::Swap, ORANGE, "Switching"),
            (Section::General, 163.0, Icon::Sliders, GREY, "General"),
            (Section::Security, 199.0, Icon::Lock, LEAF, "Security"),
            (Section::About, side.bottom() - 44.0, Icon::Info, GREY, "About"),
        ];
        for (section, top, icon, colour, words) in rows {
            let rect = place(top);
            let answer = press(ui, rect, Id::unique(("section", section)), words);
            let on = motion::turn(&ctx, answer.id.with("on"), now == Some(section), motion::QUICK);
            glow(painter, rect, 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(painter, rect, 9.0, &answer);
            badge(painter, rect.left_center() + vec2(20.0, 0.0), icon, colour, 22.0);
            write(painter, rect.left_center() + vec2(41.0, 0.0), words, medium(14.0), 100.0, TEXT);
            if section == Section::About {
                notice::spot(painter, rect.right_center() - vec2(17.0, 0.0), motion::turn(&ctx, answer.id.with("spot"), self.updates.dot(), motion::QUICK));
            }
            let many = match section {
                Section::Accounts => self.contents.accounts.len(),
                Section::Confirmations => self.waiting.shown(),
                _ => 0,
            };
            if many > 0 {
                write_to(painter, rect.right_center() - vec2(10.0, 0.0), &many.to_string(), medium(12.5), 30.0, QUIET);
            }
            if answer.clicked()
                && let Some(settings) = &mut self.settings
            {
                settings.section = section;
                settings.view = View::Show(None);
                settings.turn(&ctx);
                self.list.start(&ctx);
                if section == Section::Confirmations {
                    self.open_waiting(None);
                }
            }
        }
    }

    // ------------------------------------------------------------ accounts

    fn accounts(&mut self, ui: &mut egui::Ui, room: Rect, there: f32) {
        let ctx = ui.ctx().clone();
        // Someone may have been taken away, or there may be nobody at all.
        let shown = match &self.settings.as_ref().expect("only drawn while they're open").view {
            View::Show(id) => {
                let id = id.clone().filter(|id| self.account(id).is_some());
                let first = || self.current().map(|a| a.id.clone()).or_else(|| self.sorted("").first().map(|i| self.contents.accounts[*i].id.clone()));
                let found = id.or_else(first);
                // Once it's known who's there it stays with them, whoever is first after that.
                if found.is_none() || self.looking.is_none() {
                    self.settings.as_mut().expect("as above").view = found.clone().map_or(View::Add, |id| View::Show(Some(id)));
                }
                found
            }
            _ => None,
        };
        // Going to someone else is as good as Enter.
        if self.settings.as_ref().and_then(|s| s.naming.as_ref()).is_some_and(|naming| Some(&naming.id) != shown.as_ref()) {
            self.keep_nickname();
        }
        if self.list.sorting {
            take_wheel(&ctx);
        }
        let column = room.with_max_x(room.left() + COLUMN);
        let main = room.with_min_x(column.right());
        ui.painter().vline(column.right() - 0.5, column.y_range(), Stroke::new(1.0, white(14)));
        let editing = match &self.settings.as_ref().expect("as above").view {
            View::Form(form) => form.id.clone(),
            View::Recovery(typed) => Some(typed.id.clone()),
            _ => None,
        };
        let marked = shown.clone().or(editing);
        let pressed = self.column(ui, column, marked.as_deref(), marked.is_none());

        let mut page = part(ui, main);
        page.multiply_opacity(there);
        // Taken out while it's drawn, as it needs the rest of the app beside it.
        let mut view = std::mem::replace(&mut self.settings.as_mut().expect("as above").view, View::Add);
        let next = match &mut view {
            View::Show(_) => shown.as_deref().and_then(|id| self.show_account(&mut page, main, id)),
            View::Add => self.show_adding(&page, main),
            View::Here(out) => self.show_here(&page, main, out),
            View::Form(form) => self.show_form(&mut page, main, form),
            View::Recovery(typed) => self.show_recovery(&page, main, typed),
        };
        self.sort_menu(ui, pos2(column.right() - 184.0, 52.0), room);
        let next = pressed.map(|id| id.map_or(View::Add, |id| View::Show(Some(id)))).or(next);
        // It may have been locked or closed from in there.
        let Some(settings) = self.settings.as_mut().filter(|_| self.lock.is_some()) else { return };
        match next {
            Some(next) => {
                let same = matches!((&next, &shown), (View::Show(Some(a)), Some(b)) if a == b);
                settings.view = next;
                if !same {
                    settings.turn(&ctx);
                }
            }
            None => settings.view = view,
        }
    }

    pub(super) fn add(&mut self) {
        if let Some(settings) = &mut self.settings {
            settings.view = View::Add;
        }
    }

    fn confirmations_page(&mut self, ui: &mut egui::Ui, room: Rect, there: f32) {
        use confirm_page::Way;
        let Some(way) = self.confirmations(ui, room, there) else { return };
        let id = self.waiting.who().to_owned();
        let next = match way {
            Way::Add => Some(View::Add),
            Way::Edit => self.account(&id).map(Form::of).map(View::Form),
            Way::File => return self.choose(chooser::Whose::Confirmations(id)),
        };
        if let (Some(next), Some(settings)) = (next, &mut self.settings) {
            settings.section = Section::Accounts;
            settings.view = next;
            settings.turn(&self.ctx);
        }
    }

    pub(super) fn edit(&mut self, id: &str) {
        let Some(form) = self.account(id).map(Form::of) else { return };
        if let Some(settings) = &mut self.settings {
            settings.view = View::Form(form);
        }
    }

    // ------------------------------------------------------------ general

    fn general(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "General");
        let mut y = room.top() + 45.0;
        write(ui.painter(), pos2(room.left() + 2.0, y + 8.0), "Sort by", bold(12.5), 200.0, QUIET);
        y += 23.0;
        let wide = (room.width() - 30.0) / 4.0;
        for (at, sort) in Sort::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(room.left() + at as f32 * (wide + 10.0), y), vec2(wide, 112.0));
            self.sort_tile(ui, rect, sort);
        }
        y += 112.0 + 16.0;

        let rows = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 4.0 * 46.0));
        card(ui.painter(), rows);
        let row = |top: f32, at: usize| Rect::from_min_size(pos2(room.left(), top + at as f32 * 46.0), vec2(room.width(), 46.0));
        if line(ui, row(y, 0), &Line { icon: Icon::Star, colour: PINK, words: "Favourites first", end: End::Switch(self.prefs.favourites_first), below: false }).clicked() {
            self.prefs.favourites_first ^= true;
            self.chosen();
        }
        self.shortcut_line(ui, row(y, 1));
        if line(ui, row(y, 2), &Line { icon: Icon::Sound, colour: ORANGE, words: "Sounds", end: End::Switch(self.prefs.sounds), below: true }).clicked() {
            self.prefs.sounds ^= true;
            self.keep_prefs();
            // What there is to hear, if it's on now.
            self.sound(Sound::Copy);
        }
        let there = motion::turn(&ctx, Id::unique("volume"), self.prefs.sounds, motion::QUICK);
        if self.prefs.sounds {
            let on = Volume::ALL.iter().position(|v| *v == self.prefs.volume).unwrap_or(1);
            if let Some(at) = segments(&fade(ui, there), row(y, 2).right_center() - vec2(59.0, 0.0), "volume", &["Quiet", "Normal", "Loud"], on) {
                self.prefs.volume = Volume::ALL[at];
                self.keep_prefs();
                self.sound(Sound::Copy);
            }
        }
        if line(ui, row(y, 3), &Line { icon: Icon::Windows, colour: BLUE, words: "Start with Windows", end: End::Switch(self.along), below: true }).clicked() {
            self.flip_along();
        }
        y = rows.bottom() + 10.0;
        let more = self.advanced(ui, &ctx, room, y, 2);
        if more > 0.0 {
            let part = &fade(ui, more);
            if line(part, row(y, 1), &Line { icon: Icon::Tick, colour: BLUE, words: "Count confirmations", end: End::Switch(self.prefs.count), below: true }).clicked() {
                self.prefs.count ^= true;
                self.chosen();
            }
            if line(part, row(y, 2), &Line { icon: Icon::Right, colour: VIOLET, words: "Animations", end: End::Switch(self.prefs.moving), below: true }).clicked() {
                self.prefs.moving ^= true;
                motion::settle(!self.prefs.moving);
                self.chosen();
            }
        }
    }

    /// The keys that open Swap from anywhere. Pressing it listens for others.
    fn shortcut_line(&mut self, ui: &egui::Ui, rect: Rect) {
        let ctx = ui.ctx();
        let listening = self.settings.as_ref().is_some_and(|s| s.listening);
        let set = self.prefs.shortcut;
        let words = set.map(|(held, key)| keys::says(held, key));
        let end = if listening || set.is_some() { End::Nothing } else { End::Value("Off") };
        let pressed = line(ui, rect, &Line { icon: Icon::Grid, colour: VIOLET, words: "Keyboard shortcut", end, below: true }).clicked();
        let right = rect.right_center() - vec2(13.0, 0.0);
        let mut listen = listening ^ pressed;
        if listening {
            let wide = layout(ui.painter(), "Press the keys", bold(12.5), 200.0, TEXT).size().x + 22.0;
            let pill = Rect::from_min_max(right - vec2(wide, 14.0), right + vec2(0.0, 14.0));
            ui.painter().rect(pill, round(8.0), BLUE.gamma_multiply(0.22), Stroke::new(1.0, BLUE), egui::StrokeKind::Inside);
            write_mid(ui.painter(), pill.center(), "Press the keys", bold(12.5), wide, TEXT);
            let heard = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        let held = if modifiers.ctrl { keys::CTRL } else { 0 } | if modifiers.alt { keys::ALT } else { 0 } | if modifiers.shift { keys::SHIFT } else { 0 };
                        keys::named(key.name()).map(|key| (held, key))
                    }
                    _ => None,
                })
            });
            match heard {
                Some((held, key)) if keys::allowed(held, key) => {
                    (self.prefs.shortcut, listen) = (Some((held, key)), false);
                    self.chosen();
                }
                Some(_) => self.say_bad("Use two of Ctrl, Alt and Shift with it"),
                None => {}
            }
        } else if let Some(words) = words {
            let middle = right - vec2(9.0, 0.0);
            write_to(ui.painter(), right - vec2(28.0, 0.0), &words, medium(13.5), 200.0, TEXT);
            if icon_button(ui, middle, 26.0, Icon::Cross, "No shortcut").clicked() {
                (self.prefs.shortcut, listen) = (None, false);
                self.chosen();
            }
        }
        if let Some(settings) = &mut self.settings {
            settings.listening = listen;
        }
        if listen != listening || self.prefs.shortcut != set {
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ switching

    fn switching(&mut self, ui: &egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Switching");
        let mut y = room.top() + 45.0;
        write(ui.painter(), pos2(room.left() + 2.0, y + 8.0), "After switching, open", bold(12.5), 200.0, QUIET);
        y += 23.0;
        let wide = (room.width() - 30.0) / 4.0;
        for (at, then) in Then::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(room.left() + at as f32 * (wide + 10.0), y), vec2(wide, 112.0));
            let (pressed, on) = tile(ui, rect, then.title(), self.prefs.then == then);
            then_drawing(ui.painter(), Rect::from_center_size(pos2(rect.center().x, rect.top() + 46.0), vec2(84.0, 54.0)), then, on);
            if pressed {
                self.prefs.then = then;
                // It can't show a page and stay out of sight.
                self.prefs.quiet &= then == Then::Nothing;
                self.chosen();
            }
        }
        y += 112.0 + 16.0;
        let row = |top: f32, at: usize| Rect::from_min_size(pos2(room.left(), top + at as f32 * 46.0), vec2(room.width(), 46.0));
        card(ui.painter(), row(y, 0).union(row(y, 2)));
        if line(ui, row(y, 0), &Line { icon: Icon::Offline, colour: GREY, words: "Appear offline", end: End::Switch(self.prefs.appear_offline), below: false }).clicked() {
            self.flip_offline();
        }
        if line(ui, row(y, 1), &Line { icon: Icon::Cross, colour: BLUE, words: "Close popup when done", end: End::Switch(self.prefs.close_after), below: true }).clicked() {
            self.prefs.close_after ^= true;
            self.chosen();
        }
        if line(ui, row(y, 2), &Line { icon: Icon::Info, colour: LEAF, words: "Notify when done", end: End::Switch(self.prefs.tell_after), below: true }).clicked() {
            self.prefs.tell_after ^= true;
            self.chosen();
        }
        y = row(y, 2).bottom() + 10.0;
        let more = self.advanced(ui, &ctx, room, y, 3);
        if more > 0.0 {
            let part = &fade(ui, more);
            if line(part, row(y, 1), &Line { icon: Icon::Key, colour: ORANGE, words: "Stay signed in on Steam", end: End::Switch(self.prefs.stay), below: true }).clicked() {
                self.prefs.stay ^= true;
                self.chosen();
            }
            if line(part, row(y, 2), &Line { icon: Icon::Down, colour: VIOLET, words: "Start Steam in the background", end: End::Switch(self.prefs.quiet), below: true }).clicked() {
                self.prefs.quiet ^= true;
                if self.prefs.quiet {
                    self.prefs.then = Then::Nothing;
                }
                self.chosen();
            }
            if line(part, row(y, 3), &Line { icon: Icon::Swap, colour: LEAF, words: "Middle-click to swap back", end: End::Switch(self.prefs.wheel), below: true }).clicked() {
                self.prefs.wheel ^= true;
                self.chosen();
            }
        }
    }

    /// The card with the switch for what's rarely needed, and room for that many lines under it. How far it's open.
    fn advanced(&mut self, ui: &egui::Ui, ctx: &egui::Context, room: Rect, y: f32, lines: usize) -> f32 {
        let Some(settings) = &mut self.settings else { return 0.0 };
        let open = motion::turn(ctx, Id::unique(("advanced", settings.section)), settings.advanced, motion::SMOOTH);
        card(ui.painter(), Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 46.0 * (1.0 + lines as f32 * open))));
        let rect = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 46.0));
        if line(ui, rect, &Line { icon: Icon::Sliders, colour: GREY, words: "Advanced options", end: End::Switch(settings.advanced), below: false }).clicked() {
            settings.advanced ^= true;
        }
        if settings.advanced { open } else { 0.0 }
    }

    /// An order, shown with those who'd be on top in it.
    fn sort_tile(&mut self, ui: &egui::Ui, rect: Rect, sort: Sort) {
        let (pressed, on) = tile(ui, rect, sort.title(), self.prefs.sort == sort);
        let painter = ui.painter();
        let order = order::sorted(&self.contents.accounts, |a| self.seen(a), sort, false, "");
        let people: Vec<Person> = order.iter().take(3).map(|i| self.person(&self.contents.accounts[*i])).collect();
        let stroke = white(61).lerp_to_gamma(Color32::from_rgb(0xB5, 0xAA, 0xFF), on);
        for at in 0..3 {
            let left = rect.center().x - if sort == Sort::Name { 30.0 } else { 39.0 };
            let middle = pos2(left + 7.0, rect.top() + 23.0 + at as f32 * 19.0);
            let tile = Rect::from_center_size(middle, Vec2::splat(14.0));
            if sort == Sort::Name {
                write_mid(painter, middle, ["A", "B", "C"][at], bold(11.5), 14.0, QUIET);
            } else if let Some(person) = people.get(at) {
                self.face(painter, tile, 4.0, person, 1.0);
            } else {
                painter.rect_filled(tile, round(4.0), look::PANEL.lerp_to_gamma([LEAF, BLUE, VIOLET][at], 0.6));
            }
            let long = if sort == Sort::Played { [54.0, 34.0, 17.0][at] } else { 36.0 };
            painter.rect_filled(Rect::from_min_size(pos2(left + 20.0, middle.y - 2.5), vec2(long, 5.0)), round(2.5), stroke);
            let end = pos2(left + 73.0, middle.y);
            match sort {
                Sort::Recent => {
                    painter.rect_filled(Rect::from_center_size(end, vec2(9.0, 4.0)), round(2.0), white([153, 85, 42][at]));
                }
                Sort::Mine => draw(painter, end, Icon::Lines, 11.0, 1.6, QUIET),
                _ => {}
            }
        }
        if pressed {
            self.sort_by(sort);
        }
    }

    // ------------------------------------------------------------ security

    fn security(&mut self, ui: &mut egui::Ui, room: Rect) {
        let ctx = ui.ctx().clone();
        title(ui, room, "Security");
        let mut y = room.top() + 45.0;
        let hero = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 92.0));
        coloured(ui.painter(), hero, 14.0, LEAF);
        let tile = Rect::from_min_size(hero.min + vec2(18.0, 20.0), Vec2::splat(52.0));
        ui.painter().rect_filled(tile, round(14.0), Color32::from_rgb(0x0F, 0x2D, 0x1A));
        draw(ui.painter(), tile.center(), Icon::Lock, 27.0, 1.5, Color32::from_rgb(0x7F, 0xE0, 0xA5));
        let left = pos2(tile.right() + 15.0, hero.center().y);
        write(ui.painter(), left - vec2(0.0, 10.5), "Encrypted", bold(17.0), 200.0, TEXT);
        write(ui.painter(), left + vec2(0.0, 11.5), "Only on this PC", medium(13.0), 200.0, white(176));
        let wide = button_width(ui, "Lock now", true);
        let rect = Rect::from_center_size(pos2(hero.right() - 18.0 - wide / 2.0, hero.center().y), vec2(wide, 34.0));
        if button(ui, rect, Id::unique("lock now"), "Lock now", Some(Icon::Lock), Kind::Main, true) {
            self.sound(Sound::Lock);
            self.lock_up();
            return;
        }
        y = hero.bottom() + 12.0;
        if self.settings.as_ref().is_some_and(|s| s.change.is_some()) {
            return self.change_password(ui, room, y);
        }

        let row = |top: f32, at: usize| Rect::from_min_size(pos2(room.left(), top + at as f32 * 46.0), vec2(room.width(), 46.0));
        card(ui.painter(), row(y, 0).union(row(y, 1)));
        let first = row(y, 0);
        let on = LOCKS.iter().position(|m| *m == self.prefs.lock_after).unwrap_or(2);
        if let Some(at) = choice_line(ui, first, Icon::Clock, ORANGE, "Lock after", &["1 min", "5 min", "15 min", "1 hour"], on) {
            self.prefs.lock_after = LOCKS[at];
            self.chosen();
            self.watch_time();
        }
        if line(ui, row(y, 1), &Line { icon: Icon::Key, colour: VIOLET, words: "Master password", end: End::More, below: true }).clicked()
            && let Some(settings) = &mut self.settings
        {
            settings.turn(&ctx);
            settings.change = Some(Change { fresh: true, ..Default::default() });
            return;
        }
        y = row(y, 1).bottom() + 10.0;
        let more = self.advanced(ui, &ctx, room, y, 5);
        if more > 0.0 {
            let part = &fade(ui, more);
            if line(part, row(y, 1), &Line { icon: Icon::Lock, colour: LEAF, words: "Lock when closed", end: End::Switch(self.prefs.shut), below: true }).clicked() {
                self.prefs.shut ^= true;
                self.chosen();
            }
            if line(part, row(y, 2), &Line { icon: Icon::Phone, colour: BLUE, words: "Hide codes until pointed at", end: End::Switch(self.prefs.covered), below: true }).clicked() {
                self.prefs.covered ^= true;
                self.chosen();
            }
            let on = CLEARS.iter().position(|s| *s == self.prefs.clear_after).unwrap_or(2);
            let rect = row(y, 3);
            part.painter().hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
            if let Some(at) = choice_line(part, rect, Icon::Clock, ORANGE, "Forget what’s copied after", &["10 s", "20 s", "30 s"], on) {
                self.prefs.clear_after = CLEARS[at];
                self.chosen();
            }
            if line(part, row(y, 4), &Line { icon: Icon::Offline, colour: PINK, words: "Hide from screenshots", end: End::Switch(self.prefs.hidden), below: true }).clicked() {
                if self.window.hide_from_capture(!self.prefs.hidden) {
                    self.prefs.hidden ^= true;
                    self.chosen();
                } else {
                    self.say_bad("Windows refused that");
                }
            }
            if line(part, row(y, 5), &Line { icon: Icon::Folder, colour: VIOLET, words: "Backups", end: End::More, below: true }).clicked() {
                careful::show_folder(&vault::backups(&self.folder));
            }
        }
    }

    fn change_password(&mut self, ui: &mut egui::Ui, room: Rect, y: f32) {
        let ctx = ui.ctx().clone();
        let Some(mut change) = self.settings.as_mut().and_then(|s| s.change.take()) else { return };
        let area = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 3.0 * 48.0));
        card(ui.painter(), area);
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let (mut left, mut go) = (None, false);
        let texts = [(&mut change.old, "Password now", Icon::Lock, GREY), (&mut change.new, "New password", Icon::Key, VIOLET), (&mut change.again, "Once more", Icon::Key, VIOLET)];
        for (at, (text, hint, icon, colour)) in texts.into_iter().enumerate() {
            let line = leave_line_end(&ctx, boxes()[at]);
            change.line |= line && at == 0;
            let rect = Rect::from_min_size(pos2(area.left(), area.top() + at as f32 * 48.0), vec2(area.width(), 48.0));
            let answer = text_line(ui, rect, boxes()[at], icon, colour, text, hint, true, at > 0, 0.0);
            if at == 0 && change.fresh {
                answer.request_focus();
            }
            if answer.changed() {
                change.problem = None;
            }
            if answer.lost_focus() && enter {
                (left, go) = (Some(at + 1), at == 2);
            }
        }
        // Not before all of them are drawn, or the next one would hear the same key.
        if let Some(at) = left {
            ctx.memory_mut(|m| m.request_focus(boxes()[at.min(2)]));
        }
        change.fresh = false;
        let long = change.new.chars().count();
        let hint = match change.problem {
            Some(problem) => Some((problem, WARM)),
            None if long > 0 && long < vault::SHORTEST => Some(("At least 8 characters", QUIET)),
            None if !change.again.is_empty() && !change.new.starts_with(&**change.again) => Some(("These aren’t the same", WARM)),
            None => None,
        };
        let foot = area.bottom() + 12.0;
        if let Some((words, ink)) = hint {
            write(ui.painter(), pos2(area.left() + 2.0, foot + 17.0), words, medium(13.0), 300.0, ink);
        }
        let ready = !change.old.is_empty() && long >= vault::SHORTEST && *change.new == *change.again;
        let (cancel, done) = two_buttons(ui, pos2(area.right(), foot), "Change", ready);
        let Some(settings) = &mut self.settings else { return };
        if cancel {
            settings.turn(&ctx);
            return;
        }
        if !(done || go && ready) {
            settings.change = Some(change);
            return;
        }
        let Some(old) = self.lock.take() else { return };
        if !old.fits(&change.old) && !(change.line && old.fits(&door::with_blank(&change.old))) {
            self.lock = Some(old);
            change.problem = Some("That isn’t the password now");
            ctx.memory_mut(|m| m.request_focus(boxes()[0]));
            settings.change = Some(change);
            self.sound(Sound::Wrong);
            return;
        }
        match Lock::new(&change.new) {
            Ok(new) => {
                self.lock = Some(new.replacing(&old));
                if self.change(|_| {}) {
                    self.say("Password changed. Older backups keep the old one");
                    self.sound(Sound::Open);
                } else {
                    // What's on disk still opens with the old one.
                    self.lock = Some(old);
                }
            }
            Err(why) => {
                self.lock = Some(old);
                self.say_bad(why);
            }
        }
        if let Some(settings) = &mut self.settings {
            settings.turn(&ctx);
        }
    }

    // ------------------------------------------------------------ about

    fn about(&mut self, ui: &egui::Ui, room: Rect) {
        let painter = ui.painter();
        let middle = pos2(room.center().x, room.top() + 118.0);
        mark(painter, middle, 88.0);
        write_mid(painter, middle + vec2(0.0, 72.0), TITLE, bold(22.0), 200.0, TEXT);
        write_mid(painter, middle + vec2(0.0, 96.0), &format!("Version {VERSION}"), medium(13.0), 200.0, QUIET);
        let all = &self.contents.accounts;
        let hours = all.iter().map(|a| self.seen(a).played).sum::<u64>() / 60;
        let tiles = [
            (Icon::Person, VIOLET, all.len().to_string(), if all.len() == 1 { "Account" } else { "Accounts" }),
            (Icon::Shield, LEAF, all.iter().filter(|a| !a.secret.is_empty()).count().to_string(), "With codes"),
            (Icon::Clock, ORANGE, order::hours(hours * 60).replace("0 min", "0 h"), "Played"),
        ];
        let top = middle.y + 130.0;
        let wide = 132.0;
        let left = room.center().x - (3.0 * wide + 20.0) / 2.0;
        let line_at = |under: f32, high: f32| Rect::from_min_size(pos2(left, top + under), vec2(3.0 * wide + 20.0, high));
        if notice::has_card(&self.updates) {
            notice::card(ui, line_at(0.0, 104.0), &self.updates, NAME);
        } else {
            for (at, (icon, colour, number, words)) in tiles.into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(left + at as f32 * (wide + 10.0), top), vec2(wide, 104.0));
                card(painter, rect);
                badge(painter, rect.min + vec2(27.0, 27.0), icon, colour, 26.0);
                write(painter, rect.min + vec2(14.0, 62.0), &number, bold(17.0), wide - 28.0, TEXT);
                write(painter, rect.min + vec2(14.0, 83.0), words, medium(12.5), wide - 28.0, QUIET);
            }
        }
        if notice::switch(ui, line_at(114.0, notice::SWITCH), &self.updates) {
            self.sound(Sound::Switch);
        }
        let rect = line_at(124.0 + notice::SWITCH, 46.0);
        card(painter, rect);
        if line(ui, rect, &Line { icon: Icon::Folder, colour: BLUE, words: "Files", end: End::More, below: false }).clicked() {
            careful::show_folder(&self.folder);
        }
    }
}

/// One of a few big choices, with room for a drawing above its name. Whether it was pressed, and how far it's the one that counts.
fn tile(ui: &egui::Ui, rect: Rect, words: &str, on: bool) -> (bool, f32) {
    let ctx = ui.ctx();
    let answer = press(ui, rect, Id::unique(("tile", words)), words);
    let on = motion::turn(ctx, answer.id.with("on"), on, motion::QUICK);
    let painter = ui.painter();
    painter.rect_filled(rect, round(14.0), CARD.lerp_to_gamma(Color32::from_rgb(0x2B, 0x27, 0x3D), on));
    glow(painter, rect, 14.0, 10, near(ctx, &answer) * (1.0 - on));
    painter.rect_stroke(rect, round(14.0), Stroke::new(1.5, VIOLET.gamma_multiply(on)), egui::StrokeKind::Inside);
    focused(painter, rect, 14.0, &answer);
    write_mid(painter, pos2(rect.center().x, rect.bottom() - 24.0), words, bold(13.0), rect.width(), TEXT);
    (answer.clicked(), on)
}

/// Steam's window with that page in it.
fn then_drawing(painter: &Painter, window: Rect, then: Then, on: f32) {
    let stroke = white(61).lerp_to_gamma(Color32::from_rgb(0xB5, 0xAA, 0xFF), on);
    let bar = |x: f32, y: f32, wide: f32, high: f32, radius: f32, ink: Color32| {
        painter.rect_filled(Rect::from_min_size(window.min + vec2(x, y), vec2(wide, high)), round(radius), ink);
    };
    painter.rect(window, round(8.0), Color32::from_black_alpha(70), Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
    match then {
        Then::Nothing => {
            for (at, wide) in [20.0, 14.0, 17.0].into_iter().enumerate() {
                bar(8.0 + [0.0, 25.0, 44.0][at], 8.0, wide, 4.0, 2.0, white(40));
            }
            bar(8.0, 18.0, 68.0, 28.0, 4.0, stroke.gamma_multiply(0.45));
        }
        Then::Library => {
            for at in 0..5 {
                bar(8.0, 9.0 + at as f32 * 8.0, 15.0, 4.0, 2.0, white(46));
            }
            for at in 0..6 {
                let ink = [BLUE, ORANGE, LEAF, PINK, VIOLET, BLUE][at];
                bar(29.0 + (at % 3) as f32 * 16.5, 8.0 + (at / 3) as f32 * 20.0, 13.5, 17.0, 3.0, look::PANEL.lerp_to_gamma(ink, 0.6));
            }
        }
        Then::Store => {
            bar(8.0, 8.0, 68.0, 22.0, 4.0, look::PANEL.lerp_to_gamma(BLUE, 0.6));
            for at in 0..3 {
                bar(8.0 + at as f32 * 23.5, 34.0, 21.0, 12.0, 3.0, look::PANEL.lerp_to_gamma([LEAF, ORANGE, PINK][at], 0.6));
            }
        }
        Then::Friends => {
            for at in 0..3 {
                let y = 12.0 + at as f32 * 15.0;
                painter.circle_filled(window.min + vec2(17.0, y), 5.0, look::PANEL.lerp_to_gamma([LEAF, BLUE, VIOLET][at], 0.7));
                bar(28.0, y - 2.5, [40.0, 30.0, 36.0][at], 5.0, 2.5, stroke);
            }
        }
    }
}

/// A line with a few words to choose from at its end.
fn choice_line(ui: &egui::Ui, rect: Rect, icon: Icon, colour: Color32, words: &str, options: &[&str], on: usize) -> Option<usize> {
    badge(ui.painter(), rect.left_center() + vec2(25.0, 0.0), icon, colour, 26.0);
    write(ui.painter(), rect.left_center() + vec2(50.0, 0.0), words, medium(14.0), 240.0, TEXT);
    segments(ui, rect.right_center() - vec2(13.0, 0.0), words, options, on)
}

/// The same place, showing through.
fn fade(ui: &egui::Ui, there: f32) -> egui::Ui {
    let mut part = part(ui, ui.clip_rect());
    part.multiply_opacity(there);
    part
}

/// Cancel, and the one that does it, ending at `corner`.
fn two_buttons(ui: &egui::Ui, corner: Pos2, words: &str, ready: bool) -> (bool, bool) {
    let wide = button_width(ui, words, false).max(62.0);
    let done = Rect::from_min_size(corner - vec2(wide, 0.0), vec2(wide, 34.0));
    let wide = button_width(ui, "Cancel", false);
    let cancel = Rect::from_min_size(done.min - vec2(wide + 8.0, 0.0), vec2(wide, 34.0));
    (button(ui, cancel, Id::unique("cancel"), "Cancel", None, Kind::Quiet, true), button(ui, done, Id::unique("done"), words, None, Kind::Main, ready))
}

/// A line of a card that's typed in. `end` is how much room is left for something at the right.
#[allow(clippy::too_many_arguments)]
fn text_line(ui: &mut egui::Ui, rect: Rect, id: Id, icon: Icon, colour: Color32, text: &mut String, hint: &str, secret: bool, below: bool, end: f32) -> egui::Response {
    if below {
        ui.painter().hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
    }
    let on = motion::turn(ui.ctx(), id.with("on"), ui.ctx().memory(|m| m.has_focus(id)), motion::QUICK);
    glow(ui.painter(), rect.shrink(4.0), 9.0, 12, on);
    badge(ui.painter(), rect.left_center() + vec2(26.0, 0.0), icon, colour, 26.0);
    typing(ui, Rect::from_min_max(rect.min + vec2(51.0, 0.0), rect.max - vec2(12.0 + end, 0.0)), id, text, hint, secret)
}
