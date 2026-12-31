//! The list of accounts, in the popup and in the settings: looking for one, what order they're in, and moving them by hand.

use super::*;

/// How high a row is in the settings.
pub const ROW: f32 = 50.0;

#[derive(Default)]
pub struct List {
    pub search: String,
    /// The popup only shows the box once it's asked for.
    pub searching: bool,
    pub sorting: bool,
    pub scroll: f32,
    /// Whom the arrow keys are at while searching, and in which row that was last. None for whoever is first.
    pub picked: Option<(String, usize)>,
    drag: Option<Drag>,
}

/// Someone on their way to another place, held this far below their top.
struct Drag {
    id: String,
    grab: f32,
}

pub fn search_box() -> Id {
    Id::unique("search")
}

/// Everyone is on their way to another place.
pub fn shuffled() -> Id {
    Id::unique("shuffled")
}

fn rolled() -> Id {
    Id::unique("list scroll")
}

impl List {
    pub fn start(&mut self, ctx: &egui::Context) {
        self.forget();
        forget_typing(ctx, search_box());
        motion::jump(ctx, rolled(), 0.0);
    }

    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Closes whatever is open in here. False if nothing was.
    pub fn escape(&mut self, ctx: &egui::Context) -> bool {
        if self.drag.take().is_some() || std::mem::take(&mut self.sorting) {
            return true;
        }
        let some = self.searching || !self.search.is_empty();
        self.close_search(ctx);
        some
    }

    pub fn close_search(&mut self, ctx: &egui::Context) {
        (self.searching, self.picked, self.scroll) = (false, None, 0.0);
        self.search.clear();
        forget_typing(ctx, search_box());
        ctx.memory_mut(|m| m.surrender_focus(search_box()));
    }

    pub fn open_search(&mut self, ctx: &egui::Context) {
        (self.searching, self.picked, self.scroll) = (true, None, 0.0);
        ctx.memory_mut(|m| m.request_focus(search_box()));
    }
}

fn picture_of(sort: Sort) -> Icon {
    match sort {
        Sort::Recent => Icon::Clock,
        Sort::Name => Icon::Name,
        Sort::Played => Icon::Bars,
        Sort::Mine => Icon::Lines,
    }
}

/// A part of a page that cuts off what's beyond its edges.
pub fn part(ui: &egui::Ui, area: Rect) -> egui::Ui {
    let mut part = egui::Ui::new(ui.ctx().clone(), ui.scope_id().with(("part", area.min.x as i32, area.min.y as i32)), egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(area));
    part.set_clip_rect(area.intersect(ui.clip_rect()));
    part.set_opacity(ui.opacity());
    part
}

/// The room between the favourites and everyone else.
pub(super) const GAP: f32 = 13.0;
/// How much the star behind a name takes.
const STAR: f32 = 17.0;

/// How far down a row is, with that many on top.
pub(super) fn down(slot: f32, on_top: usize, high: f32) -> f32 {
    slot * high + if on_top > 0 { GAP * (slot + 1.0 - on_top as f32).clamp(0.0, 1.0) } else { 0.0 }
}

/// The line above the first one that isn't a favourite.
pub(super) fn between(painter: &Painter, row: Rect) {
    painter.hline(row.x_range().shrink(8.0), row.top() - GAP / 2.0, Stroke::new(1.0, white(22)));
}

impl App {
    pub(super) fn search_field(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        let on = motion::turn(&ctx, search_box().with("on"), ctx.memory(|m| m.has_focus(search_box())), motion::QUICK);
        ui.painter().rect_filled(rect, round(10.0), white((13.0 + 7.0 * on) as u8));
        draw(ui.painter(), rect.left_center() + vec2(18.5, 0.0), Icon::Search, 15.0, 1.5, QUIET.lerp_to_gamma(TEXT, on * 0.6));
        let some = self.list.searching || !self.list.search.is_empty();
        let end = if some { 34.0 } else { 10.0 };
        let room = Rect::from_min_max(rect.min + vec2(35.0, 0.0), rect.max - vec2(end, 0.0));
        if typing(ui, room, search_box(), &mut self.list.search, "Search", false).changed() {
            (self.list.picked, self.list.scroll) = (None, 0.0);
        }
        if some && icon_button(ui, rect.right_center() - vec2(18.0, 0.0), 28.0, Icon::Cross, "Stop searching").clicked() {
            self.list.close_search(&ctx);
        }
    }

    /// The four orders, dropping down from `corner`. Everything else in `area` waits until it's closed.
    pub(super) fn sort_menu(&mut self, ui: &egui::Ui, corner: Pos2, area: Rect) {
        let ctx = ui.ctx().clone();
        let there = motion::turn(&ctx, Id::unique("sorting"), self.list.sorting, motion::QUICK);
        if there == 0.0 {
            return;
        }
        let open = self.list.sorting;
        if open && ui.interact(area, Id::unique("beside sorting"), Sense::click()).clicked() {
            self.list.sorting = false;
        }
        const HIGH: f32 = 34.0;
        let size = vec2(176.0, 4.0 * HIGH + 10.0);
        // With only a few in the popup there's less room than that under the button.
        let top = corner.y.min(area.bottom() - 6.0 - size.y);
        let rect = Rect::from_min_size(pos2(corner.x, top - 5.0 * (1.0 - there)), size);
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        painter.add(egui::Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(rect, round(11.0)));
        painter.rect(rect, round(11.0), RAISED, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        for (at, sort) in Sort::ALL.into_iter().enumerate() {
            let row = Rect::from_min_size(rect.min + vec2(5.0, 5.0 + at as f32 * HIGH), vec2(rect.width() - 10.0, HIGH));
            let mine = self.prefs.sort == sort;
            let mut lit = 0.0;
            if open {
                let answer = press(ui, row, Id::unique(("sort", at)), sort.title());
                lit = near(&ctx, &answer);
                focused(&painter, row, 7.0, &answer);
                if answer.clicked() {
                    self.sort_by(sort);
                    self.list.sorting = false;
                }
            }
            glow(&painter, row, 7.0, 20, if mine { 1.0 } else { lit });
            let ink = if mine { TEXT } else { QUIET.lerp_to_gamma(TEXT, lit) };
            draw(&painter, row.left_center() + vec2(16.5, 0.0), picture_of(sort), 15.0, 1.5, ink);
            write(&painter, row.left_center() + vec2(34.0, 0.0), sort.title(), medium(13.5), 100.0, TEXT);
            if mine {
                draw(&painter, row.right_center() - vec2(16.0, 0.0), Icon::Tick, 14.0, 2.2, VIOLET);
            }
        }
    }

    pub(super) fn sort_by(&mut self, sort: Sort) {
        if self.prefs.sort != sort {
            self.prefs.sort = sort;
            self.list.scroll = 0.0;
            motion::begin(&self.ctx, shuffled());
            self.chosen();
        }
    }

    /// What's the same in every row: the picture, the name and a line under it. `end` is how much room is left for at the right.
    pub(super) fn who(&mut self, painter: &Painter, rect: Rect, person: &Person, here: bool, end: f32) {
        let face = Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(36.0));
        self.face(painter, face, 9.0, person, 1.0);
        if here {
            painter.circle_filled(face.max - vec2(3.0, 3.0), 7.5, look::PANEL);
            painter.circle_filled(face.max - vec2(3.0, 3.0), 5.5, GREEN);
        }
        // Two accounts can have the same name and the same picture, but never the same username.
        let under = if here { Some("Signed in") } else { person.login.as_deref() };
        let wide = rect.width() - 55.0 - end;
        let left = rect.left_center() + vec2(55.0, 0.0);
        // The popup is for going somewhere, so it's only said in the settings.
        let bare = person.bare && self.settings.is_some();
        let room = wide - STAR * (f32::from(u8::from(person.favourite)) + f32::from(u8::from(bare)));
        let name = write(painter, left - vec2(0.0, if under.is_some() { 9.0 } else { 0.0 }), &person.title, bold(14.5), room, TEXT);
        if person.favourite {
            draw(painter, pos2(name.right() + STAR - 6.0, name.center().y), Icon::Star, 11.0, 1.8, AMBER);
        }
        if bare {
            let after = if person.favourite { STAR } else { 0.0 };
            draw(painter, pos2(name.right() + after + STAR - 5.0, name.center().y), Icon::Bare, 13.0, 1.9, AMBER);
        }
        if let Some(under) = under {
            write(painter, left + vec2(0.0, 9.5), under, medium(12.5), wide, QUIET);
        }
    }

    /// How many are on top for being a favourite, if there's anyone below them. A line keeps the two apart, as each has its own order.
    pub(super) fn on_top(&self, order: &[usize]) -> usize {
        if !self.prefs.favourites_first || self.prefs.sort == Sort::Mine {
            return 0;
        }
        let last = order.iter().rposition(|i| self.contents.accounts[*i].favourite);
        last.map_or(0, |last| last + 1).min(order.len()) % order.len().max(1)
    }

    /// The column in the settings. Gives back what was pressed: someone, or None for adding one.
    pub(super) fn column(&mut self, ui: &mut egui::Ui, area: Rect, chosen: Option<&str>, adding: bool) -> Option<Option<String>> {
        let ctx = ui.ctx().clone();
        let inner = area.shrink2(vec2(8.0, 12.0));
        let sorter = Rect::from_min_size(pos2(inner.right() - 36.0, inner.top()), Vec2::splat(36.0));
        self.search_field(ui, Rect::from_min_max(inner.min, pos2(sorter.left() - 6.0, sorter.bottom())));
        let answer = press(ui, sorter, Id::unique("sorter"), "Sort");
        let lit = near(&ctx, &answer).max(motion::turn(&ctx, Id::unique("sorting"), self.list.sorting, motion::QUICK));
        ui.painter().rect_filled(sorter, round(10.0), white((13.0 + 15.0 * lit) as u8));
        focused(ui.painter(), sorter, 10.0, &answer);
        draw(ui.painter(), sorter.center(), Icon::Sort, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
        if answer.clicked() {
            self.list.sorting = true;
        }

        let mine = self.prefs.sort == Sort::Mine && self.list.search.trim().is_empty();
        let here = self.current().map(|a| a.id.clone());
        let mut order = self.sorted(&self.list.search);
        if !mine {
            order.sort_by_key(|i| Some(&self.contents.accounts[*i].id) != here.as_ref());
        }
        let people: Vec<Person> = order.iter().map(|i| self.person(&self.contents.accounts[*i])).collect();
        let on_top = self.on_top(&order);
        let below = Rect::from_min_max(pos2(area.left(), inner.top() + 42.0), pos2(area.right() - 1.0, area.bottom()));
        let all = ROW + down(people.len() as f32, on_top, ROW) + 8.0;
        let scroll = roll(ui, rolled(), &mut self.list.scroll, below, all, ROW);
        let ui = &part(ui, below);
        let painter = ui.painter().clone();
        let place = |at: f32| Rect::from_min_size(pos2(inner.left(), below.top() + at * ROW - scroll), vec2(inner.width(), ROW));
        let mut pressed = None;

        let add = place(0.0);
        let answer = press(ui, add, Id::unique("add account"), "Add account");
        let on = motion::turn(&ctx, Id::unique("adding"), adding, motion::QUICK);
        glow(&painter, add, 10.0, 18, near(&ctx, &answer).max(on));
        focused(&painter, add, 10.0, &answer);
        let tile = Rect::from_center_size(add.left_center() + vec2(26.0, 0.0), Vec2::splat(35.0));
        dashed(&painter, tile, 9.0, white(66));
        draw(&painter, tile.center(), Icon::Plus, 17.0, 1.5, QUIET);
        write(&painter, add.left_center() + vec2(55.0, 0.0), "Add account", bold(14.5), 150.0, TEXT);
        if answer.clicked() {
            pressed = Some(None);
        }

        if people.is_empty() && !self.list.search.is_empty() {
            write(&painter, place(1.0).left_center() + vec2(55.0, 0.0), "No match", medium(13.5), 150.0, QUIET);
        }
        // Who's being moved, and to where.
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let moving = self.list.drag.as_ref().filter(|_| mine).zip(pointer).and_then(|(drag, pointer)| {
            let from = people.iter().position(|p| p.id == drag.id)?;
            let top = (pointer.y - drag.grab).clamp(place(1.0).top().max(below.top()), place(people.len() as f32).top());
            let to = ((top - place(1.0).top()) / ROW).round().clamp(0.0, people.len() as f32 - 1.0) as usize;
            Some((from, to, top))
        });
        if on_top > 0 {
            between(&painter, place(1.0).translate(vec2(0.0, down(on_top as f32, on_top, ROW))));
        }
        let now = self.local(self.now());
        let mut lifted = None;
        let gliding = moving.is_some() || motion::run(&ctx, shuffled(), motion::SMOOTH + 0.05).is_some();
        for (at, person) in people.iter().enumerate() {
            let slot = match moving {
                Some((from, _, top)) if at == from => {
                    lifted = Some((person.clone(), place(0.0).translate(vec2(4.0, top - place(0.0).top()))));
                    continue;
                }
                Some((from, to, _)) if from < at && at <= to => at - 1,
                Some((from, to, _)) if to <= at && at < from => at + 1,
                _ => at,
            };
            let slid = Id::unique(("slot", &person.id));
            // What's found by a search is there at once.
            let slot = if gliding {
                motion::follow(&ctx, slid, slot as f32, if moving.is_some() { motion::QUICK } else { motion::SMOOTH })
            } else {
                motion::jump(&ctx, slid, slot as f32);
                slot as f32
            };
            let row = place(1.0).translate(vec2(0.0, down(slot, on_top, ROW)));
            // One more at either end, so that Tab gets to it and the list goes along.
            if !below.expand2(vec2(0.0, ROW)).intersects(row) {
                continue;
            }
            let sense = if mine && !self.list.sorting { Sense::click_and_drag() } else { Sense::click() };
            let answer = ui.interact(row, Id::unique(("account", &person.id)), sense);
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &person.title));
            if answer.gained_focus() && ctx.input(|i| i.key_pressed(Key::Tab)) {
                let push = (row.bottom() + 8.0 - below.bottom()).max(0.0) - (below.top() - row.top()).max(0.0);
                self.list.scroll += push;
                ctx.request_repaint();
            }
            let on = motion::turn(&ctx, answer.id.with("on"), chosen == Some(person.id.as_str()), motion::QUICK);
            let lit = near(&ctx, &answer);
            if gliding {
                painter.rect_filled(row, 0.0, look::PANEL);
            }
            glow(&painter, row, 10.0, 18, on.max(if moving.is_some() { 0.0 } else { lit * 0.7 }));
            focused(&painter, row, 10.0, &answer);
            let signed = here.as_ref() == Some(&person.id);
            self.who(&painter, row, person, signed, 48.0);
            let end = row.right_center() - vec2(10.0, 0.0);
            if mine {
                draw(&painter, end - vec2(6.0, 0.0), Icon::Grip, 15.0, 1.0, FAINT.gamma_multiply(0.5 + 0.5 * lit));
            } else if !signed {
                write_to(&painter, end, &order::ago(person.time, now), medium(12.5), 44.0, FAINT);
            }
            if answer.drag_started()
                && let Some(from) = ctx.input(|i| i.pointer.press_origin())
            {
                self.list.drag = Some(Drag { id: person.id.clone(), grab: from.y - row.top() });
            }
            if answer.clicked() {
                pressed = Some(Some(person.id.clone()));
            }
        }
        if let (Some((person, row)), Some((from, to, _))) = (lifted, moving) {
            dashed(&painter, place(to as f32 + 1.0).shrink(1.0), 10.0, white(50));
            painter.add(look::SHADOW.as_shape(row, round(10.0)));
            painter.rect_filled(row, round(10.0), RAISED);
            self.who(&painter, row, &person, false, 48.0);
            draw(&painter, row.right_center() - vec2(16.0, 0.0), Icon::Grip, 15.0, 1.0, TEXT);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            // The list goes along when it's held against an edge.
            let push = (row.bottom() - below.bottom()).max(0.0) - (below.top() + 4.0 - row.top()).max(0.0);
            if push != 0.0 {
                self.list.scroll += push.clamp(-8.0, 8.0);
                ctx.request_repaint();
            }
            if ctx.input(|i| !i.pointer.primary_down()) {
                self.list.drag = None;
                if from != to {
                    self.change(|contents| {
                        let account = contents.accounts.remove(from);
                        contents.accounts.insert(to, account);
                    });
                }
            }
        } else if ctx.input(|i| !i.pointer.primary_down()) {
            self.list.drag = None;
        }
        scroll_bar(&painter, below, all, scroll);
        pressed
    }
}
