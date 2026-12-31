//! What every page is made of. Everything's given its place, and nothing here knows about accounts.

use super::*;
use egui::{CornerRadius, Response, StrokeKind, epaint::RectShape, text::LayoutJob};

pub const GREEN: Color32 = Color32::from_rgb(0x34, 0xC1, 0x6B);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xC7, 0x5C);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x5E);
pub const PINK: Color32 = Color32::from_rgb(0xE8, 0x57, 0x8E);
pub const GREY: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
pub const LEAF: Color32 = Color32::from_rgb(0x34, 0xA8, 0x53);
pub const ORANGE: Color32 = Color32::from_rgb(0xF0, 0xA3, 0x2E);
pub const VIOLET: Color32 = Color32::from_rgb(0x8B, 0x7B, 0xFF);
pub const CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x25);
pub const RAISED: Color32 = Color32::from_rgb(0x30, 0x34, 0x37);
pub const WARM: Color32 = Color32::from_rgb(0xFF, 0xB0, 0xA4);
/// The least that has to be read, such as how long ago something was.
pub const FAINT: Color32 = Color32::from_rgb(0x8A, 0x8F, 0x94);

pub fn round(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round() as u8)
}

/// One of the drawings, `size` high.
pub fn draw(painter: &Painter, at: Pos2, icon: Icon, size: f32, width: f32, ink: Color32) {
    let corner = at - Vec2::splat(size / 2.0);
    let width = width * size / 16.0;
    for line in icon.lines() {
        let points: Vec<Pos2> = line.points.iter().map(|(x, y)| corner + vec2(*x, *y) * (size / 16.0)).collect();
        if line.filled {
            // All of these bulge outwards but the star, which does from its middle.
            let middle = points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2()) / points.len() as f32;
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(middle.to_pos2(), ink);
            for point in &points {
                mesh.colored_vertex(*point, ink);
            }
            for i in 0..points.len() as u32 {
                mesh.add_triangle(0, i + 1, (i + 1) % points.len() as u32 + 1);
            }
            painter.add(mesh);
            // Softens its edge.
            paint::line(painter, &points, true, 0.6, ink);
            continue;
        }
        // A sharp turn is where one stroke ends and the next begins.
        let many = points.len();
        let sharp = |i: usize| {
            let (a, b, c) = (points[(i + many - 1) % many], points[i], points[(i + 1) % many]);
            (b - a).normalized().dot((c - b).normalized()) < 0.75
        };
        let turns: Vec<usize> = if line.closed { (0..many).filter(|i| sharp(*i)).collect() } else { (1..many.saturating_sub(1)).filter(|i| sharp(*i)).collect() };
        if turns.is_empty() {
            paint::line(painter, &points, line.closed, width, ink);
        } else if line.closed {
            for (n, from) in turns.iter().enumerate() {
                let to = turns.get(n + 1).copied().unwrap_or(turns[0] + many);
                let part: Vec<Pos2> = (*from..=to).map(|i| points[i % many]).collect();
                paint::line(painter, &part, false, width, ink);
            }
        } else {
            let mut from = 0;
            for to in turns.into_iter().chain([many - 1]) {
                paint::line(painter, &points[from..=to], false, width, ink);
                from = to;
            }
        }
    }
}

/// What stands in front of a row of the settings: a drawing without a tile.
pub type Sign = Icon;

/// The one colour of every icon. Only logos have their own, and what says how something is.
pub const ICON: Color32 = QUIET;

pub fn sign(painter: &Painter, middle: Pos2, icon: Icon, size: f32, ink: Color32) {
    draw(painter, middle, icon, size, 1.5, ink);
}

/// A drawing on a coloured tile.
pub fn badge(painter: &Painter, middle: Pos2, icon: Icon, colour: Color32, size: f32) {
    painter.rect_filled(Rect::from_center_size(middle, Vec2::splat(size)), round(size * 0.27), colour);
    draw(painter, middle, icon, size * 0.62, 1.7, Color32::WHITE);
}

pub fn layout(painter: &Painter, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(words.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(1.0));
    painter.layout_job(job)
}

/// On one line, starting at `at` and centred on its height. Gives back where it is.
pub fn write(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(at.x, motion::near(painter.ctx(), at.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// The same on up to that many lines. Gives back how much higher it starts then, which goes for what's above it too.
pub fn write_on(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, rows: usize, ink: Color32) -> f32 {
    let mut job = LayoutJob::simple(words.to_owned(), font, ink, wide.max(1.0));
    job.wrap.max_rows = rows;
    let galley = painter.layout_job(job);
    let one = galley.rows.first().map_or(0.0, |row| row.height());
    let more = (galley.size().y - one).max(0.0) / 2.0;
    painter.galley(pos2(at.x, motion::near(painter.ctx(), at.y - one / 2.0 - more)), galley, ink);
    more
}

/// The same, ending there.
pub fn write_to(painter: &Painter, end: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), end.x - galley.size().x), motion::near(painter.ctx(), end.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

pub fn write_mid(painter: &Painter, middle: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), middle.x - galley.size().x / 2.0), motion::near(painter.ctx(), middle.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// A code, its letters apart.
pub fn spaced(painter: &Painter, code: &str, size: f32, apart: f32, ink: Color32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.append(code, 0.0, egui::TextFormat { font_id: bold(size), extra_letter_spacing: apart, color: ink, ..Default::default() });
    painter.layout_job(job)
}

/// A code that starts at `at` and is centred on it. When it becomes another one, its characters roll over one after the other.
pub fn rolling(painter: &Painter, id: Id, at: Pos2, code: &str, size: f32, apart: f32, ink: Color32) {
    #[derive(Clone)]
    struct Shown {
        now: String,
        was: String,
        at: f64,
    }
    const LATER: f32 = 0.025;
    let ctx = painter.ctx();
    let time = ctx.input(|i| i.time);
    let mut shown = ctx.data(|d| d.get_temp::<Shown>(id)).unwrap_or_else(|| Shown { now: code.into(), was: String::new(), at: time });
    if shown.now != code {
        // Not if it was out of sight in between.
        if time - shown.at < 1.5 {
            motion::begin(ctx, id);
        }
        shown.was = std::mem::replace(&mut shown.now, code.into());
    }
    shown.at = time;
    let gone = motion::run(ctx, id, motion::SMOOTH + LATER * code.chars().count() as f32);
    let top = |galley: &egui::Galley| motion::near(ctx, at.y - galley.size().y / 2.0);
    let left = motion::near(ctx, at.x);
    match gone {
        None => {
            let galley = spaced(painter, code, size, apart, ink);
            painter.galley(pos2(left, top(&galley)), galley, ink);
        }
        Some(gone) => {
            for (text, leaving) in [(&shown.was, true), (&shown.now, false)] {
                let mut before = String::new();
                for (n, one) in text.chars().enumerate() {
                    let part = motion::ease((gone - LATER * n as f32) / motion::SMOOTH);
                    // There's no gap after the last one.
                    let x = if before.is_empty() { 0.0 } else { spaced(painter, &before, size, apart, ink).size().x + apart };
                    before.push(one);
                    let galley = spaced(painter, &one.to_string(), size, apart, ink);
                    let (there, off) = if leaving { ((1.0 - 2.2 * part).max(0.0), -part) } else { (part, 1.0 - part) };
                    let mut painter = painter.clone();
                    painter.multiply_opacity(there);
                    painter.galley(pos2(left + x, top(&galley) + off * size * 0.55), galley, ink);
                }
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, shown));
}

/// Whether it's pointed at or has the keyboard, from 0 to 1.
pub fn near(ctx: &egui::Context, answer: &Response) -> f32 {
    motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// The highlight behind something, growing from its middle.
pub fn glow(painter: &Painter, rect: Rect, radius: f32, strong: u8, at: f32) {
    if at > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.94 + 0.06 * at, 0.84 + 0.16 * at));
        painter.rect_filled(grown, round(radius), white(strong).gamma_multiply(at));
    }
}

/// For whoever uses the keyboard.
pub fn focused(painter: &Painter, rect: Rect, radius: f32, answer: &Response) {
    if answer.has_focus() {
        painter.rect_stroke(rect, round(radius), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
}

pub fn press(ui: &egui::Ui, rect: Rect, id: Id, says: &str) -> Response {
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    answer
}

/// A small button that's only a drawing.
pub fn icon_button(ui: &egui::Ui, middle: Pos2, size: f32, icon: Icon, says: &str) -> Response {
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let answer = press(ui, rect, Id::unique(("icon button", says)), says);
    let lit = near(ui.ctx(), &answer);
    glow(ui.painter(), rect, 8.0, 20, lit);
    focused(ui.painter(), rect, 8.0, &answer);
    draw(ui.painter(), middle, icon, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
    answer
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one that's meant to be pressed.
    Main,
    Quiet,
    /// It takes something away.
    Danger,
}

/// A button with words, and maybe a drawing in front, filling `rect`.
pub fn button(ui: &egui::Ui, rect: Rect, id: Id, words: &str, icon: Option<Icon>, kind: Kind, can: bool) -> bool {
    let answer = ui.interact(rect, id, if can { Sense::click() } else { Sense::hover() });
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let ready = motion::turn(ctx, id.with("ready"), can, motion::QUICK);
    let lit = if can { near(ctx, &answer) } else { 0.0 };
    let down = motion::turn(ctx, id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    let (fill, ink) = match kind {
        Kind::Main => (white(22).lerp_to_gamma(TEXT.lerp_to_gamma(Color32::from_rgb(0xD8, 0xDB, 0xDE), lit), ready), white(90).lerp_to_gamma(look::PANEL, ready)),
        Kind::Quiet => (white((26.0 + 14.0 * lit) as u8), TEXT),
        Kind::Danger => (RED.gamma_multiply(0.16 + 0.1 * lit), WARM),
    };
    let rect = rect.shrink(down);
    painter.rect_filled(rect, round(rect.height() / 2.0), fill);
    focused(painter, rect.expand(2.0), rect.height() / 2.0 + 2.0, &answer);
    let galley = layout(painter, words, bold(13.5), rect.width() - 16.0, ink);
    let before = if icon.is_some() { 22.0 } else { 0.0 };
    let start = rect.center().x - (galley.size().x + before) / 2.0;
    if let Some(icon) = icon {
        draw(painter, pos2(start + 7.5, rect.center().y), icon, 16.0, 1.8, ink);
    }
    painter.galley(pos2(motion::near(ctx, start + before), motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, ink);
    answer.clicked()
}

/// How wide a button has to be for these words.
pub fn button_width(ui: &egui::Ui, words: &str, icon: bool) -> f32 {
    layout(ui.painter(), words, bold(13.5), f32::INFINITY, TEXT).size().x + if icon { 22.0 + 28.0 } else { 34.0 }
}

pub fn toggle(ui: &egui::Ui, middle: Pos2, id: Id, on: bool) {
    let at = motion::turn(ui.ctx(), id.with("on"), on, motion::QUICK);
    let track = Rect::from_center_size(middle, vec2(34.0, 20.0));
    ui.painter().rect_filled(track, round(10.0), white(38).lerp_to_gamma(BLUE, at));
    // The knob stretches a little on its way.
    let long = 16.0 + 5.0 * 4.0 * at * (1.0 - at);
    let knob = pos2(egui::lerp(track.min.x + 2.0 + long / 2.0..=track.max.x - 2.0 - long / 2.0, at), middle.y);
    ui.painter().rect_filled(Rect::from_center_size(knob, vec2(long, 16.0)), round(8.0), Color32::WHITE);
}

/// How much of its half minute a code has left, going round. The last seconds are in another colour.
pub fn ring(painter: &Painter, middle: Pos2, size: f32, id: Id, left: f32, ink: Color32) {
    let radius = size * 0.4;
    paint::circle(painter, middle, radius, size * 0.13, white(36));
    let part = motion::follow(painter.ctx(), id.with("ring"), left / 30.0, motion::SMOOTH);
    if part > 0.01 {
        paint::line(painter, &paint::arc(middle, radius, 0.0, part.min(0.999)), false, size * 0.13, ink);
    }
}

pub fn time_colour(left: u64) -> Color32 {
    match left {
        0..=4 => RED,
        5..=8 => AMBER,
        _ => GREEN,
    }
}

/// Something that's going on.
pub fn spinner(ui: &egui::Ui, middle: Pos2, size: f32, ink: Color32) {
    let radius = size * 0.4;
    paint::circle(ui.painter(), middle, radius, size * 0.12, white(34));
    let turn = if motion::calm() { 0.0 } else { (ui.input(|i| i.time) * 1.1).fract() as f32 };
    paint::line(ui.painter(), &paint::arc(middle, radius, turn, turn + 0.3), false, size * 0.12, ink);
    if !motion::calm() {
        ui.ctx().request_repaint_after(motion::BEAT);
    }
}

/// Fills a rounded box with a picture, cutting off what doesn't fit its shape.
pub fn cover(painter: &Painter, rect: Rect, radius: CornerRadius, picture: &TextureHandle, ink: Color32) {
    let (have, want) = (picture.resolution_vec2(), rect.size());
    let scale = (want.x / have.x).max(want.y / have.y);
    let part = want / (have * scale);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
    painter.add(RectShape::filled(rect, radius, ink).with_texture(picture.id(), uv));
}

/// The same for something that's wider than high, with more of its top than of its bottom.
pub fn cover_top(painter: &Painter, rect: Rect, picture: &TextureHandle) {
    let (have, want) = (picture.resolution_vec2(), rect.size());
    let part = want / (have * (want.x / have.x).max(want.y / have.y));
    let uv = Rect::from_min_size(((Vec2::splat(1.0) - part) * vec2(0.5, 0.15)).to_pos2(), part);
    painter.add(RectShape::filled(rect, CornerRadius::ZERO, Color32::WHITE).with_texture(picture.id(), uv));
}

/// Six stars for a password, ending there. The font has none.
pub fn stars(painter: &Painter, end: Pos2, ink: Color32) {
    for at in 0..6 {
        let middle = end - vec2(4.5 + at as f32 * 10.0, 0.0);
        for turn in 0..3 {
            let way = Vec2::angled((turn as f32 * 60.0 + 30.0).to_radians()) * 3.4;
            paint::line(painter, &[middle - way, middle + way], false, 1.5, ink);
        }
    }
}

/// The first letter of a name on a tile of its colour.
pub fn letter(painter: &Painter, rect: Rect, radius: f32, name: &str, colour: Color32) {
    painter.rect_filled(rect, round(radius), look::PANEL.lerp_to_gamma(colour, 0.42));
    let first = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string();
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, first, bold(rect.width() * 0.44), colour.lerp_to_gamma(Color32::WHITE, 0.62));
}

pub fn own_colour(name: &str) -> Color32 {
    const ALL: [Color32; 7] = [VIOLET, BLUE, ORANGE, LEAF, PINK, Color32::from_rgb(0x2F, 0xA8, 0xB5), Color32::from_rgb(0xE0, 0x6A, 0x3C)];
    ALL[name.bytes().map(usize::from).sum::<usize>() % ALL.len()]
}

/// The edge of something that isn't there yet.
pub fn dashed(painter: &Painter, rect: Rect, radius: f32, ink: Color32) {
    let mut edge = Vec::new();
    for (corner, from) in [(vec2(1.0, 0.0), 0.0f32), (vec2(1.0, 1.0), 90.0), (vec2(0.0, 1.0), 180.0), (vec2(0.0, 0.0), 270.0)] {
        let inner = rect.shrink(radius);
        let at = inner.min + inner.size() * corner;
        edge.extend((0..=8).map(|i| (from + i as f32 * 11.25).to_radians()).map(|turn| at + vec2(turn.sin(), -turn.cos()) * radius));
    }
    edge.push(edge[0]);
    painter.extend(egui::Shape::dashed_line(&edge, Stroke::new(1.4, ink), 4.4, 3.4));
}

/// Lights up the corner of a card in this colour, and lets it run out towards the other.
pub fn tint(ctx: &egui::Context, colour: Color32) -> TextureHandle {
    let id = Id::unique(("tint", colour.to_array()));
    if let Some(made) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return made;
    }
    const WIDE: usize = 96;
    const HIGH: usize = 48;
    let dots = (0..WIDE * HIGH).map(|i| {
        let (x, y) = ((i % WIDE) as f32 / (WIDE - 1) as f32 / 1.2, (i / WIDE) as f32 / (HIGH - 1) as f32 / 1.7);
        let far = x.hypot(y);
        let strong = if far < 0.62 { egui::lerp(0.80..=0.28, far / 0.62) } else { egui::lerp(0.28..=0.17, ((far - 0.62) / 0.38).min(1.0)) };
        look::PANEL.lerp_to_gamma(colour, strong)
    });
    let made = ctx.load_texture("tint", egui::ColorImage::new([WIDE, HIGH], dots.collect()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}


/// A card in an account's colour.
pub fn coloured(painter: &Painter, rect: Rect, radius: f32, colour: Color32) {
    let texture = tint(painter.ctx(), colour);
    painter.add(RectShape::filled(rect, round(radius), Color32::WHITE).with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    painter.rect_stroke(rect, round(radius), Stroke::new(1.0, white(23)), StrokeKind::Inside);
}

/// The app's own picture: an arrow each way.
pub fn mark(painter: &Painter, middle: Pos2, size: f32) {
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let texture = {
        let id = Id::unique("mark");
        let ctx = painter.ctx();
        ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
            let dots = (0..32).map(|y| Color32::from_rgb(0x32, 0x36, 0x3A).lerp_to_gamma(Color32::from_rgb(0x1E, 0x20, 0x23), y as f32 / 31.0)).collect();
            let made = ctx.load_texture("mark", egui::ColorImage::new([1, 32], dots), egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, made.clone()));
            made
        })
    };
    painter.add(RectShape::filled(rect, round(size * 0.25), Color32::WHITE).with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * (size / 64.0);
    let wide = 5.5 * size / 64.0;
    for (colour, tail, tip, barb) in [(Color32::WHITE, (14.0, 24.0), (50.0, 24.0), (41.0, 15.0)), (VIOLET, (50.0, 40.0), (14.0, 40.0), (23.0, 49.0))] {
        paint::line(painter, &[at(tail.0, tail.1), at(tip.0, tip.1)], false, wide, colour);
        paint::line(painter, &[at(tip.0, tip.1), at(barb.0, barb.1)], false, wide, colour);
    }
}

/// A box to type in, without anything around it. `secret` shows dots.
pub fn typing(ui: &mut egui::Ui, room: Rect, id: Id, text: &mut String, hint: &str, secret: bool) -> Response {
    let hint = egui::RichText::new(hint).font(medium(14.0)).color(QUIET);
    let edit = egui::TextEdit::singleline(text).id(id).password(secret).frame(egui::Frame::NONE).font(medium(14.0)).hint_text(hint).align(egui::Align2::LEFT_CENTER).char_limit(256);
    ui.put(room, edit)
}

/// Pasted into this box, a whole line from a text file or a table comes with its end, which would become a blank that nobody sees among
/// the dots. Gives back whether there was one.
pub fn leave_line_end(ctx: &egui::Context, id: Id) -> bool {
    let mut some = false;
    if ctx.memory(|m| m.has_focus(id)) {
        ctx.input_mut(|i| {
            for event in &mut i.events {
                if let egui::Event::Paste(text) = event {
                    let end = text.trim_end_matches(['\r', '\n']).len();
                    some |= end < text.len();
                    text.truncate(end);
                }
            }
        });
    }
    some
}

/// What was typed isn't kept for undoing once it has been used.
pub fn forget_typing(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(id));
}
