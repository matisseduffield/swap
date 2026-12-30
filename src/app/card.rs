//! The small card by the clock that says something new waits for a yes. It only tells: pressing it opens Swap at it, and nothing can be
//! answered on the card itself.

use super::*;
use image::RgbaImage;
use swap::{
    confirm::{self, Desk, Inside, Item, Kind as Sort},
    web::Web,
};

const WIDE: f32 = 288.0;
/// Without what's in a trade, and with it.
const LOW: f32 = 72.0;
const HIGH: f32 = 122.0;
/// How many places there are for the items on each side of a trade.
pub const BESIDE: usize = 3;
const THING: f32 = 32.0;
/// How long it's there once someone's there to see it.
const STAYS: Duration = Duration::from_secs(8);

type Picture = Arc<RgbaImage>;

/// Whether a card is still to be shown, or there. It counts as gone once nothing holds on to what it says.
#[derive(Clone)]
pub struct Alive(Arc<AtomicBool>);

impl Alive {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(true)))
    }

    pub fn is(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Held by what's told: gone with it.
struct Until(Alive);

impl Drop for Until {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Relaxed);
    }
}

/// What Steam said about the only one there is.
#[derive(Default)]
pub struct Found {
    pub inside: Option<Inside>,
    pub pictures: HashMap<String, Picture>,
}

/// Looks up what the card shows, waiting for each. What can't be had is left out.
pub fn find(desk: &mut Desk<'_>, site: &dyn Web, items: &[Item]) -> Found {
    let [item] = items else { return Found::default() };
    let inside = if item.kind == Sort::Trade { desk.inside(item).ok() } else { None };
    let mut wanted: Vec<&String> = item.picture.iter().collect();
    if let Some(inside) = inside.as_ref().filter(|inside| inside.whole) {
        wanted.extend([&inside.give, &inside.get].into_iter().flat_map(|side| side.iter().take(shown(side.len())).map(|thing| &thing.picture)));
    }
    let mut pictures = HashMap::new();
    for at in wanted.into_iter().filter(|at| !at.is_empty()) {
        if !pictures.contains_key(at)
            && let Some(picture) = confirm::picture(site, at)
        {
            pictures.insert(at.clone(), Arc::new(picture));
        }
    }
    Found { inside, pictures }
}

/// How many of a side are drawn. If there are more than places, the last place says how many more.
fn shown(many: usize) -> usize {
    if many > BESIDE { BESIDE - 1 } else { many }
}

/// "2 sales and a trade".
pub fn count(items: &[Item]) -> String {
    let some = |kind: Sort, one: &str, more: &str| match items.iter().filter(|item| item.kind == kind).count() {
        0 => None,
        1 => Some(format!("1 {one}")),
        many => Some(format!("{many} {more}")),
    };
    [some(Sort::Trade, "trade", "trades"), some(Sort::Sale, "sale", "sales")].into_iter().flatten().collect::<Vec<_>>().join(" and ")
}

#[derive(Clone)]
pub struct Side {
    pub many: usize,
    /// The first of them, as far as there are pictures.
    pub first: Vec<Option<Picture>>,
}

#[derive(Clone)]
pub enum Mark {
    Icon(Icon, Color32),
    Many(usize),
}

#[derive(Clone)]
pub struct Look {
    /// Who the picture is of.
    pub name: String,
    pub title: String,
    pub under: String,
    /// Whether it's something to be careful about.
    pub careful: bool,
    pub picture: Option<Picture>,
    /// Whether that's of someone, rather than of a thing.
    pub is_face: bool,
    /// For the first letter, if there's no picture of them.
    pub colour: Color32,
    pub mark: Mark,
    /// What's given and what's got, if all of it is known.
    pub sides: Option<[Side; 2]>,
}

pub struct Told {
    pub look: Look,
    pub alive: Alive,
    pub press: Arc<dyn Fn() + Send + Sync>,
}

impl Look {
    pub fn size(&self) -> Vec2 {
        vec2(WIDE, if self.sides.is_some() { HIGH } else { LOW })
    }

    /// For whoever has the screen read out.
    fn says(&self) -> String {
        format!("{}. {}", self.title, self.under)
    }
}

/// Shows them for real.
pub fn on_screen() -> Box<dyn Fn(&str, Option<Told>)> {
    Box::new(|whose, told| match told {
        None => popup::card::take_back(whose),
        Some(Told { look, alive, press, .. }) => {
            // It goes with the last card made of it, or if none ever is.
            let until = Arc::new(Until(alive));
            popup::card::show(whose, move || {
                let (look, press, until) = (look.clone(), press.clone(), until.clone());
                Some(popup::card::Card {
                    says: look.says(),
                    size: look.size(),
                    stays: STAYS,
                    draw: Box::new(move |ui, sheet| {
                        let _until = &until;
                        let pressed = draw(ui, sheet, &look);
                        if pressed == Some(true) {
                            press();
                        }
                        pressed.is_some()
                    }),
                })
            });
        }
    })
}

/// A picture as big as it's shown, made once.
fn picture(painter: &Painter, rect: Rect, radius: f32, picture: &Picture) {
    let ctx = painter.ctx();
    let across = (rect.width() * ctx.pixels_per_point()).round().max(1.0) as u32;
    let id = Id::unique(("on the card", Arc::as_ptr(picture) as usize, across));
    let texture = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let high = (across * picture.height()).div_ceil(picture.width().max(1)).max(1);
        let small = image::imageops::resize(&**picture, across, high, image::imageops::FilterType::Triangle);
        let made = ctx.load_texture("on the card", egui::ColorImage::from_rgba_unmultiplied([across as usize, high as usize], small.as_raw()), egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    cover(painter, rect, round(radius), &texture, Color32::WHITE);
}

/// An item on a tile of its own.
fn thing(painter: &Painter, rect: Rect, radius: f32, item: Option<&Picture>) {
    painter.rect_filled(rect, round(radius), white(16));
    match item {
        Some(item) => picture(painter, rect.shrink(3.0), radius - 3.0, item),
        None => parts::draw(painter, rect.center(), Icon::Tag, rect.width() * 0.45, 1.6, QUIET),
    }
    painter.rect_stroke(rect, round(radius), Stroke::new(1.0, white(16)), egui::StrokeKind::Inside);
}

/// True if it was pressed to see more, false if to put it away.
pub fn draw(ui: &mut egui::Ui, sheet: Rect, look: &Look) -> Option<bool> {
    let (ctx, painter) = (&ui.ctx().clone(), &ui.painter().clone());
    look::sheet(painter, sheet);
    let answer = press(ui, sheet, Id::unique("card"), &look.says());
    // Its cross lies on top of it, and is part of it.
    let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|at| sheet.contains(at));
    let lit = motion::turn(ctx, Id::unique("card pointed at"), over, motion::QUICK);
    glow(painter, sheet.shrink(5.0), 10.0, 13, lit);

    // The same corner for all of them; with a trade's items under it everything's a little closer together.
    let (line, size, left) = if look.sides.is_some() { (sheet.top() + 30.0, 34.0, 14.0) } else { (sheet.center().y, 44.0, 15.0) };
    let tile = Rect::from_min_size(pos2(sheet.left() + left, line - size / 2.0), Vec2::splat(size));
    let radius = size * 0.25;
    match (&look.picture, &look.mark) {
        (Some(face), _) if look.is_face => picture(painter, tile, radius, face),
        (None, _) if look.is_face => letter(painter, tile, radius, &look.name, look.colour),
        (Some(item), _) => thing(painter, tile, radius, Some(item)),
        (None, Mark::Icon(icon, colour)) => badge(painter, tile.center(), *icon, *colour, size),
        (None, Mark::Many(_)) => {}
    }
    let spot = |at: Pos2, colour: Color32| {
        painter.circle_filled(at, 11.0, look::PANEL);
        painter.circle_filled(at, 9.0, colour);
    };
    match look.mark {
        Mark::Many(many) => {
            let at = tile.right_top() + vec2(-3.0, 3.0);
            spot(at, BLUE);
            write_mid(painter, at, &if many > 99 { "99".into() } else { many.to_string() }, bold(11.5), 18.0, Color32::WHITE);
        }
        // The arrows between the two sides say it already, and a drawing on its own needs no other.
        Mark::Icon(icon, colour) if look.sides.is_none() && (look.picture.is_some() || look.is_face) => {
            let at = tile.right_bottom() - vec2(3.0, 3.0);
            spot(at, colour);
            parts::draw(painter, at, icon, 11.0, 2.0, Color32::WHITE);
        }
        Mark::Icon(..) => {}
    }
    let from = tile.right() + if look.sides.is_some() { 11.0 } else { 15.0 };
    let room = sheet.right() - 14.0 - from - 24.0 * lit;
    write(painter, pos2(from, line - 10.0), &look.title, bold(14.5), room, TEXT);
    write(painter, pos2(from, line + 10.0), &look.under, medium(13.0), room, if look.careful { AMBER } else { QUIET });
    if let Some(sides) = &look.sides {
        trade(painter, Rect::from_min_max(pos2(sheet.left() + 10.0, tile.bottom() + 11.0), sheet.max - Vec2::splat(10.0)), sides);
    }

    // Its cross comes when it's pointed at.
    let mut part = ui.new_child(egui::UiBuilder::new().max_rect(sheet));
    part.multiply_opacity(lit);
    let away = icon_button(&part, pos2(sheet.right() - 24.0, line), 26.0, Icon::Cross, "Close").clicked() || answer.secondary_clicked();
    if away { Some(false) } else { answer.clicked().then_some(true) }
}

/// What's given, arrows, and what's got, together in the middle.
fn trade(painter: &Painter, tray: Rect, sides: &[Side; 2]) {
    const APART: f32 = 4.0;
    const MIDDLE: f32 = 42.0;
    const NOTHING: &str = "Nothing";
    painter.rect_filled(tray, round(11.0), white(10));
    let y = tray.center().y;
    let wide = |side: &Side| match side.many.min(BESIDE) {
        0 => layout(painter, NOTHING, bold(13.0), 100.0, AMBER).size().x,
        many => many as f32 * (THING + APART) - APART,
    };
    let [give, get] = sides;
    let start = motion::near(painter.ctx(), tray.center().x - (wide(give) + MIDDLE + wide(get)) / 2.0);
    let side = |side: &Side, left: f32, ink: Color32| {
        if side.many == 0 {
            write(painter, pos2(left, y), NOTHING, bold(13.0), 100.0, ink);
            return;
        }
        let place = |at: usize| Rect::from_min_size(pos2(left + at as f32 * (THING + APART), y - THING / 2.0), Vec2::splat(THING));
        let there = shown(side.many);
        for at in 0..there {
            thing(painter, place(at), 8.0, side.first.get(at).and_then(Option::as_ref));
        }
        if side.many > there {
            painter.rect_filled(place(there), round(8.0), white(16));
            write_mid(painter, place(there).center(), &format!("+{}", side.many - there), bold(12.5), THING, TEXT);
        }
    };
    // Getting nothing is what a thief would want nobody to see.
    side(give, start, QUIET);
    let middle = pos2(start + wide(give) + MIDDLE / 2.0, y);
    painter.circle_filled(middle, 12.0, VIOLET.gamma_multiply(0.24));
    parts::draw(painter, middle, Icon::Swap, 14.0, 1.8, VIOLET.lerp_to_gamma(Color32::WHITE, 0.4));
    side(get, middle.x + MIDDLE / 2.0, AMBER);
}
