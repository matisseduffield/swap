//! Adding someone: from this PC, from a maFile or by typing. Changing one is the same page.

use super::*;
use chooser::Whose;

/// A maFile is far smaller than this.
const BIGGEST: u64 = 1 << 20;

pub struct Form {
    /// None for a new one.
    pub id: Option<String>,
    login: String,
    /// Never filled in with the one that's kept.
    password: Zeroizing<String>,
    name: String,
    key: Secret,
    /// Who a file says it belongs to, with everything that was in it.
    found: Option<Account>,
    steam: Option<u64>,
    phone: bool,
    show: bool,
    had_password: bool,
    fresh: bool,
    /// Whether they've been told what goes for good with this.
    told: bool,
}

pub(super) fn boxes() -> [Id; 3] {
    ["login", "password", "name"].map(|name| Id::unique(("form", name)))
}

impl Form {
    fn new(from: Account) -> Self {
        Self { id: None, login: from.login.clone(), password: Zeroizing::default(), name: String::new(), key: from.secret.clone(), found: None, steam: from.steam, phone: false, show: false, had_password: false, fresh: true, told: false }
    }

    pub fn of(account: &Account) -> Self {
        Self {
            id: Some(account.id.clone()),
            name: account.name.clone(),
            phone: account.secret.is_empty(),
            had_password: !account.password.is_empty(),
            ..Self::new(account.clone())
        }
    }

    #[cfg(test)]
    pub fn show_it(&mut self) {
        self.show = true;
    }

    /// Someone else's stays out, and it says whose it is.
    fn take(&mut self, found: Account) -> Result<(), String> {
        let login = self.login.trim();
        if login.is_empty() {
            self.login.clone_from(&found.login);
        } else if !found.login.is_empty() && !found.login.eq_ignore_ascii_case(login) {
            return Err(format!("That file is for {}", found.login));
        } else if found.login.is_empty() && self.id.is_some() && self.steam.zip(found.steam).is_some_and(|(mine, theirs)| mine != theirs) {
            return Err("That file is for someone else".into());
        }
        self.key = found.secret.clone();
        self.steam = self.steam.or(found.steam);
        self.phone = false;
        self.found = Some(found);
        Ok(())
    }
}

fn plural(many: usize) -> String {
    if many == 1 { "1 account".into() } else { format!("{many} accounts") }
}

/// The square with a drawing in a tile of two colours.
fn logo(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let id = Id::unique(("logo", top.to_array(), bottom.to_array()));
    let ctx = painter.ctx();
    let made = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let dots = (0..32).map(|y| top.lerp_to_gamma(bottom, y as f32 / 31.0)).collect();
        let made = ctx.load_texture("logo", egui::ColorImage::new([1, 32], dots), egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    painter.add(egui::epaint::RectShape::filled(rect, round(rect.width() * 0.26), Color32::WHITE).with_texture(made.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
}

impl App {
    /// Those Steam knows on this PC that aren't in here yet.
    fn unknown(&self) -> Vec<(steam::User, Option<Arc<image::RgbaImage>>)> {
        self.local.users.iter().filter(|(user, _)| !bring::has(&self.contents, &bring::known(user))).cloned().collect()
    }

    fn user_face(&mut self, painter: &Painter, rect: Rect, radius: f32, user: &steam::User, face: Option<&Arc<image::RgbaImage>>) {
        let name = if user.persona.is_empty() { &user.login } else { &user.persona };
        match face {
            Some(face) => {
                let texture = self.texture(painter.ctx(), &format!("user {}", user.id), face, rect.width());
                cover(painter, rect, round(radius), &texture, Color32::WHITE);
            }
            None => letter(painter, rect, radius, name, own_colour(name)),
        }
    }

    pub(super) fn show_adding(&mut self, ui: &egui::Ui, area: Rect) -> Option<View> {
        let ctx = ui.ctx().clone();
        let room = area.shrink2(vec2(EDGE, 18.0));
        title(ui, room, "Add account");
        let unknown = self.unknown();
        let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let wide = (room.width() - 10.0) / 2.0;
        let place = |at: usize| Rect::from_min_size(room.min + vec2((at / 2) as f32 * (wide + 10.0), 45.0 + at.div_ceil(2) as f32 * 132.0), vec2(if at == 0 { room.width() } else { wide }, 122.0));
        // The first one has the whole width.
        let here = match unknown.len() {
            0 if self.source.is_none() => "Steam isn’t installed".to_owned(),
            0 if self.local.users.is_empty() => "Nobody yet".to_owned(),
            0 => "Everyone’s here".to_owned(),
            many => plural(many),
        };
        let tiles = [("On this PC", here.as_str()), ("maFile", "Drop it here too"), ("Type it", "Name and password")];
        let mut pressed = None;
        for (at, (words, under)) in tiles.into_iter().enumerate() {
            let rect = place(at);
            let can = at != 0 || !unknown.is_empty();
            let answer = ui.interact(rect, Id::unique(("source", at)), if can { Sense::click() } else { Sense::hover() });
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
            let painter = ui.painter();
            painter.rect_filled(rect, round(14.0), CARD);
            glow(painter, rect, 14.0, 12, if can { near(&ctx, &answer) } else { 0.0 });
            focused(painter, rect, 14.0, &answer);
            let on = motion::turn(&ctx, answer.id.with("over"), at == 1 && over, motion::QUICK);
            painter.rect_stroke(rect, round(14.0), Stroke::new(1.5, VIOLET.gamma_multiply(on)), egui::StrokeKind::Inside);
            let tile = Rect::from_min_size(rect.min + vec2(15.0, 15.0), Vec2::splat(42.0));
            let rgb = Color32::from_rgb;
            match at {
                0 => {
                    logo(painter, tile, rgb(0x1B, 0x2F, 0x4B), rgb(0x0E, 0x18, 0x26));
                    cover(painter, Rect::from_center_size(tile.center(), Vec2::splat(28.0)), round(14.0), &account::steam_logo(&ctx), Color32::WHITE);
                    let many = unknown.len().min(8);
                    for (n, (user, face)) in unknown.iter().take(8).enumerate() {
                        let middle = pos2(rect.right() - 27.0 - (many - 1 - n) as f32 * 17.0, tile.center().y);
                        painter.circle_filled(middle, 14.0, CARD);
                        self.user_face(painter, Rect::from_center_size(middle, Vec2::splat(24.0)), 12.0, user, face.as_ref());
                    }
                }
                1 => {
                    logo(painter, tile, BLUE, rgb(0x2B, 0x62, 0xC4));
                    draw(painter, tile.center(), Icon::File, 26.0, 1.7, Color32::WHITE);
                }
                _ => {
                    logo(painter, tile, rgb(0xF2, 0xB2, 0x4A), rgb(0xD9, 0x87, 0x18));
                    draw(painter, tile.center(), Icon::Pen, 26.0, 1.7, Color32::WHITE);
                }
            }
            write(painter, pos2(rect.left() + 15.0, rect.bottom() - 42.0), words, bold(14.5), wide - 30.0, TEXT);
            write(painter, pos2(rect.left() + 15.0, rect.bottom() - 22.0), under, medium(12.5), wide - 30.0, QUIET);
            if answer.clicked() {
                pressed = Some(at);
            }
        }
        let dropped = self.dropped();
        if !dropped.is_empty() {
            return self.take_files(&dropped);
        }
        match pressed? {
            0 => Some(View::Here(Vec::new())),
            1 => {
                self.choose(Whose::Adding);
                None
            }
            _ => Some(View::Form(Form::new(Account::default()))),
        }
    }

    /// Files that were chosen in Windows' own window, for whoever asked. That page has to be there still.
    pub(in crate::app) fn use_files(&mut self, whose: &Whose, files: &[PathBuf]) {
        let Some(settings) = &self.settings else { return };
        let section = settings.section;
        let next = match (whose, &settings.view) {
            (Whose::Adding, View::Add) if section == Section::Accounts => self.take_files(files),
            (Whose::Form(id), View::Form(form)) if section == Section::Accounts && form.id == *id => {
                if let Some(found) = self.read_guards(files).pop()
                    && let Some(Settings { view: View::Form(form), .. }) = &mut self.settings
                    && let Err(why) = form.take(found)
                {
                    self.say_bad(why);
                }
                None
            }
            (Whose::Confirmations(id), _) if section == Section::Confirmations && self.waiting.who() == id => {
                let next = self.take_files(files);
                if self.account(id).is_some_and(|account| !account.identity.is_empty()) {
                    return self.open_waiting(Some(id));
                }
                // Someone else's file leads to them.
                next
            }
            _ => None,
        };
        if let (Some(next), Some(settings)) = (next, &mut self.settings) {
            (settings.section, settings.view) = (Section::Accounts, next);
            settings.turn(&self.ctx);
        }
    }

    fn dropped(&self) -> Vec<PathBuf> {
        self.ctx.input(|i| i.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect())
    }

    /// Puts them in, and says what came of it. Goes to the first one.
    fn put_in(&mut self, new: Vec<Account>) -> Option<View> {
        let first = new.first().map(|a| Account { login: a.login.clone(), steam: a.steam, ..Default::default() });
        // Their key stays, and whoever has a new one should know.
        let kept = new.iter().find_map(|a| bring::find(&self.contents, a).filter(|there| !a.secret.is_empty() && !there.secret.is_empty() && !guard::same(&a.secret, &there.secret)));
        let kept = kept.map(|there| there.title().to_owned());
        let mut came = (0, 0);
        if !self.change(|contents| came = bring::merge(contents, new)) {
            return None;
        }
        self.look_up();
        match (came, kept) {
            ((0, 0), Some(who)) => self.say_bad(format!("{who} has another key here. Change it under Edit")),
            ((0, 0), None) => self.say("Nothing new"),
            ((0, filled), _) => self.say(format!("{} updated", plural(filled))),
            ((added, _), _) => self.say(format!("{} added", plural(added))),
        }
        let id = first.and_then(|first| bring::find(&self.contents, &first)).map(|a| a.id.clone());
        Some(View::Show(id))
    }

    fn read_guards(&mut self, files: &[PathBuf]) -> Vec<Account> {
        let mut encrypted = false;
        let read = |path: &PathBuf| {
            let small = std::fs::metadata(path).is_ok_and(|about| about.len() < BIGGEST);
            let text = Zeroizing::new(std::fs::read_to_string(path).ok().filter(|_| small)?);
            encrypted |= bring::is_encrypted(&text);
            bring::guard_file(&text)
        };
        let found: Vec<Account> = files.iter().filter_map(read).collect();
        if found.is_empty() {
            self.say_bad(if encrypted { "That file is encrypted. Turn that off in its own app first" } else { "There’s no key in that file" });
        }
        found
    }

    fn take_files(&mut self, files: &[PathBuf]) -> Option<View> {
        let mut found = self.read_guards(files);
        // One that's new still needs its password.
        if found.len() == 1 && !bring::has(&self.contents, &found[0]) {
            return found.pop().map(|found| View::Form(Form { found: Some(found.clone()), ..Form::new(found) }));
        }
        let some = !found.is_empty();
        found.retain(|a| !a.login.is_empty() || bring::has(&self.contents, a));
        if some && found.is_empty() {
            // One by one there's a box to type it in.
            self.say_bad("There’s no name in those files. Add them one by one");
        }
        if found.is_empty() { None } else { self.put_in(found) }
    }

    // ------------------------------------------------------------ from this PC

    pub(super) fn show_here(&mut self, ui: &egui::Ui, area: Rect, out: &mut Vec<u64>) -> Option<View> {
        let ctx = ui.ctx().clone();
        let room = area.shrink2(vec2(EDGE, 18.0));
        title(ui, room, "On this PC");
        let unknown = self.unknown();
        let (high, foot) = (50.0, area.bottom() - 22.0 - 34.0);
        let most = foot - 14.0 - (room.top() + 45.0);
        let list = Rect::from_min_size(room.min + vec2(0.0, 45.0), vec2(room.width(), (unknown.len() as f32 * high).min(most)));
        card(ui.painter(), list);
        let all = unknown.len() as f32 * high;
        let mut scroll = self.settings.as_ref()?.scroll;
        let at = roll(ui, rolled(), &mut scroll, list, all, high);
        self.settings.as_mut()?.scroll = scroll;
        let inner = part(ui, list);
        for (n, (user, face)) in unknown.iter().enumerate() {
            let row = Rect::from_min_size(pos2(list.left(), list.top() + n as f32 * high - at), vec2(list.width(), high));
            // One more at either end, so that Tab gets to it and the list goes along.
            if !list.expand2(vec2(0.0, high)).intersects(row) {
                continue;
            }
            let answer = press(&inner, row, Id::unique(("user", user.id)), &user.login);
            let painter = inner.painter();
            if n > 0 {
                painter.hline(row.left() + 14.0..=row.right(), row.top(), Stroke::new(1.0, white(14)));
            }
            glow(painter, row.shrink(4.0), 9.0, 12, near(&ctx, &answer));
            focused(painter, row.shrink(4.0), 9.0, &answer);
            self.user_face(painter, Rect::from_center_size(row.left_center() + vec2(29.0, 0.0), Vec2::splat(34.0)), 8.5, user, face.as_ref());
            let name = if user.persona.is_empty() { &user.login } else { &user.persona };
            write(painter, row.left_center() + vec2(58.0, -9.0), name, bold(14.0), row.width() - 110.0, TEXT);
            write(painter, row.left_center() + vec2(58.0, 9.0), &user.login, medium(12.5), row.width() - 110.0, QUIET);
            let on = motion::turn(&ctx, answer.id.with("on"), !out.contains(&user.id), motion::QUICK);
            let middle = row.right_center() - vec2(25.0, 0.0);
            painter.circle_stroke(middle, 9.5, Stroke::new(1.5, white(70).gamma_multiply(1.0 - on)));
            painter.circle_filled(middle, 10.5 * on, BLUE);
            draw(painter, middle, Icon::Tick, 12.0 * on.max(0.01), 2.4, Color32::WHITE.gamma_multiply(on));
            if answer.clicked() {
                if out.contains(&user.id) {
                    out.retain(|id| *id != user.id);
                } else {
                    out.push(user.id);
                }
            }
        }
        scroll_bar(inner.painter(), list, all, at);
        let chosen: Vec<Account> = unknown.iter().filter(|(user, _)| !out.contains(&user.id)).map(|(user, _)| bring::known(user)).collect();
        let words = if chosen.is_empty() { "Add".into() } else { format!("Add {}", chosen.len()) };
        let (cancel, done) = two_buttons(ui, pos2(room.right(), foot), &words, !chosen.is_empty());
        if cancel || unknown.is_empty() {
            return Some(View::Add);
        }
        if done { self.put_in(chosen) } else { None }
    }

    // ------------------------------------------------------------ typing one

    pub(super) fn show_form(&mut self, ui: &mut egui::Ui, area: Rect, form: &mut Form) -> Option<View> {
        let ctx = ui.ctx().clone();
        let room = area.shrink2(vec2(EDGE, 18.0));
        let known = form.id.as_deref().and_then(|id| self.account(id)).cloned().map(|a| self.person(&a));
        let tile = Rect::from_min_size(room.min, Vec2::splat(58.0));
        match &known {
            Some(person) => self.face(ui.painter(), tile, 15.0, person, 1.0),
            None => {
                logo(ui.painter(), tile, look::PANEL.lerp_to_gamma(VIOLET, 0.34), look::PANEL.lerp_to_gamma(VIOLET, 0.14));
                match form.login.trim().chars().next() {
                    Some(first) => _ = write_mid(ui.painter(), tile.center(), &first.to_uppercase().to_string(), bold(25.0), 50.0, Color32::from_rgb(0xD5, 0xCE, 0xFF)),
                    None => draw(ui.painter(), tile.center(), Icon::Person, 26.0, 1.5, Color32::from_rgb(0xB5, 0xAA, 0xFF)),
                }
            }
        }
        let typed = form.login.trim();
        let words = known.as_ref().map_or(if typed.is_empty() { "New account" } else { typed }, |person| &person.title).to_owned();
        write(ui.painter(), tile.right_center() + vec2(14.0, 0.0), &words, bold(20.0), room.width() - 120.0, TEXT);

        let y = tile.bottom() + 18.0;
        let lines = if form.id.is_some() { 3 } else { 2 };
        let row = |at: usize| Rect::from_min_size(pos2(room.left(), y + at as f32 * 48.0), vec2(room.width(), 48.0));
        card(ui.painter(), row(0).union(row(lines - 1)));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let first = text_line(ui, row(0), boxes()[0], Icon::Person, VIOLET, &mut form.login, "Username", false, false, 0.0);
        if std::mem::take(&mut form.fresh) {
            // Whatever is still missing.
            let next = if form.login.is_empty() { 0 } else { 1 };
            ctx.memory_mut(|m| m.request_focus(boxes()[next]));
        }
        let hint = if form.had_password { "New password" } else { "Password" };
        let hidden = !form.show;
        leave_line_end(&ctx, boxes()[1]);
        let second = text_line(ui, row(1), boxes()[1], Icon::Key, ORANGE, &mut form.password, hint, hidden, true, 30.0);
        if !form.password.is_empty() {
            let icon = if hidden { Icon::Eye } else { Icon::Offline };
            if icon_button(ui, row(1).right_center() - vec2(25.0, 0.0), 30.0, icon, "Show or hide the password").clicked() {
                form.show ^= true;
            }
        } else {
            form.show = false;
        }
        if first.lost_focus() && enter {
            ctx.memory_mut(|m| m.request_focus(boxes()[1]));
        }
        let mut go = second.lost_focus() && enter;
        if lines == 3 {
            let third = text_line(ui, row(2), boxes()[2], Icon::Pen, BLUE, &mut form.name, "Nickname", false, true, 0.0);
            go |= third.lost_focus() && enter;
        }

        self.guard_card(ui, pos2(room.left(), row(lines - 1).bottom() + 10.0), room.width(), form);

        let login = form.login.trim();
        let named = !login.is_empty() && !login.contains(char::is_whitespace);
        let ready = named && (form.id.is_some() || !form.password.is_empty());
        if go && !ready {
            // To what's missing.
            ctx.memory_mut(|m| m.request_focus(boxes()[usize::from(named)]));
        }
        let loss = self.loses(form);
        form.told &= loss.is_some();
        let words = if form.told { "Save anyway" } else if form.id.is_some() { "Save" } else { "Add" };
        let there = motion::turn(&ctx, Id::unique("told"), form.told, motion::QUICK);
        if let Some(loss) = loss.filter(|_| there > 0.0) {
            let ui = &fade(ui, there);
            let left = pos2(room.left(), area.bottom() - 22.0 - 17.0);
            badge(ui.painter(), left + vec2(13.0, 0.0), Icon::Bare, ORANGE, 26.0);
            write_on(ui.painter(), left + vec2(36.0, 0.0), loss, medium(12.5), 130.0, 2, AMBER);
        }
        let (cancel, done) = two_buttons(ui, pos2(room.right(), area.bottom() - 22.0 - 34.0), words, ready);
        if cancel {
            return Some(form.id.clone().map_or(View::Add, |id| View::Show(Some(id))));
        }
        if !(ready && (done || go)) {
            return None;
        }
        if loss.is_some() && !(form.told && self.calm()) {
            form.told = true;
            self.turn();
            return None;
        }
        self.keep(form)
    }

    /// What saving this would take away that may be nowhere else.
    fn loses(&self, form: &Form) -> Option<&'static str> {
        let account = self.account(form.id.as_deref()?)?;
        let key = if form.phone { None } else { Some(&form.key).filter(|key| !key.is_empty()) };
        let other = !account.secret.is_empty() && key.is_none_or(|key| !guard::same(&account.secret, key));
        // A file that came with the key brings its own.
        let comes = key.is_some_and(|key| form.found.as_ref().is_some_and(|found| found.secret == *key && !found.recovery.is_empty()));
        let someone = !account.login.eq_ignore_ascii_case(form.login.trim());
        if !account.recovery.is_empty() && !comes && (someone || other && key.is_some()) {
            Some("Its recovery code\ngoes too")
        } else if other && account.lacks_recovery() {
            Some("You could be\nlocked out")
        } else {
            None
        }
    }

    fn keep(&mut self, form: &Form) -> Option<View> {
        let login = form.login.trim().to_owned();
        if self.contents.accounts.iter().any(|a| a.login.eq_ignore_ascii_case(&login) && Some(&a.id) != form.id.as_ref()) {
            self.say_bad(format!("{login} is already here"));
            self.ctx.memory_mut(|m| m.request_focus(boxes()[0]));
            return None;
        }
        let key = if form.phone { Secret::default() } else { form.key.clone() };
        let id = form.id.clone().unwrap_or_else(vault::new_id);
        let new = form.id.is_none();
        let other = self.account(&id).is_some_and(|a| !a.login.eq_ignore_ascii_case(&login));
        let put = self.change(|contents| {
            if new {
                contents.accounts.push(Account { id: id.clone(), steam: form.steam, ..Default::default() });
            }
            let Some(account) = contents.accounts.iter_mut().find(|a| a.id == id) else { return };
            if !account.login.eq_ignore_ascii_case(&login) && !new {
                // Someone else, whose number and name aren't known yet.
                (account.steam, account.persona) = (form.steam.filter(|steam| Some(*steam) != account.steam), String::new());
            }
            let same = account.login.eq_ignore_ascii_case(&login);
            if !same || !guard::same(&account.secret, &key) {
                // What was approved with goes with the key it came with.
                (account.identity, account.device) = Default::default();
            }
            if !same {
                account.session = Secret::default();
            }
            // Steam gives a new recovery code with every new key. Whoever goes back to their phone may well have the same key there.
            if !same || !account.secret.is_empty() && !key.is_empty() && !guard::same(&account.secret, &key) {
                (account.recovery, account.elsewhere) = Default::default();
            }
            if let Some(found) = form.found.as_ref().filter(|found| found.secret == key && !key.is_empty()) {
                // Not every file has all of it.
                if !found.identity.is_empty() {
                    account.identity = found.identity.clone();
                }
                if !found.device.is_empty() {
                    account.device = found.device.clone();
                }
                if !found.recovery.is_empty() {
                    account.recovery = found.recovery.clone();
                }
            }
            (account.login, account.secret, account.name) = (login, key, form.name.trim().into());
            if !form.password.is_empty() {
                account.password = Secret::new(form.password.as_str());
            }
        });
        if !put {
            return None;
        }
        self.halt = None;
        self.waiting.forget_one(&id);
        if other {
            // They're looked up again below.
            self.local.facts.remove(&id);
            // Who's on the way in is whoever it was before, and that isn't theirs to note.
            if self.run.as_ref().is_some_and(|run| run.id == id) {
                self.cancel();
                self.run.as_mut().expect("as above").id.clear();
            }
        }
        self.look_up();
        self.say(if new { "Added" } else { "Saved" });
        Some(View::Show(Some(id)))
    }

    /// Where the codes come from: a key kept here, or a phone.
    fn guard_card(&mut self, ui: &mut egui::Ui, at: Pos2, wide: f32, form: &mut Form) {
        let ctx = ui.ctx().clone();
        let code = guard::code(&form.key, self.now());
        let inside = if code.is_some() { 46.0 + 31.0 } else { 96.0 + 13.0 };
        let open = motion::turn(&ctx, Id::unique("guard open"), !form.phone, motion::SMOOTH);
        card(ui.painter(), Rect::from_min_size(at, vec2(wide, 48.0 + inside * open)));
        let head = Rect::from_min_size(at, vec2(wide, 48.0));
        badge(ui.painter(), head.left_center() + vec2(26.0, 0.0), Icon::Shield, LEAF, 26.0);
        write(ui.painter(), head.left_center() + vec2(51.0, 0.0), "Steam Guard", medium(14.0), 150.0, TEXT);
        if let Some(on) = segments(ui, head.right_center() - vec2(13.0, 0.0), "guard", &["In Swap", "My phone"], usize::from(form.phone)) {
            form.phone = on == 1;
        }
        if form.phone || open == 0.0 {
            return;
        }
        let part = &fade(ui, open);
        if let Some(code) = code {
            let strip = Rect::from_min_size(at + vec2(13.0, 48.0), vec2(wide - 26.0, 46.0));
            let what = format!("form code {}", form.id.as_deref().unwrap_or_default());
            let copied = self.said_copied(part, strip.right_center() - vec2(44.0, 0.0), &what);
            if account::code_strip(part, strip, &code, guard::left(self.now()), copied, 30.0, self.prefs.covered) {
                self.copy(&what, &code);
            }
            if icon_button(part, strip.right_center() - vec2(22.0, 0.0), 28.0, Icon::Cross, "Use another key").clicked() {
                form.key = Secret::default();
            }
            write(part.painter(), pos2(strip.left() + 2.0, strip.bottom() + 15.0), "Should match the code in your Steam app", medium(12.5), strip.width(), QUIET);
            return;
        }
        let zone = Rect::from_min_size(at + vec2(13.0, 48.0), vec2(wide - 26.0, 96.0));
        let answer = press(part, zone, Id::unique("drop"), "Choose a maFile");
        let over = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let lit = near(&ctx, &answer).max(motion::turn(&ctx, answer.id.with("over"), over, motion::QUICK));
        let painter = part.painter();
        glow(painter, zone, 11.0, 12, lit);
        dashed(painter, zone.shrink(0.7), 11.0, white(56).lerp_to_gamma(Color32::from_rgb(0x7F, 0xE0, 0xA5), lit));
        let sheet = Rect::from_center_size(zone.center() - vec2(94.0, 0.0), vec2(40.0, 46.0));
        // Another sheet behind it, a little askew.
        let turn = egui::emath::Rot2::from_angle(-0.157 * (1.0 + 0.6 * lit));
        let corners = [sheet.left_top(), sheet.right_top(), sheet.right_bottom(), sheet.left_bottom()].map(|p| sheet.center() + turn * (p - sheet.center()));
        painter.add(egui::Shape::convex_polygon(corners.to_vec(), LEAF.gamma_multiply(0.2), Stroke::NONE));
        painter.rect(sheet, round(8.0), Color32::from_rgb(0x2B, 0x3A, 0x33), Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        draw(painter, sheet.center() + vec2(0.0, 1.5 * lit), Icon::Down, 19.0, 1.7, Color32::from_rgb(0x7F, 0xE0, 0xA5));
        write(painter, zone.center() + vec2(-60.0, -9.5), "Drop a maFile", bold(14.0), 170.0, TEXT);
        write(painter, zone.center() + vec2(-60.0, 9.5), "or paste the secret key", medium(12.5), 170.0, QUIET);

        let files = self.dropped();
        if answer.clicked() {
            self.choose(Whose::Form(form.id.clone()));
        }
        if !files.is_empty()
            && let Some(found) = self.read_guards(&files).pop()
            && let Err(why) = form.take(found)
        {
            self.say_bad(why);
        }
        // Pasted beside the boxes. In one of them it's a name or a password like any other, and in the one for looking it's that.
        let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(text) = e { Some(Zeroizing::new(text.clone())) } else { None }));
        if ctx.memory(|m| m.focused().is_none_or(|id| !boxes().contains(&id) && id != list::search_box()))
            && let Some(text) = pasted
        {
            let taken = bring::guard_file(&text).ok_or("That isn’t a key".to_owned()).and_then(|found| form.take(found));
            if let Err(why) = taken {
                self.say_bad(why);
            }
        }
    }
}
