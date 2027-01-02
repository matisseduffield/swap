//! Pictures of the popup without a window: the triangles a frame is made of, filled in by hand the way the graphics card does it.
//!
//! `SWAP_PICTURES=<folder> cargo test pictures -- --ignored` puts one of each scene in that folder. Everything in them is made up.

use super::tests::Screen;
use super::*;
use eframe::{
    egui::{ClippedPrimitive, ImageData, Mesh, TextureId, epaint::Primitive, epaint::textures::TexturesDelta},
    epaint::ClippedShape,
};

/// What the last frame drew, and the pictures and letters it was drawn with.
#[derive(Default)]
pub struct Paper {
    textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)>,
    pub shapes: Vec<ClippedShape>,
}

impl Paper {
    pub fn take(&mut self, mut delta: TexturesDelta, shapes: Vec<ClippedShape>) {
        for (id, changes) in delta.set.drain() {
            for change in changes {
                let ImageData::Color(image) = change.image;
                let Some([left, top]) = change.pos else {
                    self.textures.insert(id, (image.resolution(), image.pixels().to_vec()));
                    continue;
                };
                let (size, dots) = self.textures.get_mut(&id).expect("a part of a texture that isn't there");
                for (y, line) in image.pixels().chunks_exact(image.resolution()[0]).enumerate() {
                    let start = (top + y) * size[0] + left;
                    dots[start..start + line.len()].copy_from_slice(line);
                }
            }
        }
        for id in delta.free.drain() {
            self.textures.remove(&id);
        }
        self.shapes = shapes;
    }

    /// This many points of the frame from the top left, `scale` dots to a point, on a plain colour.
    pub fn draw(&self, ctx: &egui::Context, size: Vec2, scale: f32, back: Color32) -> image::RgbaImage {
        let wide = (size * scale).round();
        let mut out = Sheet { wide: wide.x as usize, high: wide.y as usize, dots: vec![floats(back); wide.x as usize * wide.y as usize] };
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(self.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let clip = Rect::from_min_max((clip_rect.min.to_vec2() * scale).round().to_pos2(), (clip_rect.max.to_vec2() * scale).round().to_pos2());
            out.fill(&mesh, clip, scale, &self.textures[&mesh.texture_id]);
        }
        image::RgbaImage::from_fn(out.wide as u32, out.high as u32, |x, y| image::Rgba(out.dots[y as usize * out.wide + x as usize].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)))
    }
}

fn floats(colour: Color32) -> [f32; 4] {
    colour.to_array().map(|c| f32::from(c) / 255.0)
}

struct Sheet {
    wide: usize,
    high: usize,
    dots: Vec<[f32; 4]>,
}

impl Sheet {
    fn fill(&mut self, mesh: &Mesh, clip: Rect, scale: f32, texture: &([usize; 2], Vec<Color32>)) {
        let clip = clip.intersect(Rect::from_min_size(Pos2::ZERO, vec2(self.wide as f32, self.high as f32)));
        for three in mesh.indices.chunks_exact(3) {
            let mut corners = [0, 1, 2].map(|i| &mesh.vertices[three[i] as usize]);
            let mut at = corners.map(|corner| corner.pos * scale);
            let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let mut area = cross(at[0], at[1], at[2]);
            if area == 0.0 {
                continue;
            }
            if area < 0.0 {
                corners.swap(1, 2);
                at.swap(1, 2);
                area = -area;
            }
            let colours = corners.map(|corner| floats(corner.color));
            let around = Rect::from_points(&at).intersect(clip);
            if !around.is_positive() {
                continue;
            }
            for y in around.top().floor() as usize..(around.bottom().ceil() as usize).min(self.high) {
                for x in around.left().floor() as usize..(around.right().ceil() as usize).min(self.wide) {
                    let middle = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(middle) {
                        continue;
                    }
                    // How much each corner counts. A dot right on the edge of two triangles belongs to only one of them.
                    let part = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
                        let (way, much) = (at[b] - at[a], cross(at[a], at[b], middle));
                        let mine = way.y < 0.0 || (way.y == 0.0 && way.x > 0.0);
                        if much > 0.0 || (much == 0.0 && mine) { much / area } else { -1.0 }
                    });
                    if part.iter().any(|part| *part < 0.0) {
                        continue;
                    }
                    let mix = |of: [f32; 3]| of[0] * part[0] + of[1] * part[1] + of[2] * part[2];
                    let dot = looked_up(texture, mix(corners.map(|c| c.uv.x)), mix(corners.map(|c| c.uv.y)));
                    let ink: [f32; 4] = std::array::from_fn(|i| dot[i] * mix([colours[0][i], colours[1][i], colours[2][i]]));
                    let under = &mut self.dots[y * self.wide + x];
                    *under = std::array::from_fn(|i| ink[i] + under[i] * (1.0 - ink[3]));
                }
            }
        }
    }
}

/// Between the four nearest dots of a texture.
fn looked_up((size, dots): &([usize; 2], Vec<Color32>), u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * size[0] as f32 - 0.5, v * size[1] as f32 - 0.5);
    let dot = |x: f32, y: f32| floats(dots[(y.max(0.0) as usize).min(size[1] - 1) * size[0] + (x.max(0.0) as usize).min(size[0] - 1)]);
    let (left, top) = (x.floor(), y.floor());
    let (right, down) = (x - left, y - top);
    let four = [(dot(left, top), (1.0 - right) * (1.0 - down)), (dot(left + 1.0, top), right * (1.0 - down)), (dot(left, top + 1.0), (1.0 - right) * down), (dot(left + 1.0, top + 1.0), right * down)];
    std::array::from_fn(|i| four.iter().map(|(dot, part)| dot[i] * part).sum())
}

const WALL: Color32 = Color32::from_rgb(0x4A, 0x45, 0x66);

#[test]
#[ignore = "only when pictures are wanted"]
fn pictures_of_a_full_trade() {
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("full trade {name}.png"))).unwrap();
    let mut screen = Screen::new(super::tests::accounts(11), 2.0);
    screen.full();
    screen.confirmations();
    screen.point(pos2(840.0, 100.0));
    screen.wait(0.4);
    save("top", &screen);
    screen.point(screen.places("Night opal")[0]);
    screen.wait(0.4);
    save("pointed", &screen);
    screen.scroll(-300.0);
    screen.wait(0.6);
    screen.point(pos2(840.0, 100.0));
    screen.wait(0.4);
    save("further down", &screen);
    let mask = screen.places("Fern mask").into_iter().rev().find(|at| at.x > 640.0).unwrap();
    screen.point(mask);
    screen.wait(0.4);
    save("long type", &screen);
    let mut screen = Screen::new(super::tests::accounts(11), 2.0);
    screen.gift();
    screen.confirmations();
    save("for nothing", &screen);
    let mut screen = Screen::new(super::tests::accounts(11), 2.0);
    let site = screen.cards("https://steamcommunity.com/id/lowtide\"");
    for at in ["itemclasshover/2923300/61", "economy/image/key"] {
        site.upset(swap::pretend::Upset { at, done: false, instead: Err(swap::web::Silence) });
    }
    screen.confirmations();
    save("missing", &screen);
    let mut screen = Screen::new(super::tests::accounts(11), 2.0);
    screen.cards("https://steamcommunity.com/id/lowtide\"");
    screen.confirmations();
    screen.point(screen.place("Keeper"));
    screen.wait(0.4);
    save("a card", &screen);
    // As it is before the names are there.
    screen.app.waiting.abouts.retain(|(game, class, _), _| *game == 753 && *class < 52);
    screen.point(pos2(840.0, 100.0));
    screen.wait(0.6);
    save("loading", &screen);
}

/// `SWAP_PICTURES=<folder> cargo test pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn pictures() {
    use super::tests::accounts;
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let popup = |menu: bool| {
        let mut screen = Screen::new(accounts(11), 2.0);
        screen.open(menu);
        screen
    };
    let window = |section: Section| {
        let mut screen = Screen::new(accounts(11), 2.0);
        screen.settings(section);
        screen
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = popup(false);
            for (name, stage) in [("found", renew::Stage::Found), ("getting", renew::Stage::Getting(62)), ("trouble", renew::Stage::Trouble("No internet".into())), ("done", renew::Stage::Done)] {
                tests::found(&screen, stage);
                for page in [Page::Main, Page::News] {
                    screen.app.page = page;
                    screen.wait(0.6);
                    save(&format!("update {name} {page:?}"), &screen);
                }
            }
            tests::found(&screen, renew::Stage::Found);
            screen.app.updates.not_now();
            screen.open(true);
            save("update menu", &screen);
            tests::found(&screen, renew::Stage::Found);
            screen.app.lock_up();
            screen.open(false);
            save("update locked", &screen);
            let screen = window(Section::About);
            save("update off", &screen);
            let mut screen = screen;
            tests::found(&screen, renew::Stage::Found);
            screen.wait(0.6);
            save("update about", &screen);
        });
        s.spawn(|| {
            let mut screen = popup(false);
            save("a1 popup", &screen);
            screen.point(screen.place("Lowtide"));
            save("a2 pointed at", &screen);
            screen.press("Recent");
            save("a3 sort", &screen);
            screen.key(Key::Escape);
            screen.write("o");
            save("a4 search", &screen);
            screen.write("zz");
            save("a5 no match", &screen);
        });
        s.spawn(|| {
            let mut screen = popup(true);
            screen.point(screen.place("Settings"));
            save("b1 menu", &screen);
            let mut screen = popup(false);
            screen.app.halt = Some(("a3".into(), Halt::Failed(Fail::WrongPassword)));
            screen.wait(0.5);
            save("b2 wrong", &screen);
            screen.app.halt = Some(("a2".into(), Halt::Playing("Orbiter".into())));
            screen.wait(0.5);
            save("b3 playing", &screen);
            screen.app.halt = None;
            let (_send, news) = mpsc::channel();
            screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Password, stop: Arc::default(), news });
            screen.wait(0.6);
            save("b4 going", &screen);
            screen.app.run = None;
            screen.app.lock_up();
            screen.wait(0.5);
            save("b5 locked", &screen);
            let mut screen = Screen::new(Vec::new(), 2.0);
            screen.open(false);
            save("b6 nobody", &screen);
            let mut screen = Screen::new(accounts(1), 2.0);
            screen.open(false);
            save("b7 alone", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Accounts);
            save("c1 signed in", &screen);
            screen.press("Hollowpine");
            save("c2 account", &screen);
            screen.press("Remove");
            save("c3 advanced", &screen);
            screen.press("Kestrel");
            save("c4 on a phone", &screen);
            screen.press("Password");
            save("c5 edit", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Accounts);
            screen.press("Add account");
            save("d1 adding", &screen);
            screen.press("On this PC");
            save("d2 here", &screen);
            screen.key(Key::Escape);
            screen.press("Type it in");
            save("d3 typing", &screen);
            let mut screen = window(Section::Accounts);
            screen.app.prefs.sort = Sort::Mine;
            screen.wait(0.4);
            let from = screen.place("Lowtide");
            screen.point(from);
            screen.button(from, true);
            for step in 1..=10 {
                screen.frame(vec![egui::Event::PointerMoved(from + vec2(0.0, 8.0 * step as f32))]);
            }
            screen.wait(0.4);
            save("d4 moving", &screen);
        });
        s.spawn(|| {
            let mut screen = popup(false);
            save("f0 popup", &screen);
            screen.confirmations();
            save("f1 trade", &screen);
            for (at, name) in ["Harbour cap", "Brass key", "Night opal"].into_iter().enumerate() {
                screen.point(screen.places(name)[0]);
                screen.wait(0.4);
                save(&format!("f2 pointed {at}"), &screen);
            }
            screen.press("Harbour crate");
            screen.settle();
            save("f3 sale", &screen);
            screen.press("Web API key");
            save("f4 key", &screen);
            screen.press("Approve all");
            save("f5 all of them", &screen);
            screen.press("Northwind");
            screen.wait(0.4);
            save("f6 whose", &screen);
            screen.key(Key::Escape);
            screen.press("Blue longboard");
            screen.settle();
            screen.press("Approve");
            save("f7 approved", &screen);
            screen.app.close();
            screen.app.waiting.calm = None;
            screen.open(false);
            screen.settle();
            save("n1 counted", &screen);
            let at = screen.place("Confirmations");
            screen.point(at);
            screen.wait(0.4);
            save("n2 counted and pointed at", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Accounts);
            screen.press("Hollowpine");
            save("g1 account", &screen);
            screen.row();
            save("g3 nothing back", &screen);
            screen.of("Lowtide");
            save("g4 set up", &screen);
            screen.of("Moonmoth");
            save("g5 none", &screen);
        });
        s.spawn(|| {
            // As much as it ever gets: long names, long lists and big trades.
            let mut screen = window(Section::Accounts);
            screen.fill();
            screen.press("Hollowpine");
            screen.row();
            screen.settle();
            save("h1 full", &screen);
            let names: Vec<_> = screen.places("Fern mask").into_iter().filter(|at| at.x > 394.0).collect();
            for (at, place) in [names[0], names[5], names[10]].into_iter().enumerate() {
                screen.point(place);
                screen.wait(0.4);
                save(&format!("h2 pointed {at}"), &screen);
            }
            screen.press("Approve all");
            screen.wait(0.3);
            save("h4 all", &screen);
            screen.press("Cancel");
            screen.point(screen.place("Approve") - vec2(0.0, 150.0));
            for _ in 0..12 {
                screen.scroll(-420.0);
            }
            save("h3 further", &screen);
        });
    });
}

/// The settings, page by page: `SWAP_PICTURES=<folder> cargo test settings_pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn settings_pictures() {
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let window = |section: Section| {
        let mut screen = Screen::new(some_kept(), 2.0);
        screen.settings(section);
        screen
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = window(Section::Accounts);
            save("s1 signed in", &screen);
            screen.press("Lowtide");
            save("s2 account", &screen);
            screen.press("Remove");
            save("s3 remove", &screen);
            screen.press("Kestrel");
            screen.press("Remove");
            save("s4 remove, nothing at risk", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Accounts);
            screen.press("Add account");
            save("s5 add", &screen);
            screen.settings(Section::Confirmations);
            save("s6 confirmations", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::General);
            save("e1 general", &screen);
            screen.press("Shortcut");
            save("e7 listening", &screen);
            screen.key(Key::Escape);
            screen.app.prefs.shortcut = Some((3, 0x53));
            screen.press("Switching");
            save("e8 switching", &screen);
            screen.press("Library");
            save("e9 switching changed", &screen);
            screen.press("General");
            save("e10 shortcut", &screen);
            screen.press("Security");
            save("e3 security", &screen);
            screen.press("Hide codes until pointed at");
            save("e11 security changed", &screen);
            screen.press("Master password");
            save("e4 password", &screen);
            screen.press("About");
            save("e5 about", &screen);
            screen.app.lock_up();
            screen.wait(0.5);
            save("e6 locked", &screen);
        });
    });
}

#[test]
#[ignore = "only when pictures are wanted"]
fn nicknames() {
    use super::tests::nicknamed;
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut screen = Screen::new(nicknamed(), 2.0);
    screen.open(false);
    save("n1 popup", &screen);
    let mut screen = Screen::new(nicknamed(), 2.0);
    screen.settings(Section::Accounts);
    save("n2 signed in", &screen);
    screen.press("Trading");
    save("n3 account", &screen);
    save("n8 advanced", &screen);
    screen.press("Password");
    save("n4 edit", &screen);
    let mut screen = Screen::new(nicknamed(), 2.0);
    screen.settings(Section::Accounts);
    screen.press("Moonmoth");
    save("n5 none", &screen);
    let name = screen.texts.iter().filter(|(t, _)| t == "Moonmoth").last().unwrap().1.center();
    screen.click(name);
    save("n6 empty box", &screen);
    screen.write("Old one");
    save("n7 typing", &screen);
}

/// The longest names there can be, everywhere a name is written.
#[test]
#[ignore = "only when pictures are wanted"]
fn long_names() {
    use super::tests::accounts;
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let long = |many: usize| {
        let mut all = accounts(many);
        for (at, account) in all.iter_mut().enumerate() {
            account.name = if at % 2 == 0 { "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW".into() } else { "The Moth Of Hollowpine, Wide Awak".into() };
            if at > 6 {
                (account.name, account.persona) = (String::new(), "Bartholomew Of The Lowtide Ferns".into());
                account.login = format!("{at}bartholomew_the_exceptionally_longwinded_trader_of_hollowpine");
            }
        }
        all
    };
    let mut screen = Screen::new(long(11), 2.0);
    screen.open(false);
    screen.point(pos2(170.0, 340.0));
    save("l1 popup", &screen);
    screen.app.halt = Some(("a3".into(), Halt::Failed(Fail::Other("Steam said something very long that nobody expected to be this long".into()))));
    screen.wait(0.5);
    save("l2 wrong", &screen);
    screen.app.halt = Some(("a2".into(), Halt::Playing("The Overgrown Lighthouse Keeper: Definitive Anniversary Edition".into())));
    screen.wait(0.5);
    save("l3 playing", &screen);
    screen.app.halt = None;
    let (_send, news) = mpsc::channel();
    screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Phone, stop: Arc::default(), news });
    screen.wait(0.6);
    save("l4 going", &screen);
    for many in [2, 3] {
        let mut screen = Screen::new(long(many), 2.0);
        screen.open(false);
        screen.press("Recent");
        save(&format!("l5 sorting {many}"), &screen);
    }
    let mut screen = Screen::new(long(11), 2.0);
    screen.settings(Section::Accounts);
    save("l6 signed in", &screen);
    let press = |screen: &mut Screen, id: &str| {
        let form = screen.app.account(id).unwrap().title().to_owned();
        screen.app.settings.as_mut().unwrap().view = settings::View::Show(Some(id.into()));
        screen.wait(0.5);
        assert!(screen.app.account(id).unwrap().title() == form);
    };
    press(&mut screen, "a1");
    save("l7 other", &screen);
    screen.press("Remove");
    save("l8 remove", &screen);
    screen.app.halt = Some(("a1".into(), Halt::Playing("The Overgrown Lighthouse Keeper: Definitive Anniversary Edition".into())));
    screen.wait(0.5);
    screen.app.settings.as_mut().unwrap().view = settings::View::Show(Some("a8".into()));
    screen.wait(0.5);
    save("l9 long login", &screen);
    screen.app.halt = Some(("a8".into(), Halt::Playing("The Overgrown Lighthouse Keeper: Definitive Anniversary Edition".into())));
    screen.wait(0.5);
    save("l10 halted", &screen);
    screen.press("Password");
    save("l11 edit", &screen);
    screen.press("Confirmations");
    screen.settle();
    save("l12 confirmations", &screen);
    let who = screen.app.waiting.who().to_owned();
    screen.click(pos2(260.0, 30.0));
    save(&format!("l13 whose {who}"), &screen);
}

/// A few frames of everything that moves.
#[test]
#[ignore = "only when pictures are wanted"]
fn moving() {
    use super::tests::accounts;
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: String, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let film = |name: &str, screen: &mut Screen, stops: &[usize]| {
        let mut at = 0;
        for stop in stops {
            for _ in at..*stop {
                screen.frame(Vec::new());
            }
            at = *stop;
            save(format!("{name} {stop:02}"), screen);
        }
        screen.wait(0.6);
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = Screen::new(accounts(11), 2.0);
            screen.open(false);
            motion::begin(&screen.ctx, opening());
            motion::begin(&screen.ctx, rows_in());
            film("m1 opening", &mut screen, &[2, 6, 10, 18]);
            screen.app.sort_by(Sort::Name);
            film("m2 sorting", &mut screen, &[3, 6, 10, 18]);
            screen.app.frozen = Some(super::tests::NOW + 30);
            film("m3 code", &mut screen, &[3, 7, 11, 24]);
            let (send, news) = mpsc::channel();
            screen.app.run = Some(Run { id: "a2".into(), title: "Lowtide".into(), stage: Stage::Password, stop: Arc::default(), news });
            film("m4 going", &mut screen, &[2, 5, 9, 18]);
            send.send(News::Done(Ok(Some(100_200_302)))).unwrap();
            film("m5 arrived", &mut screen, &[2, 6, 12, 30]);
        });
        s.spawn(|| {
            let mut screen = Screen::new(accounts(11), 2.0);
            screen.settings(Section::General);
            screen.press("Sounds");
            save("m6 sounds".into(), &screen);
            screen.press("Confirmations");
            for _ in 0..200 {
                if !screen.app.waiting.busy() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
                screen.frame(Vec::new());
            }
            screen.wait(1.0);
            let id = screen.app.waiting.who().to_owned();
            screen.click(screen.place("Approve"));
            save(format!("m7 {id} approved"), &screen);
        });
    });
}

/// `SWAP_PICTURES=<folder> cargo test pictures_of_the_card -- --ignored`: the card by the clock, and its switch.
#[test]
#[ignore = "only when pictures are wanted"]
fn pictures_of_the_card() {
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let items = std::env::var_os("SWAP_ITEMS").map_or(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steam/items"), PathBuf::from);
    let art = |name: &str| image::open(items.join(format!("{name}.png"))).ok().map(|picture| Arc::new(picture.into_rgba8()));
    let side = |all: &[&str]| card::Side { many: all.len(), first: all.iter().take(card::BESIDE).map(|name| art(name)).collect() };
    let trade = |face: Option<&str>, give: &[&str], get: &[&str]| card::Look {
        name: "Quarry".into(), title: "Trade with Quarry".into(), under: "To confirm on Northwind".into(), careful: false, picture: face.and_then(art), is_face: true,
        colour: own_colour("Quarry"), mark: card::Mark::Icon(Icon::Swap, VIOLET), sides: Some([side(give), side(get)]),
    };
    let plain = |title: &str, under: &str, careful, picture, is_face, mark| card::Look { name: "Northwind".into(), title: title.into(), under: under.into(), careful, picture, is_face, colour: VIOLET, mark, sides: None };
    let all = [
        ("trade", trade(Some("ember"), &["cap", "key"], &["gem", "mask", "board", "crate", "key"])),
        ("one for one", trade(None, &["cap"], &["gem"])),
        ("many", trade(Some("ember"), &["cap"; 40], &["gem", "mask", "board"])),
        ("nothing back", trade(Some("ember"), &["cap", "key", "gem"], &[])),
        ("gift", trade(Some("ember"), &[], &["gem"])),
        ("no pictures", trade(None, &["none", "none"], &["none"])),
        ("unread", card::Look { sides: None, ..trade(Some("ember"), &[], &[]) }),
        ("sale", plain("Blue longboard (Minimal Wear) with a long name", "Selling for $11.75", false, art("board"), false, card::Mark::Icon(Icon::Tag, BLUE))),
        ("three", plain("3 to confirm", "1 trade and 2 sales", false, art("moth"), true, card::Mark::Many(3))),
        ("three, no face", plain("120 to confirm", "One is about your account", true, None, true, card::Mark::Many(120))),
        ("key", plain("Web API key", "Only if you asked for it", true, None, false, card::Mark::Icon(Icon::Key, ORANGE))),
    ];
    for (name, look) in all {
        for pointed in [false, true] {
            let whole = look.size() + Vec2::splat(2.0 * ROOM);
            let ctx = egui::Context::default();
            look::style(&ctx);
            let mut paper = Paper::default();
            for n in 0..40 {
                let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, whole)), time: Some(f64::from(n) / 60.0), ..Default::default() };
                input.viewports.entry(input.viewport_id).or_default().native_pixels_per_point = Some(3.0);
                if pointed {
                    input.events.push(egui::Event::PointerMoved(whole.to_pos2() * 0.5));
                }
                let out = ctx.run_ui(input, |ui| _ = card::draw(ui, Rect::from_min_size(Pos2::ZERO, whole).shrink(ROOM), &look));
                paper.take(out.textures_delta, out.shapes);
            }
            paper.draw(&ctx, whole, 3.0, WALL).save(folder.join(format!("card {name}{}.png", if pointed { " pointed" } else { "" }))).unwrap();
        }
    }
    let mut screen = Screen::new(super::tests::accounts(11), 2.0);
    screen.confirmations();
    screen.press("Notify me");
    screen.wait(0.5);
    screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join("card switch.png")).unwrap();
}

/// Whoever has a recovery code here, says it's elsewhere, or has none.
#[cfg(test)]
pub fn some_kept() -> Vec<Account> {
    let mut all = super::tests::accounts(11);
    for at in [1, 3, 6, 7, 9, 10] {
        all[at].recovery = Secret::new("R00000");
    }
    all[8].elsewhere = true;
    all
}

#[test]
#[ignore = "only when pictures are wanted"]
fn pictures_of_recovery_codes() {
    use settings::Section;
    let folder = PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("recovery {name}.png"))).unwrap();
    let page = |who: &str| {
        let mut screen = Screen::new(some_kept(), 2.0);
        screen.settings(Section::Accounts);
        screen.press(who);
        screen
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = page("Lowtide");
            save("1 missing", &screen);
            screen.press("Recovery code");
            save("2 empty", &screen);
            for one in ["1", "2", "3"] {
                screen.write(one);
            }
            save("3 typing", &screen);
            screen.write("4");
            screen.write("5");
            save("3b whole", &screen);
            screen.press("Save");
            save("4 saved", &screen);
        });
        s.spawn(|| {
            let mut screen = page("Hollowpine");
            save("5 kept", &screen);
            let at = screen.place("Remove");
            screen.point(at);
            screen.button(at, true);
            screen.button(at, false);
            for n in 1..=4 {
                screen.wait(0.05);
                save(&format!("6 opening {n}"), &screen);
            }
            screen.wait(0.5);
            save("6 the only copy", &screen);
        });
        s.spawn(|| {
            let mut screen = page("Lowtide");
            screen.press("Remove");
            screen.wait(0.5);
            save("7 locked out", &screen);
            screen.press("Add");
            save("8 from there", &screen);
        });
        s.spawn(|| {
            let mut screen = page("Dustline");
            save("9 elsewhere", &screen);
            screen.press("Recovery");
            save("10 elsewhere page", &screen);
            let mut screen = page("Lowtide");
            screen.press("Password");
            screen.press("My phone");
            screen.press("Save");
            save("11 back to the phone", &screen);
            let mut screen = page("Hollowpine");
            screen.press("Recovery code");
            save("12 copied", &screen);
            screen.press("Recovery");
            save("13 another", &screen);
            // On a low screen.
            let mut screen = Screen::new(some_kept(), 2.0);
            screen.high = 448.0;
            screen.settings(Section::Accounts);
            screen.press("Lowtide");
            screen.press("Recovery code");
            save("14 low", &screen);
            // Everyone.
            let mut all = super::tests::accounts(11);
            all[2].favourite = true;
            all[2].name = "A name that's much too long for it".into();
            let mut screen = Screen::new(all, 2.0);
            screen.settings(Section::Accounts);
            screen.press("Hollowpine");
            screen.press("Recovery code");
            save("15 everyone", &screen);
        });
    });
}

/// The card that asks about new versions: `SWAP_PICTURES=<folder> cargo test only_the_question -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_question() {
    use super::tests::accounts;
    use settings::Section;
    let folder = std::path::PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = Screen::new(accounts(11), 2.0);
    s.app.updates.pretend_new();
    s.open(false);
    save("asks", &s);
    s.app.updates.answer(renew::Answer::Itself);
    s.settings(Section::About);
    save("asks about", &s);
}

/// The popup pulled to each of the sizes in SWAP_PULLED, as "304x0 480x500": 0 is as it comes.
#[test]
#[ignore = "only when pictures are wanted"]
fn pulled_pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("SWAP_PICTURES").expect("SWAP_PICTURES says where they go"));
    let scale = std::env::var("SWAP_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(2.0);
    let mut s = Screen::new(super::tests::accounts(11), scale);
    s.open(false);
    s.wait(1.0);
    for (at, size) in std::env::var("SWAP_PULLED").unwrap().split_whitespace().enumerate() {
        let some = |text: &str| text.parse::<f32>().ok().filter(|size| *size > 0.0);
        let (wide, high) = size.split_once('x').unwrap();
        pull::pull_to(some(wide), some(high));
        for _ in 0..if at == 0 { 1 } else { 3 } {
            s.wait(if at == 0 { 1.0 } else { 0.3 });
            s.frame(vec![]);
        }
        clear(&s.paper, &s.ctx, s.size(), scale).save(folder.join(format!("p{at:03}.png"))).unwrap();
    }
}

/// On black and on white, and what's between them is how solid it is.
fn clear(paper: &Paper, ctx: &egui::Context, size: Vec2, scale: f32) -> image::RgbaImage {
    let (dark, light) = (paper.draw(ctx, size, scale, Color32::BLACK), paper.draw(ctx, size, scale, Color32::WHITE));
    image::RgbaImage::from_fn(dark.width(), dark.height(), |x, y| {
        let (on, off) = (dark.get_pixel(x, y).0, light.get_pixel(x, y).0);
        let solid = 255 - (off[1] - on[1].min(off[1]));
        let part = |at: usize| if solid == 0 { 0 } else { (u32::from(on[at]) * 255 / u32::from(solid)).min(255) as u8 };
        image::Rgba([part(0), part(1), part(2), solid])
    })
}
