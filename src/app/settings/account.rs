//! Everything about one account: the picture of their favourite game on top, their code, their games and what's kept.

use super::*;
use recovery::{KEPT, RISK, Risk};

const BANNER: f32 = 124.0;
/// How high the buttons for what can be done with someone are.
const DOES: f32 = 36.0;
/// As long as a nickname gets.
const LONGEST: usize = 32;

pub(super) fn nickname_box() -> Id {
    Id::unique("nickname")
}

/// "100 200 300", from the end, the way Steam writes it.
fn grouped(number: u32) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

/// Steam's own logo.
pub(super) fn steam_logo(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("steam logo");
    if let Some(made) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return made;
    }
    let picture = image::load_from_memory(include_bytes!("../../../assets/steam.webp")).map(image::DynamicImage::into_rgba8).unwrap_or_default();
    let dots = egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw());
    let made = ctx.load_texture("steam logo", dots, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// The green strip with a code. Whether it was pressed.
pub(super) fn code_strip(ui: &egui::Ui, rect: Rect, code: &str, left: u64, copied: f32, end: f32, covered: bool) -> bool {
    let answer = press(ui, rect, Id::unique("code strip"), "Copy the code");
    next_second(ui.ctx());
    let painter = ui.painter();
    let lit = near(ui.ctx(), &answer);
    painter.rect(rect, round(12.0), GREEN.gamma_multiply(0.11 + 0.05 * lit), Stroke::new(1.0, GREEN.gamma_multiply(0.24 + 0.16 * lit)), egui::StrokeKind::Inside);
    focused(painter, rect, 12.0, &answer);
    let colour = time_colour(left);
    ring(painter, rect.left_center() + vec2(24.0, 0.0), 20.0, Id::unique("strip ring"), left as f32, colour);
    let ink = Color32::from_rgb(0xDD, 0xF7, 0xE7);
    rolling(painter, answer.id.with("code"), rect.left_center() + vec2(46.0, 0.0), if covered && lit < 0.5 { "•••••" } else { code }, 19.0, 4.0, ink);
    let mut painter = painter.clone();
    painter.multiply_opacity(1.0 - copied);
    let ink = if left > 8 { Color32::from_rgb(0x8F, 0xD6, 0xAC) } else { colour };
    write_to(&painter, rect.right_center() - vec2(14.0 + end, 0.0), &format!("{left} s"), medium(12.5), 60.0, ink);
    answer.clicked()
}

impl App {
    /// A game's wide picture, as big as it's shown. The whole one is only kept for as long as whoever plays it is.
    fn banner(&mut self, ctx: &egui::Context, app: u32, name: &str, wide: f32) -> Option<TextureHandle> {
        let name = format!("{name} {app}");
        let across = (wide * ctx.pixels_per_point()).round().max(1.0) as u32;
        if let Some((_, made)) = self.faces.get(&(name.clone(), across)) {
            return Some(made.clone());
        }
        let source = self.source.as_ref()?;
        let picture = self.settings.as_mut()?.banners.entry(app).or_insert_with(|| local::banner(source, app).map(Arc::new)).clone()?;
        Some(self.texture(ctx, &name, &picture, wide))
    }

    /// Where to go next, if anything here leads somewhere.
    pub(super) fn show_account(&mut self, ui: &mut egui::Ui, area: Rect, id: &str) -> Option<View> {
        let ctx = ui.ctx().clone();
        let account = self.account(id)?.clone();
        let person = self.person(&account);
        let fact = self.local.facts.get(id).cloned().unwrap_or_default();
        let number = account.steam.or(fact.steam);
        let here = self.current().is_some_and(|a| a.id == id);
        if let Some(settings) = self.settings.as_mut().filter(|settings| settings.whose != id) {
            settings.whose = id.into();
            // That there's none is worth remembering.
            settings.banners.retain(|_, picture| picture.is_none());
        }
        let games: Vec<_> = fact.games.iter().filter(|g| g.minutes > 0).take(3).cloned().collect();
        let (sure, scrolled) = self.settings.as_ref().map(|s| (s.sure, s.scroll))?;
        // Without a key there's nothing to say yes with.
        let approves = person.code.is_some();
        let lines = 4 + usize::from(approves);
        let risk = Risk::of(&account);
        let asks = motion::turn(&ctx, Id::unique("asks"), sure, motion::SMOOTH);
        let warned = motion::turn(&ctx, Id::unique("risk"), sure && risk.is_some(), motion::SMOOTH);
        // What can be done about them is three buttons, or one question.
        let last = DOES + (panes::ROW + 10.0 - DOES + RISK * warned) * asks;
        let high = BANNER + 18.0 + 56.0 + if games.is_empty() { 0.0 } else { 112.0 } + lines as f32 * panes::ROW + 10.0 + panes::GAP + last + 12.0;
        let mut scroll = scrolled;
        let at = roll(ui, rolled(), &mut scroll, area, high, 60.0);
        let mut next = None;
        let top = area.top() - at;
        let (left, wide) = (area.left() + EDGE, area.width() - 2.0 * EDGE);

        if self.header(ui, Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), BANNER)), &person, games.first().map(|g| g.app), here, number) {
            next = Some(View::Form(Form::of(&account)));
        }

        let mut y = top + BANNER + 18.0;
        // This too makes room for the cross when it gets up there.
        let strip = Rect::from_min_size(pos2(left, y), vec2(wide - 34.0 * motion::ease((48.0 - (y - area.top())) / 24.0), 46.0));
        match &person.code {
            Some(code) => {
                let (strip, tile) = (strip.with_max_x(strip.right() - KEPT - 8.0), strip.with_min_x(strip.right() - KEPT));
                if self.recovery_tile(ui, tile, &account) {
                    next = Some(View::Recovery(recovery::Typed::of(id)));
                }
                let copied = self.said_copied(ui, strip.right_center() - vec2(14.0, 0.0), id);
                if code_strip(ui, strip, code, guard::left(self.now()), copied, 0.0, self.prefs.covered) {
                    self.copy(id, code);
                }
            }
            None => {
                card(ui.painter(), strip);
                if line(ui, strip, &Line { icon: Icon::Phone, words: "Codes on your phone", end: End::More, below: false }).clicked() {
                    next = Some(View::Form(Form::of(&account)));
                }
            }
        }
        y += 56.0;

        if !games.is_empty() {
            let each = (wide - 8.0 * (games.len() - 1) as f32) / games.len() as f32;
            for (at, game) in games.iter().enumerate() {
                let rect = Rect::from_min_size(pos2(left + at as f32 * (each + 8.0), y), vec2(each, 102.0));
                self.game(ui.painter(), rect, game);
            }
            y += 112.0;
        }

        let mut panes = Panes::new(ui, Rect::from_min_size(pos2(left, y), vec2(wide, area.height())), y);
        // Someone else's page may be opened right after.
        let theirs = |what: &str| format!("{what} {id}");
        let said = |app: &Self, what: &str, value: &str| if app.just_copied(&theirs(what)) { "Copied".to_owned() } else { value.to_owned() };
        let mut waiting = false;
        panes.whole("", |rows| {
            // There's something, and it isn't shown.
            let hidden = panes::End::Own("", 60.0);
            if approves {
                let many = self.waiting.many(id).filter(|many| *many > 0).map(|many| many.to_string()).unwrap_or_default();
                waiting = rows.more(Icon::Tick, "Confirmations", &many);
            }
            let value = said(self, "username", &account.login);
            if rows.line(Icon::Person, "Username", None, panes::End::Says(&value)).0.clicked() {
                self.copy(&theirs("username"), &account.login);
            }
            let none = account.password.is_empty();
            let (answer, rect) = rows.line(Icon::Key, "Password", None, if none { panes::End::Says("Add") } else { hidden });
            if !none {
                stars(ui.painter(), rect.right_center() - vec2(13.0, 0.0), QUIET.lerp_to_gamma(TEXT, near(&ctx, &answer)));
            }
            if answer.clicked() {
                next = Some(View::Form(Form::of(&account)));
            }
            let code = number.and_then(steam::short);
            let value = said(self, "friend code", &code.map_or("Not known yet".into(), grouped));
            if rows.line(Icon::Friends, "Friend code", None, panes::End::Says(&value)).0.clicked()
                && let Some(code) = code
            {
                self.copy(&theirs("friend code"), &code.to_string());
            }
            if rows.line(Icon::Star, "Favourite", None, panes::End::Switch(account.favourite)).0.clicked() {
                self.change(|contents| contents.accounts.iter_mut().filter(|a| a.id == id).for_each(|a| a.favourite ^= true));
                motion::begin(&ctx, list::shuffled());
                self.sound(Sound::Switch);
            }
        });
        y = panes.bottom() + panes::GAP;
        if waiting {
            if let Some(settings) = &mut self.settings {
                settings.section = Section::Confirmations;
                settings.turn(&ctx);
            }
            self.open_waiting(Some(id));
            return None;
        }

        let mut ask = sure;
        if !sure {
            let place = panes::across(Rect::from_min_size(pos2(left, y), vec2(wide, DOES)), 3);
            for (at, (icon, words)) in [(Icon::Pen, "Edit"), (Icon::Shield, "Recovery"), (Icon::Cross, "Remove")].into_iter().enumerate() {
                let rect = place(at);
                let answer = press(ui, rect, Id::unique(("does", words)), words);
                let painter = ui.painter();
                card(painter, rect);
                glow(painter, rect, 14.0, 14, near(&ctx, &answer));
                focused(painter, rect, 14.0, &answer);
                let galley = layout(painter, words, medium(13.5), rect.width() - 40.0, TEXT);
                let start = rect.center().x - (galley.size().x + 24.0) / 2.0;
                sign(painter, pos2(start + 8.0, rect.center().y), icon, 17.0, ICON);
                painter.galley(pos2(motion::near(&ctx, start + 24.0), motion::near(&ctx, rect.center().y - galley.size().y / 2.0)), galley, TEXT);
                if !answer.clicked() {
                    continue;
                }
                match at {
                    0 => next = Some(View::Form(Form::of(&account))),
                    1 => next = Some(View::Recovery(recovery::Typed::of(id))),
                    _ => {
                        ask = true;
                        self.turn();
                    }
                }
            }
        } else {
            let whole = Rect::from_min_size(pos2(left, y), vec2(wide, last));
            card(ui.painter(), whole);
            let part = &fade(ui, asks);
            if let Some(risk) = risk.filter(|_| warned > 0.0) {
                let note = Rect::from_min_size(whole.min, vec2(wide, RISK));
                // What doesn't fit yet is cut off, so it's never over the lines around it.
                let mut open = list::part(part, note.with_max_y(note.top() + RISK * warned));
                open.multiply_opacity(warned);
                if self.risk(&open, note, id, &risk) {
                    next = Some(View::Recovery(recovery::Typed::of(id)));
                }
            }
            let last = Rect::from_min_size(pos2(left, y + RISK * warned), vec2(wide, panes::ROW + 10.0));
            if warned > 0.0 {
                part.painter().hline(last.left() + 14.0..=last.right(), last.top(), Stroke::new(1.0, white(11)));
            }
            sign(part.painter(), last.left_center() + vec2(panes::IN + 9.0, 0.0), Icon::Cross, 18.0, RED);
            let remove = Rect::from_min_size(pos2(last.right() - 10.0 - 86.0, last.center().y - 15.0), vec2(86.0, 30.0));
            let keep = Rect::from_min_size(pos2(remove.left() - 6.0 - 68.0, last.center().y - 15.0), vec2(68.0, 30.0));
            let (words, room) = (last.left_center() + vec2(panes::WORDS, 0.0), keep.left() - last.left() - 49.0);
            write(part.painter(), words - vec2(0.0, 9.0), &format!("Remove {}?", person.title), medium(14.0), room, TEXT);
            // Someone could think that the account itself goes.
            write(part.painter(), words + vec2(0.0, 9.0), "Your Steam account stays", medium(12.0), room, QUIET);
            if button(part, keep, Id::unique("keep"), "Keep", None, Kind::Quiet, true) {
                ask = false;
            }
            if button(part, remove, Id::unique("remove"), "Remove", None, Kind::Danger, true) && self.calm() {
                ask = false;
                if self.change(|contents| contents.accounts.retain(|a| a.id != id)) {
                    // An answer that's still on its way for them would keep it from locking for good.
                    self.waiting.forget_one(id);
                    if self.run.as_ref().is_some_and(|run| run.id == id) {
                        self.cancel();
                    }
                    self.sound(Sound::Gone);
                    motion::begin(&ctx, list::shuffled());
                    self.say(format!("{} removed", person.title));
                    next = Some(View::Show(None));
                }
            }
        }
        scroll_bar(ui.painter(), area, high, at);
        // The press that leads there may have ended a nickname too, and that's part of them by now.
        if let (Some(View::Form(form)), Some(account)) = (&mut next, self.account(id)) {
            *form = Form::of(account);
        }
        let settings = self.settings.as_mut()?;
        settings.scroll = scroll;
        settings.sure = ask;
        if ask && !sure || sure && (asks < 1.0 || warned > 0.0 && warned < 1.0) {
            // So that what opens is seen.
            settings.scroll = f32::INFINITY;
        }
        next
    }

    /// What was typed is what they're called from now on. Nothing at all is what Steam calls them.
    pub(in crate::app) fn keep_nickname(&mut self) {
        let Some(naming) = self.settings.as_mut().and_then(|settings| settings.naming.take()) else { return };
        forget_typing(&self.ctx, nickname_box());
        let name = naming.text.trim();
        if self.account(&naming.id).is_some_and(|account| account.name != name) {
            self.change(|contents| contents.accounts.iter_mut().filter(|a| a.id == naming.id).for_each(|a| a.name = name.into()));
        }
    }

    fn start_naming(&mut self, id: &str) {
        let text = self.account(id).map(|account| account.name.clone()).unwrap_or_default();
        if let Some(settings) = &mut self.settings {
            settings.naming = Some(Naming { id: id.into(), text, fresh: true });
        }
    }

    /// Their name with a pen beside it, or the box it's typed in.
    fn name(&mut self, ui: &mut egui::Ui, at: Pos2, person: &Person, wide: f32) {
        let ctx = ui.ctx().clone();
        let Some(naming) = self.settings.as_mut().and_then(|settings| settings.naming.as_mut()) else {
            let painter = ui.painter().clone();
            // The pen gives way sooner than the end of a name.
            let whole = layout(&painter, &person.title, bold(20.0), f32::INFINITY, TEXT).size().x;
            let penned = !(wide - 30.0..=wide).contains(&whole);
            let words = write(&painter, at, &person.title, bold(20.0), if penned { wide - 30.0 } else { wide }, TEXT);
            let pen = pos2(words.right() + 17.0, at.y);
            let answer = press(ui, if penned { words.union(Rect::from_center_size(pen, Vec2::splat(26.0))) } else { words }, Id::unique("name"), "Nickname");
            let lit = near(&ctx, &answer);
            if penned {
                painter.circle_filled(pen, 13.0, white((26.0 * lit) as u8));
                draw(&painter, pen, Icon::Pen, 14.0, 1.5, white(150).lerp_to_gamma(TEXT, lit));
            }
            focused(&painter, answer.rect.expand(3.0), 8.0, &answer);
            if answer.clicked() {
                self.start_naming(&person.id);
            }
            return;
        };
        let rect = Rect::from_min_size(at - vec2(9.0, 14.0), vec2(wide.min(260.0) + 9.0, 28.0));
        ui.painter().rect(rect, round(9.0), Color32::from_black_alpha(120), Stroke::new(1.0, white(40)), egui::StrokeKind::Inside);
        if std::mem::take(&mut naming.fresh) {
            // All of it, so that typing starts over.
            let mut state = egui::text_edit::TextEditState::default();
            let all = egui::text::CCursor::new(naming.text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), all)));
            state.store(&ctx, nickname_box());
            ctx.memory_mut(|m| m.request_focus(nickname_box()));
        }
        let hint = egui::RichText::new("Nickname").font(bold(17.0)).color(white(110));
        let edit = egui::TextEdit::singleline(&mut naming.text).id(nickname_box()).frame(egui::Frame::NONE).font(bold(17.0)).hint_text(hint).align(egui::Align2::LEFT_CENTER).char_limit(LONGEST);
        let answer = ui.put(rect.shrink2(vec2(9.0, 0.0)), edit);
        // Escape leaves it as it was.
        if answer.lost_focus() && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.keep_nickname();
        }
    }

    /// Whether to go to where the password is changed.
    fn header(&mut self, ui: &mut egui::Ui, rect: Rect, person: &Person, app: Option<u32>, here: bool, number: Option<u64>) -> bool {
        let (ctx, painter) = (ui.ctx().clone(), ui.painter().clone());
        match app.and_then(|app| self.banner(&ctx, app, "banner", rect.width())) {
            Some(texture) => cover_top(&painter, rect, &texture),
            None => {
                let texture = tint(&ctx, person.colour);
                cover(&painter, rect, egui::CornerRadius::ZERO, &texture, Color32::WHITE);
            }
        }
        // It runs out into the page.
        let mut shade = egui::Mesh::default();
        for (n, (part, dark)) in [(0.0, 0.19), (0.55, 0.62), (1.0, 1.0)].into_iter().enumerate() {
            let y = rect.top() + rect.height() * part;
            for x in [rect.left(), rect.right()] {
                shade.colored_vertex(pos2(x, y), look::PANEL.gamma_multiply(dark));
            }
            if n > 0 {
                let i = 2 * n as u32;
                shade.add_triangle(i - 2, i - 1, i);
                shade.add_triangle(i - 1, i, i + 1);
            }
        }
        painter.add(shade);

        let middle = rect.bottom() - 27.0;
        let face = Rect::from_center_size(pos2(rect.left() + EDGE + 31.0, middle), Vec2::splat(62.0));
        painter.rect_filled(face.expand(3.0), round(19.0), look::PANEL);
        self.face(&painter, face, 16.0, person, 1.0);

        // What can be done, from the right.
        let going = self.run.as_ref().map(|run| (run.id == person.id, run.stage));
        let halt = self.halt.as_ref().filter(|(id, _)| *id == person.id).map(|(_, halt)| halt.clone());
        // Scrolled up, it makes room for the cross in the corner.
        let mut right = rect.right() - EDGE - 32.0 * motion::ease((-rect.top() - 22.0) / 26.0);
        let mut change = false;
        let words = match (&halt, going) {
            (_, Some((true, _))) => Some("Cancel"),
            // If there's nothing to do about it here, it may have been done elsewhere by now.
            (Some(halt), None) => Self::halt_says(halt).2.or(Some("Switch")),
            _ if here => None,
            _ => Some("Switch"),
        };
        if let Some(words) = words {
            let switch = words == "Switch";
            let wide = button_width(ui, words, switch);
            let button_rect = Rect::from_min_size(pos2(right - wide, middle - 17.0), vec2(wide, 34.0));
            let can = !matches!(going, Some((false, _)));
            let kind = if words == "Cancel" { Kind::Quiet } else { Kind::Main };
            if button(ui, button_rect, Id::unique("switch"), words, switch.then_some(Icon::Swap), kind, can) && self.calm() {
                match (&halt, going) {
                    (_, Some(_)) => self.cancel(),
                    (Some(halt), None) => change = self.go_on(&person.id, halt),
                    _ => self.switch_to(&person.id, false, false),
                }
            }
            right = button_rect.left() - 12.0;
        }
        if let Some(number) = number {
            let circle = Rect::from_min_size(pos2(right - 34.0, middle - 17.0), Vec2::splat(34.0));
            let answer = press(ui, circle, Id::unique("profile"), "Steam profile");
            let lit = near(&ctx, &answer);
            painter.circle(circle.center(), 17.0, Color32::from_black_alpha(102).lerp_to_gamma(white(50), lit * 0.6), Stroke::new(1.0, white(31)));
            focused(&painter, circle, 17.0, &answer);
            cover(&painter, Rect::from_center_size(circle.center(), Vec2::splat(20.0)), round(10.0), &account::steam_logo(&ctx), Color32::WHITE);
            let stays = cfg!(test);
            if answer.clicked() && !stays {
                platform::open_page(&format!("https://steamcommunity.com/profiles/{number}"));
            }
            right = circle.left() - 12.0;
        }

        let left = pos2(face.right() + 14.0, middle);
        let wide = right - left.x;
        let (under, ink) = match (&halt, going) {
            (_, Some((true, stage))) => (stage_says(stage).to_owned(), TEXT),
            (Some(halt), None) => {
                let (says, ink, _) = Self::halt_says(halt);
                (says, ink)
            }
            _ if here => ("Signed in".into(), white(176)),
            _ => (order::when(person.time, self.local(self.now())), white(176)),
        };
        let mut at = left + vec2(0.0, 13.0);
        if here && going.is_none() && halt.is_none() {
            painter.circle_filled(at + vec2(3.5, 0.0), 3.5, GREEN);
            at.x += 13.0;
        }
        let under = match &person.steam {
            Some(steam) if going.is_none() && halt.is_none() => format!("{under}  ·  {steam}"),
            _ => under,
        };
        let more = if halt.is_some() && going.is_none() {
            write_on(&painter, at, &under, medium(12.5), wide, 3, ink)
        } else {
            write(&painter, at, &under, medium(12.5), wide - 13.0, ink);
            0.0
        };
        self.name(ui, left - vec2(0.0, 11.0 + more), person, wide);
        change
    }

    fn game(&mut self, painter: &Painter, rect: Rect, game: &local::Game) {
        painter.rect_filled(rect, round(12.0), CARD);
        let top = rect.with_max_y(rect.top() + 56.0);
        let corners = egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 };
        match self.banner(painter.ctx(), game.app, "game", rect.width().max(120.0)) {
            Some(texture) => cover(painter, top, corners, &texture, Color32::WHITE),
            None => {
                let colour = own_colour(&game.name);
                cover(painter, top, corners, &tint(painter.ctx(), colour), Color32::WHITE);
                let first = game.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                write_mid(painter, top.center(), &first, bold(24.0), 60.0, colour.lerp_to_gamma(Color32::WHITE, 0.6));
            }
        }
        write(painter, rect.min + vec2(10.0, 71.0), &game.name, bold(12.5), rect.width() - 20.0, TEXT);
        write(painter, rect.min + vec2(10.0, 87.5), &order::hours(game.minutes), medium(12.0), rect.width() - 20.0, QUIET);
    }
}
