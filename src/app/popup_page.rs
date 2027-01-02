//! The popup: who's signed in on a card of their colour, everyone else below it, and the menu behind a right-click.

use super::*;
use popup::pull::Limits;
use list::{between, part};

const CARD_HIGH: f32 = 80.0;
const STRIP: f32 = 44.0;
/// The line on the card that leads to the confirmations.
const MORE: f32 = 40.0;
const HEAD: f32 = 41.0;
const LINE: f32 = 48.0;
/// As many as are in view before the list scrolls.
const MANY: usize = 6;
const EMPTY: f32 = 210.0;
pub(super) const WIDEST: f32 = 480.0;
/// From this width on there's room for everyone's code beside when they last played.
const CODES: f32 = 400.0;

/// What the button on a card that says something's wrong does.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Anyway,
    Force,
    Again,
    Change,
}

impl App {
    /// There's nothing to lock while it is, or without a password.
    fn in_menu(&self) -> &'static [Choice] {
        if self.lock.is_some() { &[Choice::Lock, Choice::Settings, Choice::Quit] } else { &[Choice::Settings, Choice::Quit] }
    }

    /// Everyone but who's on the card, unless someone is being looked for.
    pub(super) fn others(&self, search: &str) -> Vec<usize> {
        let here = self.current().map(|a| a.id.clone());
        let mut all = self.sorted(search);
        if search.trim().is_empty() {
            all.retain(|i| Some(&self.contents.accounts[*i].id) != here.as_ref());
        }
        all
    }

    /// Whether the person is signing in in Steam's own window now. Only on Linux, where nothing else can.
    fn is_by_hand(&self) -> bool {
        popup::here(false, true) && self.run.as_ref().is_some_and(|run| run.stage == Stage::Phone)
    }

    fn card_high(&self) -> f32 {
        if self.is_by_hand() {
            CARD_HIGH + 47.0
        } else if self.run.is_some() {
            CARD_HIGH + 17.0
        } else if self.halt.is_some() {
            CARD_HIGH + 47.0
        } else {
            self.current().map_or(0.0, |a| if a.secret.is_empty() { CARD_HIGH } else { CARD_HIGH + STRIP + MORE })
        }
    }

    /// Whether what's there now goes by the size someone pulled the popup to.
    pub(super) fn is_pulled(&self) -> bool {
        self.page == Page::Main && self.settings.is_none() && self.lock.is_some() && !self.contents.accounts.is_empty()
    }

    /// What the popup can be pulled to, unless it's busy with something else.
    pub(super) fn limits(&self) -> Option<Limits> {
        if !self.is_pulled() || self.run.is_some() || self.halt.is_some() || self.list.searching || self.list.sorting {
            return None;
        }
        let (itself, most) = self.heights();
        Some(Limits { least: vec2(WIDTH, itself + 2.0 * MARGIN), most: vec2(WIDEST, most + 2.0 * MARGIN) })
    }

    /// How high it is by itself, and with everyone in view.
    fn heights(&self) -> (f32, f32) {
        let card = self.card_high();
        let (all, on_top) = (self.others(""), self.on_top(&self.others("")));
        match self.in_view(card) {
            0 => (card + 6.0 + LINE, card + 6.0 + LINE),
            many => (card + HEAD + list::down(many as f32, on_top.min(many) % many, LINE), card + HEAD + list::down(all.len() as f32, on_top, LINE)),
        }
    }

    /// How many rows there's room for.
    fn in_view(&self, card: f32) -> usize {
        let room = self.free as f32 / self.ctx.pixels_per_point() - 2.0 * MARGIN - HEAD - list::GAP - card;
        self.others("").len().min(MANY).min((room / LINE).max(2.0) as usize)
    }

    /// The popup's size, with the room for its shadow.
    pub(super) fn whole(&self) -> Vec2 {
        let inside = match self.page {
            Page::Menu => return menu::size(self.in_menu(), &self.updates) + Vec2::splat(2.0 * ROOM),
            Page::News => notice::PAGE - 2.0 * MARGIN,
            Page::Main if self.lock.is_none() => self.door.high() - 2.0 * MARGIN,
            Page::Main if self.contents.accounts.is_empty() => EMPTY,
            Page::Main if self.run.is_some() || self.halt.is_some() => self.card_high(),
            Page::Main => {
                let (itself, most) = self.heights();
                pull::high(itself + 2.0 * MARGIN, most + 2.0 * MARGIN) - 2.0 * MARGIN
            }
        };
        vec2(pull::wide(), inside + 2.0 * MARGIN) + Vec2::splat(2.0 * ROOM)
    }

    pub(super) fn main(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        let area = sheet.shrink(MARGIN);
        if self.contents.accounts.is_empty() {
            return self.nobody(ui, area);
        }
        let card = Rect::from_min_size(area.min, vec2(area.width(), self.card_high()));
        if let Some(run) = &self.run {
            let (id, stage) = (run.id.clone(), run.stage);
            return self.going(ui, card, &id, stage);
        }
        if let Some((id, halt)) = self.halt.clone() {
            return self.halted(ui, card, &id, &halt);
        }
        if let Some(person) = self.current().cloned().map(|a| self.person(&a)) {
            self.card(ui, card, &person);
        }
        if self.others("").is_empty() {
            self.add_row(ui, Rect::from_min_max(pos2(area.left(), area.bottom() - LINE), area.max));
        } else {
            self.rows(ui, Rect::from_min_max(pos2(area.left(), card.bottom()), area.max), sheet);
        }
    }

    /// Nothing's in it yet.
    fn nobody(&mut self, ui: &egui::Ui, area: Rect) {
        let painter = ui.painter();
        let middle = area.center_top() + vec2(0.0, 50.0);
        // Those who could be here.
        for (side, colour) in [(-1.0, ORANGE), (1.0, LEAF)] {
            let rect = Rect::from_center_size(middle + vec2(side * 40.0, 5.0), Vec2::splat(42.0));
            painter.rect_filled(rect, round(11.0), look::PANEL.lerp_to_gamma(colour, 0.42));
            draw(painter, rect.center() + vec2(side * 5.0, 0.0), Icon::Person, 22.0, 1.4, colour.lerp_to_gamma(Color32::WHITE, 0.5));
        }
        painter.rect_filled(Rect::from_center_size(middle, Vec2::splat(62.0)), round(17.0), look::PANEL);
        mark(painter, middle, 56.0);
        write_mid(painter, area.center_top() + vec2(0.0, 111.0), "No accounts yet", bold(16.0), area.width(), TEXT);
        write_mid(painter, area.center_top() + vec2(0.0, 133.0), "Switch Steam accounts in one click", medium(13.0), area.width(), QUIET);
        let rect = Rect::from_min_max(pos2(area.left() + 8.0, area.bottom() - 44.0), pos2(area.right() - 8.0, area.bottom() - 8.0));
        if button(ui, rect, Id::unique("first account"), "Add account", Some(Icon::Plus), Kind::Main, true) {
            self.open_settings(settings::Section::Accounts);
            self.add();
        }
    }

    fn add_row(&mut self, ui: &egui::Ui, row: Rect) {
        let answer = press(ui, row, Id::unique("add row"), "Add account");
        glow(ui.painter(), row, 10.0, 18, near(ui.ctx(), &answer));
        focused(ui.painter(), row, 10.0, &answer);
        let tile = Rect::from_center_size(row.left_center() + vec2(26.0, 0.0), Vec2::splat(35.0));
        dashed(ui.painter(), tile, 9.0, white(66));
        draw(ui.painter(), tile.center(), Icon::Plus, 17.0, 1.5, QUIET);
        write(ui.painter(), row.left_center() + vec2(55.0, 0.0), "Add account", bold(14.5), 200.0, TEXT);
        if answer.clicked() {
            self.open_settings(settings::Section::Accounts);
            self.add();
        }
    }

    /// The top of every card: the picture, the name and a line under it.
    fn top(&mut self, ui: &egui::Ui, card: Rect, person: &Person, under: &str, ink: Color32, dot: bool, end: f32) {
        let painter = ui.painter();
        coloured(painter, card, 11.0, person.colour);
        let face = Rect::from_min_size(card.min + vec2(13.0, 13.0), Vec2::splat(54.0));
        painter.add(egui::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(100) }.as_shape(face, round(14.0)));
        self.face(painter, face, 14.0, person, 1.0);
        let left = pos2(face.right() + 13.0, face.center().y);
        let wide = card.right() - 13.0 - end - left.x;
        let mut at = left + vec2(0.0, 12.0);
        if dot {
            let middle = at + vec2(3.5, 0.0);
            if let Some(gone) = motion::run(ui.ctx(), landed(), 0.7) {
                let far = motion::ease(gone / 0.7);
                painter.circle_filled(middle, 3.5 + 12.0 * far, GREEN.gamma_multiply(0.5 * (1.0 - far)));
            }
            painter.circle_filled(middle, 3.5, GREEN);
            at.x += 13.0;
        }
        let more = if self.halt.is_some() {
            write_on(painter, at, under, medium(13.0), wide, 2, ink)
        } else {
            write(painter, at, under, medium(13.0), wide - (at.x - left.x), ink);
            0.0
        };
        write(painter, left - vec2(0.0, 11.0 + more), &person.title, bold(17.0), wide, TEXT);
    }

    fn card(&mut self, ui: &egui::Ui, card: Rect, person: &Person) {
        let under = self.local.playing.clone().map(|(_, game)| if game.is_empty() { "In a game".into() } else { game }).or_else(|| person.login.clone()).unwrap_or_else(|| "Signed in".into());
        self.top(ui, card, person, &under, white(184), true, 0.0);
        let Some(code) = &person.code else { return };
        let (ctx, painter) = (ui.ctx(), ui.painter());
        let below = Rect::from_min_max(pos2(card.left() + 1.0, card.top() + CARD_HIGH), card.max - vec2(1.0, 1.0));
        let ends = egui::CornerRadius { nw: 0, ne: 0, sw: 10, se: 10 };
        painter.rect_filled(below, ends, Color32::from_black_alpha(46));
        let strip = below.with_max_y(below.top() + STRIP);
        let more = below.with_min_y(strip.bottom());
        let asked = self.more(ui, more, ends, &person.id);
        let corners = egui::CornerRadius::ZERO;
        let answer = press(ui, strip, Id::unique("code"), "Copy the code");
        let lit = near(ctx, &answer);
        painter.rect_filled(strip, corners, white((16.0 * lit) as u8));
        painter.hline(strip.x_range(), strip.top(), Stroke::new(1.0, white(18)));
        focused(painter, strip.shrink(2.0), 8.0, &answer);
        rolling(painter, Id::unique(("card code", &person.id)), strip.left_center() + vec2(13.0, 0.0), self.cover(code, lit), 19.0, 3.5, TEXT);
        let done = self.said_copied(ui, strip.right_center() - vec2(13.0, 0.0), &person.id);
        if done < 1.0 {
            let left = guard::left(self.now());
            let ink = if left <= 4 { RED } else { Color32::WHITE };
            let mut painter = painter.clone();
            painter.multiply_opacity(1.0 - done);
            ring(&painter, strip.right_center() - vec2(23.0, 0.0), 20.0, Id::unique("card ring"), left as f32, ink);
        }
        if answer.clicked() {
            self.copy(&person.id, code);
        }
        if asked {
            self.open_settings(settings::Section::Confirmations);
            self.open_waiting(Some(&person.id));
        }
    }

    /// A code, or dots unless it's pointed at, if that's what was asked for.
    pub(super) fn cover<'a>(&self, code: &'a str, near: f32) -> &'a str {
        if self.prefs.covered && near < 0.5 { "•••••" } else { code }
    }

    /// The line that leads to what Steam wants a yes for. Whether it was pressed.
    fn more(&self, ui: &egui::Ui, rect: Rect, corners: egui::CornerRadius, id: &str) -> bool {
        let (ctx, painter) = (ui.ctx(), ui.painter());
        let answer = press(ui, rect, Id::unique("confirmations"), "Confirmations");
        let lit = near(ctx, &answer);
        painter.rect_filled(rect, corners, white((16.0 * lit) as u8));
        painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, white(18)));
        focused(painter, rect.shrink(2.0), 8.0, &answer);
        write(painter, rect.left_center() + vec2(13.0, 0.0), "Confirmations", bold(13.5), 160.0, TEXT);
        draw(painter, rect.right_center() - vec2(20.0, 0.0), Icon::Right, 14.0, 1.7, white(184).lerp_to_gamma(TEXT, lit));
        let many = self.waiting.many(id).filter(|many| *many > 0);
        let come = motion::turn(ctx, Id::unique(("many", id)), many.is_some(), motion::SMOOTH);
        if let Some(many) = many {
            let words = layout(painter, &many.to_string(), bold(12.0), 40.0, Color32::WHITE);
            let wide = (words.size().x + 12.0).max(20.0);
            let pill = Rect::from_center_size(rect.right_center() - vec2(34.0 + wide / 2.0, 0.0), vec2(wide, 20.0));
            let mut painter = painter.clone();
            painter.multiply_opacity(come);
            painter.rect_filled(Rect::from_center_size(pill.center(), pill.size() * (0.6 + 0.4 * come)), round(10.0), VIOLET);
            write_mid(&painter, pill.center(), &many.to_string(), bold(12.0), 40.0, Color32::WHITE);
        }
        answer.clicked()
    }

    /// Says that it was copied, ending there. Gives back how much of that is showing.
    pub(super) fn said_copied(&self, ui: &egui::Ui, end: Pos2, what: &str) -> f32 {
        let at = motion::turn(ui.ctx(), Id::unique(("copied", what)), self.just_copied(what), motion::QUICK);
        if at > 0.0 {
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(at);
            let words = write_to(&painter, end, "Copied", bold(13.0), 80.0, TEXT);
            draw(&painter, pos2(words.left() - 13.0, end.y), Icon::Tick, 14.0 * (0.6 + 0.4 * at), 2.4, GREEN);
        }
        at
    }

    fn rows(&mut self, ui: &mut egui::Ui, area: Rect, sheet: Rect) {
        let ctx = ui.ctx().clone();
        let head = Rect::from_min_size(area.min + vec2(0.0, 3.0), vec2(area.width(), 38.0));
        let typed: String = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(text) = e { Some(text.as_str()) } else { None }).collect());
        if !self.list.searching && !typed.trim().is_empty() && ctx.memory(|m| m.focused().is_none()) {
            // The box takes what was typed itself.
            self.list.open_search(&ctx);
        }
        if self.list.searching {
            if ctx.memory(|m| m.focused().is_none()) {
                // Enter took it away, or a click beside the box.
                ctx.memory_mut(|m| m.request_focus(list::search_box()));
            }
            // Where the word and the magnifying glass were.
            self.search_field(ui, Rect::from_min_max(head.min + vec2(0.0, 2.0), head.max - vec2(0.0, 4.0)));
        } else {
            let sorting = motion::turn(&ctx, Id::unique("sorting"), self.list.sorting, motion::QUICK);
            let words = layout(ui.painter(), self.prefs.sort.title(), bold(13.0), 160.0, Color32::PLACEHOLDER);
            let rect = Rect::from_min_size(head.min + vec2(0.0, 5.0), vec2(words.size().x + 34.0, 28.0));
            let answer = press(ui, rect, Id::unique("sorter"), "Sort");
            let ink = QUIET.lerp_to_gamma(TEXT, near(&ctx, &answer).max(sorting));
            focused(ui.painter(), rect, 8.0, &answer);
            ui.painter().galley(pos2(rect.left() + 10.0, motion::near(&ctx, rect.center().y - words.size().y / 2.0)), words, ink);
            let tip = rect.right_center() - vec2(13.0, 0.0);
            paint::line(ui.painter(), &[tip + vec2(-3.0, -1.5), tip + vec2(0.0, 1.5)], false, 1.6, ink);
            paint::line(ui.painter(), &[tip + vec2(3.0, -1.5), tip + vec2(0.0, 1.5)], false, 1.6, ink);
            if answer.clicked() {
                self.list.sorting = true;
            }
            if icon_button(ui, head.right_center() - vec2(19.0, 0.0), 30.0, Icon::Search, "Search").clicked() {
                self.list.open_search(&ctx);
            }
        }

        if self.list.sorting {
            take_wheel(&ctx);
        }
        let list = Rect::from_min_max(pos2(area.left(), head.bottom()), area.max);
        let order = self.others(&self.list.search);
        let people: Vec<Person> = order.iter().map(|i| self.person(&self.contents.accounts[*i])).collect();
        let on_top = self.on_top(&order);
        let all = list::down(people.len() as f32, on_top, LINE);
        let seeking = self.list.searching;
        let (up, down, enter) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter)));
        // On a button it does what that says, and nothing else.
        let enter = enter && ctx.memory(|m| m.focused().is_none_or(|id| id == list::search_box()));
        let mut picked = 0;
        if seeking && !people.is_empty() {
            // A look-up may have changed the order, and Enter is for whoever was marked.
            let (id, was) = self.list.picked.take().unwrap_or_default();
            picked = people.iter().position(|person| person.id == id).unwrap_or(0);
            picked = (picked + usize::from(down)).saturating_sub(usize::from(up)).min(people.len() - 1);
            self.list.picked = Some((people[picked].id.clone(), picked));
            if picked != was {
                let top = list::down(picked as f32, on_top, LINE);
                // While the popup still grows a row can be higher than the list.
                self.list.scroll = self.list.scroll.max(top + LINE - list.height()).min(top);
            }
        }
        let scroll = roll(ui, Id::unique("popup scroll"), &mut self.list.scroll, list, all, LINE);
        if people.is_empty() {
            write_mid(ui.painter(), list.center() - vec2(0.0, 18.0), "No match", bold(14.5), list.width(), QUIET);
            let rect = Rect::from_center_size(list.center() + vec2(0.0, 16.0), vec2(110.0, 32.0));
            if button(ui, rect, Id::unique("everyone"), "Show all", None, Kind::Quiet, true) {
                self.list.close_search(&ctx);
            }
        }
        let now = self.local(self.now());
        let here = self.current().map(|a| a.id.clone());
        let mut go = None;
        let gliding = motion::run(&ctx, list::shuffled(), motion::SMOOTH + 0.05).is_some();
        let since = motion::run(&ctx, rows_in(), 0.4);
        if on_top > 0 {
            let row = Rect::from_min_size(pos2(list.left(), list.top() + list::down(on_top as f32, on_top, LINE) - scroll), vec2(list.width(), LINE));
            between(&part(ui, list).painter().clone(), row);
        }
        let roomy = ((pull::wide() - CODES) / 30.0).clamp(0.0, 1.0);
        for (at, person) in people.iter().enumerate() {
            let slid = Id::unique(("popup slot", &person.id));
            let slot = if gliding {
                motion::follow(&ctx, slid, at as f32, motion::SMOOTH)
            } else {
                motion::jump(&ctx, slid, at as f32);
                at as f32
            };
            // One just after the other when it opens.
            let there = since.map_or(1.0, |gone| motion::ease((gone - 0.02 * at.min(8) as f32) / motion::SMOOTH));
            let top = list.top() + list::down(slot, on_top, LINE) - scroll + motion::near(&ctx, 7.0 * (1.0 - there));
            let row = Rect::from_min_size(pos2(list.left(), top), vec2(list.width(), LINE));
            let mut inner = part(ui, list);
            inner.multiply_opacity(there);
            if !list.intersects(row.shrink(1.0)) {
                continue;
            }
            let answer = press(&inner, row, Id::unique(("row", &person.id)), &format!("Switch to {}", person.title));
            let end = row.right_center() - vec2(10.0, 0.0);
            // Only half a row can be pointed at when it's scrolled halfway.
            let over = !self.list.sorting && inner.rect_contains_pointer(row);
            let copier = Id::unique(("row code", &person.id));
            let lit = motion::turn(&ctx, answer.id.with("lit"), over || answer.has_focus() || ctx.memory(|m| m.has_focus(copier)) || seeking && at == picked, motion::QUICK);
            if gliding {
                // Names never show through each other.
                inner.painter().rect_filled(row, 0.0, look::PANEL);
            }
            glow(inner.painter(), row, 10.0, 18, lit);
            focused(inner.painter(), row, 10.0, &answer);
            let signed = here.as_ref() == Some(&person.id);
            self.who(inner.painter(), row, person, signed, if person.code.is_some() { 88.0 + 46.0 * roomy } else { 52.0 });
            let mut painter = inner.painter().clone();
            // In a wide popup it's always there, and who's pointed at only stands out.
            let code = person.code.as_ref().filter(|_| lit.max(roomy) > 0.0);
            let copied = self.said_copied(&inner, end, &person.id);
            painter.multiply_opacity(1.0 - copied);
            if code.is_none() || lit < 1.0 || roomy > 0.0 {
                let mut painter = painter.clone();
                // One is gone before the other comes.
                painter.multiply_opacity(if code.is_some() { (1.0 - 2.0 * lit).max(roomy) } else { 1.0 });
                if !signed {
                    write_to(&painter, end - vec2(if code.is_some() { 84.0 * roomy } else { 0.0 }, 0.0), &order::ago(person.time, now), medium(12.5), 44.0, FAINT);
                }
            }
            if let Some(code) = code {
                let zone = Rect::from_min_max(pos2(row.right() - 86.0, row.top() + 8.0), pos2(row.right() - 3.0, row.bottom() - 8.0));
                let answer = press(&inner, zone, copier, &format!("Copy the code of {}", person.title));
                painter.multiply_opacity((2.0 * lit - 1.0).max(0.72 * roomy));
                glow(&painter, zone, 8.0, 24, near(&ctx, &answer));
                let shown = self.cover(code, near(&ctx, &answer));
                let wide = spaced(&painter, shown, 13.5, 1.6, TEXT).size().x;
                rolling(&painter, Id::unique(("rolling code", &person.id)), pos2(end.x - wide, row.center().y), shown, 13.5, 1.6, TEXT);
                if answer.clicked() {
                    self.copy(&person.id, code);
                }
            }
            if answer.clicked() || seeking && enter && at == picked {
                go = Some(person.id.clone());
            }
        }
        scroll_bar(ui.painter(), list.with_max_x(sheet.right() - 1.0), all, scroll);
        self.sort_menu(ui, pos2(area.left() + 2.0, head.bottom() - 1.0), sheet);
        if let Some(id) = go.filter(|id| here.as_ref() != Some(id) && self.calm()) {
            self.switch_to(&id, false, false);
        }
    }

    /// Someone's on their way in.
    fn going(&mut self, ui: &egui::Ui, card: Rect, id: &str, stage: Stage) {
        let Some(person) = self.account(id).cloned().map(|a| self.person(&a)) else { return };
        self.top(ui, card, &person, stage_says(stage), white(184), false, 34.0);
        let middle = pos2(card.right() - 24.0, card.top() + CARD_HIGH / 2.0);
        let answer = press(ui, Rect::from_center_size(middle, Vec2::splat(32.0)), Id::unique("cancel"), "Cancel");
        let lit = near(ui.ctx(), &answer);
        glow(ui.painter(), answer.rect, 16.0, 30, lit);
        if lit < 0.5 {
            spinner(ui, middle, 20.0, Color32::WHITE);
        } else {
            draw(ui.painter(), middle, Icon::Cross, 15.0, 1.8, TEXT);
        }
        if answer.clicked() && self.calm() {
            self.cancel();
        }
        if self.is_by_hand() {
            self.to_copy(ui, card, id);
            return;
        }
        let done = match stage {
            Stage::Closing => 0,
            Stage::Opening => 1,
            Stage::Password => 2,
            Stage::Code | Stage::Phone => 3,
        };
        let wide = (card.width() - 26.0 - 15.0) / 4.0;
        for at in 0..4 {
            let part = Rect::from_min_size(pos2(card.left() + 13.0 + at as f32 * (wide + 5.0), card.top() + CARD_HIGH), vec2(wide, 4.0));
            let full = motion::turn(ui.ctx(), Id::unique(("step", at)), at < done, motion::SMOOTH);
            let half = motion::turn(ui.ctx(), Id::unique(("half step", at)), at <= done, motion::SMOOTH);
            ui.painter().rect_filled(part, round(2.0), white((34.0 + 78.0 * half + 143.0 * full) as u8));
        }
    }

    /// What Steam's window asks for, each copied with a click.
    fn to_copy(&mut self, ui: &egui::Ui, card: Rect, id: &str) {
        let Some(account) = self.account(id) else { return };
        let code = guard::code(&account.secret, self.now()).map(Secret::new).unwrap_or_default();
        let all = [("Name", Secret::new(account.login.clone())), ("Password", account.password.clone()), ("Code", code)];
        let all: Vec<_> = all.into_iter().filter(|(_, what)| !what.is_empty()).collect();
        let row = Rect::from_min_size(card.min + vec2(13.0, CARD_HIGH), vec2(card.width() - 26.0, 34.0));
        let wide = (row.width() - 8.0 * (all.len().max(1) - 1) as f32) / all.len().max(1) as f32;
        for (at, (name, what)) in all.iter().enumerate() {
            let rect = Rect::from_min_size(row.min + vec2(at as f32 * (wide + 8.0), 0.0), vec2(wide, row.height()));
            let answer = press(ui, rect, Id::unique(("to copy", *name)), &format!("Copy: {name}"));
            let lit = near(ui.ctx(), &answer);
            ui.painter().rect_filled(rect, round(9.0), white(38 + (14.0 * lit) as u8));
            focused(ui.painter(), rect, 9.0, &answer);
            let place = format!("by hand {name}");
            let alone = format!("Copy {}", name.to_lowercase());
            let words = if self.just_copied(&place) { "Copied" } else if all.len() == 1 { alone.as_str() } else { *name };
            write_mid(ui.painter(), rect.center(), words, bold(13.0), rect.width() - 12.0, TEXT);
            if answer.clicked() {
                self.copy(&place, what.show());
            }
        }
    }

    /// Something has to be decided first, or it went wrong.
    fn halted(&mut self, ui: &egui::Ui, card: Rect, id: &str, halt: &Halt) {
        let Some(person) = self.account(id).cloned().map(|a| self.person(&a)) else {
            self.halt = None;
            return;
        };
        let (says, ink, way) = told(halt);
        self.top(ui, card, &person, &says, ink, false, 0.0);
        let row = Rect::from_min_size(card.min + vec2(13.0, CARD_HIGH), vec2(card.width() - 26.0, 34.0));
        let half = (row.width() - 8.0) / 2.0;
        let back = if way.is_some() { row.with_min_x(row.right() - half) } else { row };
        if let Some(way) = way
            && flat(ui, row.with_max_x(row.left() + half), way_says(way), 38)
            && self.calm()
        {
            self.take(id, way);
        }
        if flat(ui, back, "Go back", 20) && self.calm() {
            self.halt = None;
            self.turn();
        }
    }

    fn take(&mut self, id: &str, way: Way) {
        match way {
            Way::Anyway => self.switch_to(id, true, false),
            Way::Force => self.switch_to(id, true, true),
            Way::Again => self.switch_to(id, false, false),
            Way::Change => self.open_edit(id),
        }
    }

    /// The same on the account's own page: what to say, what the button says, and doing it.
    pub(super) fn halt_says(halt: &Halt) -> (String, Color32, Option<&'static str>) {
        let (says, ink, way) = told(halt);
        (says, ink, way.map(way_says))
    }

    /// Whether it leads to where their password is changed.
    pub(super) fn go_on(&mut self, id: &str, halt: &Halt) -> bool {
        match told(halt).2 {
            Some(Way::Change) => {
                self.halt = None;
                return true;
            }
            Some(way) => self.take(id, way),
            None => self.switch_to(id, false, false),
        }
        false
    }

    pub(super) fn menu(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        match menu::draw(ui, sheet, self.in_menu(), &self.updates) {
            None => {}
            Some(menu::Pressed::Update) => {
                self.page = Page::News;
                platform::left_menu();
            }
            Some(menu::Pressed::Of(Choice::Quit)) => self.quit(),
            Some(menu::Pressed::Of(Choice::Lock)) => {
                self.sound(Sound::Lock);
                self.lock_up();
                self.close();
            }
            Some(menu::Pressed::Of(_)) => self.open_settings(settings::Section::Accounts),
        }
    }

    pub(super) fn flip_offline(&mut self) {
        self.prefs.appear_offline = !self.prefs.appear_offline;
        self.chosen();
    }

    pub(super) fn flip_along(&mut self) {
        #[cfg(test)]
        if monkey_tests::STAYS.load(Ordering::Relaxed) {
            return;
        }
        if cfg!(feature = "film") {
            self.along = !self.along;
            self.sound(Sound::Switch);
            return;
        }
        if let Err(why) = platform::set_starts_with_windows(!self.along) {
            self.say_bad(if popup::store::from_store() { &why } else { popup::here("Windows refused that", "That couldn’t be changed") });
        } else {
            self.sound(Sound::Switch);
        }
        self.along = platform::starts_with_windows();
    }

    pub(super) fn quit(&mut self) {
        #[cfg(test)]
        if monkey_tests::STAYS.load(Ordering::Relaxed) {
            return;
        }
        self.keep_nickname();
        careful::forget_copied();
        self.window.hide();
        self.keep_place();
        platform::leave()
    }
}

fn told(halt: &Halt) -> (String, Color32, Option<Way>) {
    match halt {
        Halt::Playing(game) if game.is_empty() => ("Closes your game".into(), AMBER, Some(Way::Anyway)),
        Halt::Playing(game) => (format!("Closes {game}"), AMBER, Some(Way::Anyway)),
        Halt::Failed(fail) => {
            let way = match fail {
                Fail::WrongPassword | Fail::NeedsPassword | Fail::WrongCode => Some(Way::Change),
                Fail::WontClose => Some(Way::Force),
                Fail::NoSteam => None,
                _ => Some(Way::Again),
            };
            (says(fail), WARM, way)
        }
    }
}

fn way_says(way: Way) -> &'static str {
    match way {
        Way::Anyway => "Switch",
        Way::Force => "Force close",
        Way::Again => "Try again",
        Way::Change => "Change it",
    }
}

/// A button on a coloured card.
fn flat(ui: &egui::Ui, rect: Rect, words: &str, strong: u8) -> bool {
    let answer = press(ui, rect, Id::unique(("flat", words)), words);
    let lit = near(ui.ctx(), &answer);
    ui.painter().rect_filled(rect, round(9.0), white(strong + (14.0 * lit) as u8));
    focused(ui.painter(), rect, 9.0, &answer);
    write_mid(ui.painter(), rect.center(), words, bold(13.5), rect.width() - 12.0, TEXT);
    answer.clicked()
}
