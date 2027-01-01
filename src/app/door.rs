//! The lock: choosing the master password the first time, and typing it after that. Nobody else ever fills it in.

use super::*;

/// How high the popup is while it's locked, without its shadow.
pub const HIGH: f32 = 226.0;
pub const HIGH_FIRST: f32 = 288.0;
/// A line under the button takes this much more.
const SAYING: f32 = 18.0;

/// What was in it, its lock, whether that was a copy as the file was damaged, and what Steam knows about them.
type Opened = (Contents, Lock, bool, Option<Local>);

#[derive(Default)]
pub struct Door {
    typed: Zeroizing<String>,
    again: Zeroizing<String>,
    /// Whether a whole line was pasted.
    line: bool,
    /// There's nothing yet to lock.
    pub(super) first: bool,
    /// The copy that's opened because the file itself is gone or broken.
    spare: Option<PathBuf>,
    problem: Option<String>,
    trying: Option<mpsc::Receiver<Result<Opened, OpenError>>>,
    fresh: bool,
}

fn first_box() -> Id {
    Id::unique("door first")
}

fn second_box() -> Id {
    Id::unique("door second")
}

impl Door {
    pub fn at(folder: &Path) -> Self {
        let mut door = Self::default();
        door.start(folder);
        door
    }

    /// Someone's typing, or it's just being opened.
    pub fn in_use(&self) -> bool {
        !self.typed.is_empty() || !self.again.is_empty() || self.trying.is_some()
    }

    #[cfg(test)]
    pub fn trying_is_over(&self) -> bool {
        self.trying.is_none()
    }

    /// Looks at what there is to open.
    pub fn start(&mut self, folder: &Path) {
        let there = std::fs::read(vault::file(folder));
        let good = match &there {
            Ok(bytes) => !vault::is_broken(bytes),
            // Another program has it open for a moment, which says nothing about what's in it.
            Err(why) => matches!(why.raw_os_error(), Some(32 | 33)),
        };
        self.spare = if good { None } else { vault::spares(folder).into_iter().next() };
        self.first = there.is_err_and(|why| why.kind() == std::io::ErrorKind::NotFound) && self.spare.is_none();
        self.fresh = true;
    }

    pub fn forget(&mut self, ctx: &egui::Context) {
        self.typed.zeroize();
        self.again.zeroize();
        self.line = false;
        self.problem = None;
        forget_typing(ctx, first_box());
        forget_typing(ctx, second_box());
    }

    /// A key that's still being made no longer opens it either.
    pub fn shut(&mut self, ctx: &egui::Context) {
        self.trying = None;
        self.forget(ctx);
    }

    pub fn high(&self) -> f32 {
        if self.first {
            HIGH_FIRST
        } else if self.problem.is_some() || self.spare.is_some() {
            HIGH + SAYING
        } else {
            HIGH
        }
    }

    fn ready(&self) -> bool {
        if self.first { self.typed.chars().count() >= vault::SHORTEST && *self.typed == *self.again } else { !self.typed.is_empty() }
    }
}

impl App {
    pub(super) fn draw_door(&mut self, ui: &mut egui::Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let wide = WIDTH - 32.0;
        let left = area.center().x - wide / 2.0;
        let mut y = area.center().y - self.door.high() / 2.0 + 24.0;
        // It shakes its head.
        let shake = motion::run(&ctx, refused(), 0.4).map_or(0.0, |at| (at * 42.0).sin() * 5.0 * (1.0 - at / 0.4));
        mark(ui.painter(), pos2(area.center().x + shake, y + 28.0), 56.0);
        y += 56.0 + 14.0;
        let title = if self.door.first { "Choose a master password" } else { "Swap is locked" };
        write_mid(ui.painter(), pos2(area.center().x, y + 10.0), title, bold(16.0), wide, TEXT);
        y += 20.0 + 16.0;
        let trying = self.door.trying.is_some();
        let fresh = std::mem::take(&mut self.door.fresh);
        let red = self.door.problem.is_some();
        self.door.line |= leave_line_end(&ctx, first_box());
        leave_line_end(&ctx, second_box());
        if fresh {
            // Before it's drawn, or a letter that's as quick as the popup is lost.
            ctx.memory_mut(|m| m.request_focus(first_box()));
        }
        let first = field(ui, Rect::from_min_size(pos2(left, y), vec2(wide, 36.0)), first_box(), &mut self.door.typed, "Master password", red);
        // Asked before the focus goes back, as after that it was never lost.
        let mut enter = first.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
        if ctx.memory(|m| m.focused().is_none()) && !trying {
            first.request_focus();
        }
        let mut typed = first.changed();
        y += 44.0;
        if self.door.first {
            let second = field(ui, Rect::from_min_size(pos2(left, y), vec2(wide, 36.0)), second_box(), &mut self.door.again, "Type it again", false);
            if enter && !self.door.ready() {
                second.request_focus();
                enter = false;
            }
            enter |= second.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
            typed |= second.changed();
            y += 44.0;
        }
        if typed {
            self.door.problem = None;
        }
        let rect = Rect::from_min_size(pos2(left, y), vec2(wide, 36.0));
        let ready = self.door.ready() && !trying;
        let words = if self.door.first { "Done" } else { "Unlock" };
        if trying {
            ui.painter().rect_filled(rect, round(10.0), white(18));
            spinner(ui, rect.center(), 18.0, TEXT);
        } else if door_button(ui, rect, words, ready) || enter && ready {
            self.try_door();
        }
        y += 36.0;
        let count = self.door.typed.chars().count();
        let hint = match &self.door.problem {
            Some(problem) => Some((problem.clone(), WARM)),
            None if self.door.first && count > 0 && count < vault::SHORTEST => Some(("At least 8 characters".into(), QUIET)),
            None if self.door.first && !self.door.again.is_empty() && !self.door.typed.starts_with(&**self.door.again) => Some(("These aren’t the same".into(), WARM)),
            None if self.door.first => Some(("There’s no way in without it".into(), QUIET)),
            None if self.door.spare.is_some() => Some(("Opens the last copy, as the file is damaged".into(), AMBER)),
            None => None,
        };
        if let Some((words, ink)) = hint {
            write_mid(ui.painter(), pos2(area.center().x, y + 15.0), &words, medium(12.5), wide, ink);
        }
    }

    /// Making a key takes a moment on purpose, so it's done on the side.
    fn try_door(&mut self) {
        let password = self.door.typed.clone();
        let older = self.door.line.then(|| with_blank(&password));
        let (first, from) = (self.door.first, self.door.spare.clone().unwrap_or_else(|| vault::file(&self.folder)));
        let (send, receive) = mpsc::channel();
        let (ctx, folder) = (self.ctx.clone(), self.folder.clone());
        self.find_steam();
        let (source, shelf) = (self.source.clone(), self.shelf.clone());
        std::thread::spawn(move || {
            let answer = if first {
                Lock::new(&password).map(|lock| (Contents::default(), lock, false, None)).map_err(OpenError::Io)
            } else {
                let open = |bytes: Vec<u8>| match (vault::open_or_copy(&folder, &bytes, &password), older) {
                    (Err(OpenError::WrongPassword), Some(older)) => vault::open_or_copy(&folder, &bytes, &older),
                    (done, _) => done,
                };
                vault::read(&from).and_then(open).map(|(contents, lock, copy)| {
                    let local = source.and_then(|source| ahead(source, &contents, shelf));
                    (contents, lock, copy, local)
                })
            };
            let _ = send.send(answer);
            ctx.request_repaint();
        });
        self.door.trying = Some(receive);
    }

    pub(super) fn take_door(&mut self) {
        let Some(answer) = self.door.trying.as_ref().and_then(|trying| trying.try_recv().ok()) else { return };
        self.door.trying = None;
        self.door.fresh = true;
        match answer {
            Ok((contents, lock, copy, local)) => {
                let made = self.door.first;
                self.door.forget(&self.ctx);
                self.door.first = false;
                self.unlocked(contents, lock, local);
                if copy {
                    self.say_bad("The file was damaged. This is the last copy");
                }
                if made && !self.change(|_| {}) {
                    // Nothing on disk to unlock the next time.
                    let why = self.toast.take();
                    self.lock_up();
                    self.toast = why;
                }
            }
            Err(why) => {
                self.door.problem = Some(why.to_string());
                self.door.typed.zeroize();
                self.door.line = false;
                forget_typing(&self.ctx, first_box());
                motion::begin(&self.ctx, refused());
                self.sound(Sound::Wrong);
            }
        }
    }
}

/// What Steam knows about them, so that the list is there with its pictures and in its order the first time it's seen. If that takes
/// long, the list comes without.
fn ahead(source: Source, contents: &Contents, shelf: Arc<Mutex<local::Shelf>>) -> Option<Local> {
    let asked = local::asked(&contents.accounts);
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(local::look(&source, &asked, &mut shelf.lock().unwrap_or_else(std::sync::PoisonError::into_inner)));
    });
    receive.recv_timeout(Duration::from_millis(400)).ok()
}

/// Before 0.4.2 the end of a line that was pasted became a blank, also in a password that was chosen like that. Pasted again, that still
/// has to open it.
pub fn with_blank(password: &str) -> Zeroizing<String> {
    // Given its room up front: growing would leave pieces behind.
    let mut out = Zeroizing::new(String::with_capacity(password.len() + 1));
    out.push_str(password);
    out.push(' ');
    out
}

fn refused() -> Id {
    Id::unique("refused")
}

/// A box for a password.
pub fn field(ui: &mut egui::Ui, rect: Rect, id: Id, text: &mut String, hint: &str, red: bool) -> egui::Response {
    let ctx = ui.ctx().clone();
    let on = motion::turn(&ctx, id.with("on"), ctx.memory(|m| m.has_focus(id)), motion::QUICK);
    let bad = motion::turn(&ctx, id.with("bad"), red, motion::QUICK);
    ui.painter().rect_filled(rect, round(10.0), white(13));
    let edge = white(20).lerp_to_gamma(VIOLET, on).lerp_to_gamma(RED, bad);
    ui.painter().rect_stroke(rect, round(10.0), Stroke::new(1.0 + 0.5 * on.max(bad), edge), egui::StrokeKind::Inside);
    draw(ui.painter(), rect.left_center() + vec2(19.0, 0.0), Icon::Lock, 15.0, 1.5, QUIET);
    typing(ui, Rect::from_min_max(rect.min + vec2(36.0, 0.0), rect.max - vec2(10.0, 0.0)), id, text, hint, true)
}

fn door_button(ui: &egui::Ui, rect: Rect, words: &str, can: bool) -> bool {
    let id = Id::unique("door button");
    let answer = ui.interact(rect, id, if can { Sense::click() } else { Sense::hover() });
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, words));
    let ready = motion::turn(ui.ctx(), id.with("ready"), can, motion::QUICK);
    let lit = if can { near(ui.ctx(), &answer) } else { 0.0 };
    let down = motion::turn(ui.ctx(), id.with("down"), answer.is_pointer_button_down_on(), 0.08);
    ui.painter().rect_filled(rect.shrink(down), round(10.0), white(18).lerp_to_gamma(BLUE.lerp_to_gamma(Color32::WHITE, 0.1 * lit), ready));
    focused(ui.painter(), rect.expand(2.0), 12.0, &answer);
    write_mid(ui.painter(), rect.center(), words, bold(13.5), rect.width(), QUIET.lerp_to_gamma(Color32::WHITE, ready));
    answer.clicked()
}
