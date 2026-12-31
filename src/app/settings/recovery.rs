//! Someone's recovery code: whether it's here, typing it in, and what's said before the only one goes.

use super::*;

/// How wide the tile beside the code is.
pub(super) const KEPT: f32 = 160.0;
/// How high what's said before taking someone away is.
pub(super) const RISK: f32 = 52.0;
/// One digit's box.
const BOX: Vec2 = vec2(44.0, 54.0);

pub(super) fn digits_box() -> Id {
    Id::unique("recovery digits")
}

pub(in crate::app) struct Typed {
    pub(super) id: String,
    /// The digits after the R.
    digits: Zeroizing<String>,
    fresh: bool,
}

impl Typed {
    pub(super) fn of(id: &str) -> Self {
        // As long as it gets, so that growing leaves no pieces behind.
        Self { id: id.into(), digits: Zeroizing::new(String::with_capacity(bring::RECOVERY)), fresh: true }
    }
}

/// What may be gone for good along with an account.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Risk {
    /// The recovery code that's kept here.
    Recovery,
    /// The key, and nobody knows of a recovery code.
    Key,
}

impl Risk {
    pub(super) fn of(account: &Account) -> Option<Self> {
        if !account.recovery.is_empty() {
            Some(Self::Recovery)
        } else if account.lacks_recovery() {
            Some(Self::Key)
        } else {
            None
        }
    }
}

impl App {
    /// Beside the code: whether there's a way back if it's ever lost. Pressing it copies the one that's here. True if one's to be typed.
    pub(super) fn recovery_tile(&mut self, ui: &egui::Ui, rect: Rect, account: &Account) -> bool {
        let answer = press(ui, rect, Id::unique("recovery tile"), "Recovery code");
        let what = format!("recovery code {}", account.id);
        let (colour, says, ink) = if !account.recovery.is_empty() {
            (LEAF, if self.just_copied(&what) { "Copied" } else { "Kept here" }, QUIET)
        } else if account.elsewhere {
            (GREY, "Kept elsewhere", QUIET)
        } else {
            (ORANGE, "Missing", AMBER)
        };
        let painter = ui.painter();
        let lit = near(ui.ctx(), &answer);
        if account.lacks_recovery() {
            painter.rect(rect, round(12.0), AMBER.gamma_multiply(0.09 + 0.05 * lit), Stroke::new(1.0, AMBER.gamma_multiply(0.24 + 0.16 * lit)), egui::StrokeKind::Inside);
        } else {
            painter.rect_filled(rect, round(12.0), CARD);
            glow(painter, rect, 12.0, 12, lit);
        }
        focused(painter, rect, 12.0, &answer);
        let icon = if account.lacks_recovery() { Icon::Bare } else { Icon::Shield };
        badge(painter, rect.left_center() + vec2(23.0, 0.0), icon, colour, 26.0);
        let left = rect.left_center() + vec2(45.0, 0.0);
        write(painter, left - vec2(0.0, 8.5), "Recovery code", bold(13.0), rect.width() - 53.0, TEXT);
        write(painter, left + vec2(0.0, 8.5), says, medium(12.5), rect.width() - 53.0, ink);
        if answer.clicked() {
            if account.recovery.is_empty() {
                return true;
            }
            self.copy(&what, account.recovery.show());
        }
        false
    }

    /// Above the last question about someone: what goes with them, and what can still be done about it. True if one's to be typed.
    pub(super) fn risk(&mut self, ui: &egui::Ui, rect: Rect, id: &str, risk: &Risk) -> bool {
        let what = format!("last recovery code {id}");
        let (words, under, does) = match risk {
            Risk::Recovery => ("Save the recovery code first", "This may be your only copy", if self.just_copied(&what) { "Copied" } else { "Copy" }),
            Risk::Key => ("You could be locked out", "There’s no recovery code here", "Add"),
        };
        let painter = ui.painter();
        painter.hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
        painter.rect_filled(rect.shrink(4.0), round(9.0), AMBER.gamma_multiply(0.09));
        badge(painter, rect.left_center() + vec2(24.0, 0.0), Icon::Alert, ORANGE, 24.0);
        let wide = 72.0;
        let button_rect = Rect::from_min_size(pos2(rect.right() - 11.0 - wide, rect.center().y - 15.0), vec2(wide, 30.0));
        let left = rect.left_center() + vec2(48.0, 0.0);
        write(painter, left - vec2(0.0, 8.5), words, bold(13.5), button_rect.left() - left.x - 8.0, TEXT);
        write(painter, left + vec2(0.0, 8.5), under, medium(12.5), button_rect.left() - left.x - 8.0, AMBER);
        if button(ui, button_rect, Id::unique("save the last one"), does, None, Kind::Quiet, true) && self.calm() {
            if *risk == Risk::Key {
                return true;
            }
            if let Some(code) = self.account(id).map(|account| account.recovery.clone()) {
                self.copy(&what, code.show());
            }
        }
        false
    }

    pub(super) fn show_recovery(&mut self, ui: &egui::Ui, area: Rect, typed: &mut Typed) -> Option<View> {
        let ctx = ui.ctx().clone();
        let room = area.shrink2(vec2(EDGE, 18.0));
        let back = |id: &str| Some(View::Show(Some(id.to_owned())));
        let Some(account) = self.account(&typed.id).cloned() else { return Some(View::Show(None)) };
        let person = self.person(&account);
        let tile = Rect::from_min_size(room.min, Vec2::splat(58.0));
        self.face(ui.painter(), tile, 15.0, &person, 1.0);
        write(ui.painter(), tile.right_center() + vec2(14.0, -10.5), &person.title, bold(20.0), room.width() - 120.0, TEXT);
        write(ui.painter(), tile.right_center() + vec2(14.0, 13.0), "Recovery code", medium(13.0), room.width() - 120.0, QUIET);
        let mut y = tile.bottom() + 18.0;

        if !account.recovery.is_empty() {
            let row = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 48.0));
            card(ui.painter(), row);
            let what = format!("kept recovery code {}", account.id);
            let end = if self.just_copied(&what) { End::Value("Copied") } else { End::Stars };
            if line(ui, row, &Line { icon: Icon::Shield, colour: LEAF, words: "Kept here", end, below: false }).clicked() {
                self.copy(&what, account.recovery.show());
            }
            y = row.bottom() + 10.0;
        }

        let hero = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), 196.0));
        // It turns green once there's a whole one.
        let good = !account.recovery.is_empty() || typed.digits.len() == bring::RECOVERY;
        let good = motion::turn(&ctx, digits_box().with("good"), good, motion::SMOOTH);
        for (colour, icon, there) in [(ORANGE, if account.elsewhere { Icon::Shield } else { Icon::Bare }, 1.0), (LEAF, Icon::Shield, good)] {
            if there > 0.0 {
                let part = fade(ui, there);
                coloured(part.painter(), hero, 14.0, colour);
                badge(part.painter(), pos2(hero.center().x, hero.top() + 40.0), icon, colour, 44.0);
            }
        }
        const GAP: f32 = 7.0;
        let boxes = Rect::from_center_size(pos2(hero.center().x, hero.top() + 108.0), vec2(6.0 * BOX.x + 5.0 * GAP, BOX.y));
        let answer = ui.interact(boxes.expand(6.0), digits_box(), Sense::click());
        answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Recovery code"));
        if std::mem::take(&mut typed.fresh) || answer.clicked() {
            answer.request_focus();
        }
        let on = answer.has_focus();
        if on {
            self.hear(&ctx, typed);
        }
        self.digit_boxes(ui, boxes, GAP, typed, on);
        write_mid(ui.painter(), pos2(hero.center().x, hero.bottom() - 27.0), "Steam app  ›  Steam Guard  ›  Cog  ›  Recovery code", medium(12.5), hero.width() - 30.0, white(176));

        if let Some(id) = self.also_missing(ui, Rect::from_min_max(pos2(room.left(), hero.bottom() + 18.0), pos2(room.right(), area.bottom() - 70.0)), &typed.id) {
            return Some(View::Recovery(Typed::of(&id)));
        }

        let new = bring::recovery(&typed.digits);
        let ready = new.is_some();
        let foot = area.bottom() - 22.0 - 34.0;
        let (cancel, done) = two_buttons(ui, pos2(room.right(), foot), "Save", ready);
        if cancel {
            return back(&typed.id);
        }
        if account.recovery.is_empty() {
            let words = if account.elsewhere { "I don’t have it" } else { "It’s kept elsewhere" };
            let rect = Rect::from_min_size(pos2(room.left(), foot), vec2(button_width(ui, words, false), 34.0));
            if button(ui, rect, Id::unique("elsewhere"), words, None, Kind::Quiet, true) {
                let id = typed.id.clone();
                return if self.change(|contents| contents.accounts.iter_mut().filter(|a| a.id == id).for_each(|a| a.elsewhere ^= true)) { back(&id) } else { None };
            }
        }
        let enter = on && ctx.input(|i| i.key_pressed(Key::Enter));
        let new = new.filter(|_| done || enter)?;
        let id = typed.id.clone();
        if !self.change(|contents| contents.accounts.iter_mut().filter(|a| a.id == id).for_each(|a| (a.recovery, a.elsewhere) = (new.clone(), false))) {
            return None;
        }
        // The tile there says so.
        back(&id)
    }

    /// The others without one, as many as there's room for. Gives back who was pressed.
    fn also_missing(&mut self, ui: &egui::Ui, room: Rect, but: &str) -> Option<String> {
        const HIGH: f32 = 50.0;
        const GAP: f32 = 8.0;
        let order = self.sorted("");
        let all: Vec<Person> = order.iter().map(|i| &self.contents.accounts[*i]).filter(|a| a.lacks_recovery() && a.id != but).map(|a| self.person(a)).collect();
        let rows = ((room.height() - 24.0 + GAP) / (HIGH + GAP)).floor().max(0.0) as usize;
        if all.is_empty() || rows == 0 {
            return None;
        }
        write(ui.painter(), room.min + vec2(2.0, 8.0), "Also missing", bold(12.5), 200.0, QUIET);
        let wide = (room.width() - GAP) / 2.0;
        let mut pressed = None;
        for (at, person) in all.iter().take(2 * rows).enumerate() {
            let place = vec2((at % 2) as f32 * (wide + GAP), 24.0 + (at / 2) as f32 * (HIGH + GAP));
            let rect = Rect::from_min_size(room.min + place, vec2(wide, HIGH));
            let answer = press(ui, rect, Id::unique(("also missing", &person.id)), &person.title);
            let painter = ui.painter();
            painter.rect_filled(rect, round(12.0), CARD);
            glow(painter, rect, 12.0, 12, near(ui.ctx(), &answer));
            focused(painter, rect, 12.0, &answer);
            self.face(painter, Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(32.0)), 8.0, person, 1.0);
            write(painter, rect.left_center() + vec2(52.0, 0.0), &person.title, bold(13.5), wide - 84.0, TEXT);
            draw(painter, rect.right_center() - vec2(18.0, 0.0), Icon::Bare, 15.0, 1.7, AMBER);
            if answer.clicked() {
                pressed = Some(person.id.clone());
            }
        }
        pressed
    }

    /// What's typed goes to the end, and what's pasted is taken as a whole.
    fn hear(&mut self, ctx: &egui::Context, typed: &mut Typed) {
        ctx.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::Text(text) => {
                        let left = bring::RECOVERY - typed.digits.len();
                        typed.digits.extend(bring::recovery_digits(text).take(left));
                    }
                    egui::Event::Paste(text) => {
                        typed.digits.zeroize();
                        typed.digits.extend(bring::recovery_digits(text));
                    }
                    egui::Event::Key { key: Key::Backspace, pressed: true, .. } => _ = typed.digits.pop(),
                    _ => {}
                }
            }
        });
    }

    fn digit_boxes(&self, ui: &egui::Ui, boxes: Rect, gap: f32, typed: &Typed, on: bool) {
        let (ctx, painter) = (ui.ctx(), ui.painter());
        for at in 0..=bring::RECOVERY {
            let rect = Rect::from_min_size(boxes.min + vec2(at as f32 * (BOX.x + gap), 0.0), BOX);
            if at == 0 {
                write_mid(painter, rect.center(), "R", bold(25.0), BOX.x, white(150));
                continue;
            }
            let digit = typed.digits.get(at - 1..at);
            let next = on && at == typed.digits.len() + 1;
            let lit = motion::turn(ctx, digits_box().with(at), next, motion::QUICK);
            painter.rect(rect, round(11.0), Color32::from_black_alpha(95), Stroke::new(1.0 + 0.5 * lit, white(31).lerp_to_gamma(BLUE, lit)), egui::StrokeKind::Inside);
            let there = motion::turn(ctx, digits_box().with(("there", at)), digit.is_some(), motion::QUICK);
            if let Some(digit) = digit {
                write_mid(painter, rect.center(), digit, bold(19.0 + 6.0 * there), BOX.x, TEXT);
            }
        }
    }
}
