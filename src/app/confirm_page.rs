//! What Steam wants a yes for, in the settings window: whose and what there is in a column, and everything about one beside it.
//! Steam is only asked while someone is looking at it, and only what's pressed here is answered.

use super::*;
use image::RgbaImage;
use list::part;
use std::{
    collections::HashSet,
    panic::{AssertUnwindSafe, catch_unwind},
};
use swap::{
    confirm::{self, About, Desk, Inside, Item, Kind as Sort, Thing},
    session::{Session, Trouble},
    web::{Net, Web},
};

pub(super) const COLUMN: f32 = 236.0;
const EDGE: f32 = 24.0;
const LABEL: f32 = 32.0;
const LINE: f32 = 54.0;
/// What's above the first card, and the buttons with what's under them.
const TOP: f32 = 94.0;
const FOOT: f32 = 60.0;
/// An item with its name, and how many there are beside each other.
const TILE: f32 = 108.0;
const EACH: usize = 4;
const APART: f32 = 8.0;
const FACT: f32 = 40.0;
/// A second click that came too fast isn't an answer, in seconds.
const CALM: f64 = 0.35;
const LINK: Color32 = Color32::from_rgb(0x7F, 0xB0, 0xFF);

type Which = (u64, u64, u64);
type Site = Arc<dyn Web + Send + Sync>;

/// What's asked of Steam.
enum What {
    List,
    Inside(Item),
    Answer(Vec<Item>, bool),
}

/// What came of it.
enum Word {
    Session(Session),
    List(Result<Vec<Item>, Trouble>),
    Inside(String, Result<Inside, Trouble>),
    Answered(usize, bool, Result<Vec<Item>, Trouble>),
    About(Which, About),
    Picture(String, Arc<RgbaImage>, Option<Color32>),
}

impl What {
    fn ask(&self, desk: &mut Desk<'_>) -> Word {
        match self {
            Self::List => Word::List(desk.list()),
            Self::Inside(item) => Word::Inside(item.id.clone(), desk.inside(item)),
            Self::Answer(items, yes) => Word::Answered(items.len(), *yes, desk.answer(items, *yes)),
        }
    }

    /// It never got to say how it ended.
    fn broken(&self) -> Word {
        let why = || Trouble::Refused("Something went wrong".into());
        match self {
            Self::List => Word::List(Err(why())),
            Self::Inside(item) => Word::Inside(item.id.clone(), Err(why())),
            Self::Answer(items, yes) => Word::Answered(items.len(), *yes, Err(Trouble::Unsure)),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Looking,
    Answering,
}

/// What's known of one account, until it's locked.
#[derive(Default)]
struct Known {
    /// What was asked for whoever had this id before has another one.
    round: u64,
    /// None until Steam has said.
    items: Option<Vec<Item>>,
    insides: HashMap<String, Result<Inside, Trouble>>,
    trouble: Option<Trouble>,
    busy: Option<Busy>,
    session: Option<Session>,
}

pub(super) struct Waiting {
    /// Whose are shown.
    who: String,
    all: HashMap<String, Known>,
    rounds: u64,
    /// The one that's looked into.
    open: Option<String>,
    /// Those that are all approved with one more press.
    sure: Option<Vec<Item>>,
    scroll: f32,
    /// The same for what's beside the list, and for the accounts to choose from.
    page: f32,
    people: f32,
    choosing: bool,
    /// When the page last became another one.
    since: f64,
    abouts: HashMap<Which, About>,
    /// The item that's pointed at. It stays for as long as its card takes to go.
    pointed: Option<Pointed>,
    pictures: HashMap<String, (Arc<RgbaImage>, Option<Color32>)>,
    asked: HashSet<String>,
    /// Whose it is, and which round it's from if that matters.
    tell: mpsc::Sender<(String, Option<u64>, Word)>,
    news: mpsc::Receiver<(String, Option<u64>, Word)>,
    /// The made-up ones, which remember what they were told.
    pub(super) made_up: HashMap<String, Arc<swap::pretend::Pretend>>,
}

impl Default for Waiting {
    fn default() -> Self {
        let (tell, news) = mpsc::channel();
        Self {
            who: String::new(),
            all: HashMap::new(),
            rounds: 0,
            open: None,
            sure: None,
            scroll: 0.0,
            page: 0.0,
            people: 0.0,
            choosing: false,
            since: 0.0,
            abouts: HashMap::new(),
            pointed: None,
            pictures: HashMap::new(),
            asked: HashSet::new(),
            tell,
            news,
            made_up: HashMap::new(),
        }
    }
}

impl Waiting {
    /// Everything but whose were shown, and the made-up sites. Whatever is still on its way no longer arrives.
    pub fn forget(&mut self) {
        *self = Self { who: std::mem::take(&mut self.who), made_up: std::mem::take(&mut self.made_up), ..Self::default() };
    }

    /// Another account goes by this id from now on, or the same with other keys.
    pub fn forget_one(&mut self, id: &str) {
        self.all.remove(id);
        self.made_up.remove(id);
    }

    pub fn answering(&self) -> bool {
        self.all.values().any(|known| known.busy == Some(Busy::Answering))
    }

    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.all.values().any(|known| known.busy.is_some())
    }

    /// How many there are, if that's known.
    pub fn many(&self, id: &str) -> Option<usize> {
        self.all.get(id)?.items.as_ref().map(Vec::len)
    }

    /// Of the account that's shown.
    pub fn shown(&self) -> usize {
        self.items().len()
    }

    pub fn who(&self) -> &str {
        &self.who
    }

    fn known(&self) -> Option<&Known> {
        self.all.get(&self.who)
    }

    fn items(&self) -> &[Item] {
        self.known().and_then(|known| known.items.as_deref()).unwrap_or_default()
    }

    fn opened(&self) -> Option<&Item> {
        let id = self.open.as_ref()?;
        self.items().iter().find(|item| item.id == *id)
    }

    /// The three kinds there are, each with what's in it.
    fn groups(&self) -> [(&'static str, Vec<&Item>); 3] {
        let of = |wanted: fn(Sort) -> bool| self.items().iter().filter(|item| wanted(item.kind)).collect::<Vec<_>>();
        [("Trades", of(|kind| kind == Sort::Trade)), ("Selling", of(|kind| kind == Sort::Sale)), ("Account", of(Sort::is_about_account))]
    }

    /// Something else is shown. No answer counts until it has been there for a moment, and `longer`.
    fn turn(&mut self, ctx: &egui::Context, longer: f64) {
        self.page = 0.0;
        self.since = ctx.input(|i| i.time) + longer;
        motion::jump(ctx, paged(), 0.0);
        motion::begin(ctx, turned());
    }
}

/// Where a press on this page leads that isn't on it.
pub(super) enum Way {
    Add,
    /// To where the password is changed.
    Edit,
    File,
}

/// What the card beside an item is about.
struct Pointed {
    /// Where the item is.
    tile: Rect,
    picture: String,
    about: About,
    now: bool,
}

/// What there is to see of one.
enum Block {
    Things(&'static str, Vec<Thing>),
    /// What's for sale, or a drawing of what it's about.
    Picture,
    /// What's for sale, line by line.
    Facts(Vec<(&'static str, String)>),
    Words(String),
    /// Something to be careful about.
    Bar(String),
    Loading,
}

fn turned() -> Id {
    Id::unique("confirmations turned")
}

fn rolled() -> Id {
    Id::unique("confirmations scroll")
}

/// Some of them may be gone, and the rest close up.
fn moved() -> Id {
    Id::unique("waiting moved")
}

fn paged() -> Id {
    Id::unique("confirmation scroll")
}

fn wrapped(painter: &Painter, words: &str, size: f32, wide: f32, ink: Color32) -> Arc<egui::Galley> {
    painter.layout_job(egui::text::LayoutJob::simple(words.to_owned(), medium(size), ink, wide))
}

const BAR: Color32 = Color32::from_rgb(0xFF, 0xD9, 0x8F);

impl Block {
    fn high(&self, painter: &Painter, wide: f32) -> f32 {
        match self {
            Self::Things(_, things) => 36.0 + things.len().div_ceil(EACH) as f32 * (TILE + APART) - APART + 12.0,
            Self::Picture => 176.0,
            Self::Facts(facts) => facts.len() as f32 * FACT,
            Self::Words(words) => wrapped(painter, words, 14.0, wide - 28.0, TEXT).size().y + 26.0,
            Self::Bar(words) => (wrapped(painter, words, 14.0, wide - 60.0, BAR).size().y + 26.0).max(48.0),
            Self::Loading => 156.0,
        }
    }
}

fn is_price(words: &str) -> bool {
    words.contains(['$', '€', '£', '¥', '₽', '₴', '₺', '₩', '₹']) || words.starts_with("Sell")
}

/// Its name, and the line under it. For a sale Steam has the two either way round.
fn called(item: &Item, inside: Option<&Inside>) -> (String, String) {
    let first = item.lines.first().cloned().unwrap_or_default();
    match item.kind {
        Sort::Trade => {
            let under = match inside.filter(|inside| inside.whole) {
                Some(inside) => format!("Give {}, get {}", inside.give.len(), inside.get.len()),
                None if first.is_empty() => "Trade".into(),
                None => first.strip_prefix("You will give up your ").map_or_else(|| first.clone(), |what| format!("Give {what}")),
            };
            (inside.and_then(|inside| inside.partner.clone()).unwrap_or_else(|| item.title.clone()), under)
        }
        Sort::Sale if is_price(&item.title) && !first.is_empty() && !is_price(&first) => (first, item.title.clone()),
        Sort::Sale => (item.title.clone(), item.lines.join(", ")),
        _ => (item.title.clone(), "Only if you asked for it".into()),
    }
}

fn blocks(item: &Item, inside: Option<&Result<Inside, Trouble>>) -> Vec<Block> {
    let mut all = Vec::new();
    if item.kind == Sort::Trade {
        match inside {
            None => all.push(Block::Loading),
            Some(Ok(inside)) => {
                for (words, things) in [("You give", &inside.give), ("You get", &inside.get)] {
                    if !things.is_empty() {
                        all.push(Block::Things(words, things.clone()));
                    }
                }
                if !inside.whole {
                    all.push(Block::Bar("Some of it can’t be shown. Look in Steam first".into()));
                } else if inside.get.is_empty() {
                    all.push(Block::Bar("You get nothing".into()));
                }
            }
            Some(Err(_)) => {
                let words = item.lines.join("\n");
                if !words.is_empty() {
                    all.push(Block::Words(words));
                }
                all.push(Block::Bar("What’s in it can’t be shown. Look in Steam first".into()));
            }
        }
    } else {
        all.push(Block::Picture);
        if let Some(about) = inside.and_then(|inside| inside.as_ref().ok()?.about.as_ref()) {
            let facts: Vec<_> = [("Game", game_of(about)), ("Type", about.kind.clone()), ("Wear", about.wear.clone())].into_iter().filter_map(|(what, is)| Some((what, is?))).collect();
            if !facts.is_empty() {
                all.push(Block::Facts(facts));
            }
        }
    }
    if item.kind.is_about_account() {
        if !item.lines.is_empty() {
            all.push(Block::Words(item.lines.join("\n")));
        }
        all.push(Block::Bar("Only if you asked for it".into()));
    }
    all.extend(item.warning.clone().map(Block::Bar));
    all
}

fn game_of(about: &About) -> Option<String> {
    let known = match about.game {
        Some(440) => Some("Team Fortress 2"),
        Some(570) => Some("Dota 2"),
        Some(730) => Some("Counter-Strike 2"),
        Some(753) => Some("Steam"),
        Some(252_490) => Some("Rust"),
        Some(578_080) => Some("PUBG: BATTLEGROUNDS"),
        _ => None,
    };
    known.map(str::to_owned).or_else(|| about.game_name.clone())
}

/// The colour its game gives it, light enough to be read.
fn ink_of(about: &About) -> Color32 {
    about.colour.map_or(TEXT, |[r, g, b]| Color32::from_rgb(r, g, b).lerp_to_gamma(Color32::WHITE, 0.45))
}

fn drawing(kind: Sort) -> (Icon, Color32) {
    match kind {
        Sort::Trade => (Icon::Swap, VIOLET),
        Sort::Sale => (Icon::Tag, BLUE),
        Sort::Phone => (Icon::Phone, LEAF),
        Sort::Recovery => (Icon::Lock, RED),
        Sort::ApiKey => (Icon::Key, ORANGE),
        Sort::Family => (Icon::Friends, VIOLET),
        Sort::Other => (Icon::Shield, GREY),
    }
}

fn why(trouble: &Trouble) -> String {
    match trouble {
        Trouble::NoKey => "Not set up yet",
        Trouble::NoPassword => "Needs the password",
        Trouble::WrongPassword => "Wrong password",
        Trouble::WrongCode => "Steam didn’t take the code",
        Trouble::Email => "Steam wants a code from your email",
        Trouble::Phone => "Steam wants a yes on your phone",
        Trouble::Wait(Some(left)) => return format!("Too many tries. Wait {} min", left.div_ceil(60).max(1)),
        Trouble::Wait(None) => "Too many tries. Wait a while",
        Trouble::Offline => "Can’t reach Steam",
        Trouble::Out => "Steam signed this out",
        Trouble::Unsure => "No answer from Steam. This is what’s left",
        Trouble::NotTaken => "Steam didn’t take that",
        Trouble::Refused(words) => words,
    }
    .into()
}

impl App {
    // ------------------------------------------------------------ asking Steam

    /// Shows this account's, and looks what there is.
    pub(super) fn show_waiting(&mut self, id: &str) {
        self.waiting.who = id.into();
        (self.waiting.open, self.waiting.sure, self.waiting.scroll) = (None, None, 0.0);
        motion::jump(&self.ctx, rolled(), 0.0);
        self.waiting.turn(&self.ctx, 0.0);
        self.open_first();
        self.look_again();
    }

    fn look_again(&mut self) {
        let id = self.waiting.who.clone();
        // What couldn't be had the last time is asked for again.
        let had = &self.waiting.pictures;
        self.waiting.asked.retain(|asked| had.contains_key(asked));
        self.ask(&id, What::List);
    }

    fn ask(&mut self, id: &str, what: What) {
        let Some(mut account) = self.account(id).cloned() else { return };
        let Waiting { all, rounds, .. } = &mut self.waiting;
        let known = all.entry(id.into()).or_insert_with(|| {
            *rounds += 1;
            Known { round: *rounds, ..Default::default() }
        });
        if known.busy.is_some() {
            return;
        }
        known.busy = Some(if matches!(what, What::Answer(..)) { Busy::Answering } else { Busy::Looking });
        let (session, round) = (known.session.clone(), Some(known.round));
        account.steam = account.steam.or_else(|| self.local.facts.get(id)?.steam);
        let site = self.site(&account);
        let (tell, ctx, id) = (self.waiting.tell.clone(), self.ctx.clone(), id.to_owned());
        std::thread::spawn(move || {
            let mut desk = Desk::new(&*site, account, session.clone());
            let word = catch_unwind(AssertUnwindSafe(|| what.ask(&mut desk))).unwrap_or_else(|_| what.broken());
            if let Some(now) = desk.session().filter(|now| Some(*now) != session.as_ref()) {
                let _ = tell.send((id.clone(), round, Word::Session(now.clone())));
            }
            let _ = tell.send((id, round, word));
            ctx.request_repaint();
        });
    }

    fn site(&mut self, account: &Account) -> Site {
        let Some(source) = self.source.as_ref().filter(|source| source.made_up) else { return Arc::new(Net) };
        let slow = Duration::from_millis(if self.frozen.is_some() { 0 } else { 350 });
        let clock = self.now();
        self.waiting.made_up.entry(account.id.clone()).or_insert_with(|| Arc::new(local::waiting(source, account, clock).taking(slow))).clone()
    }

    /// Pictures and names, a few at a time. Whatever can't be had is left out.
    fn fetch(&mut self, id: &str, pictures: Vec<String>, names: Vec<Which>) {
        enum Fetch {
            Picture(String),
            Name(Which),
        }
        const AT_ONCE: usize = 4;
        const MOST: usize = 80;
        let Some(account) = self.account(id).cloned() else { return };
        let asked = &mut self.waiting.asked;
        let pictures = pictures.into_iter().filter(|at| !at.is_empty() && asked.insert(at.clone())).take(MOST).map(Fetch::Picture).collect::<Vec<_>>();
        let names = names.into_iter().filter(|which| asked.insert(format!("{which:?}"))).take(MOST).map(Fetch::Name);
        let all: Vec<Fetch> = pictures.into_iter().chain(names).collect();
        if all.is_empty() {
            return;
        }
        let site = self.site(&account);
        let all = Arc::new(all);
        for first in 0..AT_ONCE.min(all.len()) {
            let (all, site, tell, ctx, id) = (all.clone(), site.clone(), self.waiting.tell.clone(), self.ctx.clone(), id.to_owned());
            std::thread::spawn(move || {
                for fetch in all.iter().skip(first).step_by(AT_ONCE) {
                    let word = match fetch {
                        Fetch::Picture(at) => confirm::picture(&*site, at).map(|picture| {
                            let colour = local::main_colour(&picture);
                            Word::Picture(at.clone(), Arc::new(picture), colour)
                        }),
                        Fetch::Name(which) => confirm::about(&*site, *which).map(|about| Word::About(*which, about)),
                    };
                    // It may have been locked since.
                    if word.is_some_and(|word| tell.send((id.clone(), None, word)).is_err()) {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    /// Whether someone is looking at this page, as Steam is left alone otherwise.
    fn looked_at(&self) -> bool {
        self.open && self.settings.as_ref().is_some_and(|settings| settings.section == settings::Section::Confirmations)
    }

    pub(super) fn take_words(&mut self) {
        while let Ok((id, round, word)) = self.waiting.news.try_recv() {
            self.take_word(&id, round, word);
        }
        // Something was opened while Steam was busy with another thing.
        let waiting = &self.waiting;
        if self.looked_at()
            && let Some(item) = waiting.opened().filter(|item| !item.kind.is_about_account())
            && waiting.known().is_some_and(|known| known.busy.is_none() && !known.insides.contains_key(&item.id))
        {
            let (id, item) = (waiting.who.clone(), item.clone());
            self.ask(&id, What::Inside(item));
        }
    }

    fn take_word(&mut self, id: &str, round: Option<u64>, word: Word) {
        if self.lock.is_none() || self.account(id).is_none() {
            return;
        }
        let (shown, looked_at) = (self.waiting.who == id, self.looked_at());
        let Some(known) = self.waiting.all.get_mut(id).filter(|known| round.is_none_or(|round| round == known.round)) else { return };
        match word {
            Word::Session(session) => {
                known.session = Some(session.clone());
                let kept = self.account(id).is_some_and(|a| a.session == session.long && a.steam.is_some());
                if !kept {
                    self.change(|contents| {
                        if let Some(account) = contents.accounts.iter_mut().find(|a| a.id == id) {
                            account.steam = account.steam.or(Some(session.steam));
                            account.session = session.long;
                        }
                    });
                }
            }
            Word::List(Ok(items)) => {
                (known.busy, known.trouble) = (None, None);
                self.take_items(id, items);
            }
            Word::List(Err(trouble)) => {
                (known.busy, known.trouble, known.items) = (None, Some(trouble), None);
                if shown {
                    (self.waiting.open, self.waiting.sure) = (None, None);
                }
            }
            Word::Inside(item, inside) => {
                known.busy = None;
                if !looked_at {
                    // It's asked for again once someone does.
                    return;
                }
                known.insides.insert(item, inside.clone());
                if let Ok(inside) = inside {
                    let things: Vec<&Thing> = inside.give.iter().chain(&inside.get).collect();
                    let pictures = inside.face.iter().cloned().chain(things.iter().map(|thing| thing.picture.clone())).collect();
                    self.fetch(id, pictures, things.iter().filter_map(|thing| thing.which).collect());
                }
            }
            Word::Answered(many, yes, Ok(items)) => {
                (known.busy, known.trouble) = (None, None);
                // What was answered is no longer among them, and whatever else was opened since stays.
                self.take_items(id, items);
                self.sound(if yes { Sound::Done } else { Sound::Gone });
                let done = if yes { "Approved" } else { "Declined" };
                self.say(if many > 1 { format!("{done} {many}") } else { done.into() });
            }
            Word::Answered(_, _, Err(trouble)) => {
                // What's shown may no longer be so.
                (known.busy, known.items) = (None, None);
                if shown {
                    (self.waiting.open, self.waiting.sure) = (None, None);
                    self.waiting.turn(&self.ctx, 0.0);
                }
                let words = why(&trouble);
                if !self.open
                    && let Some(account) = self.account(id)
                {
                    (self.notify)(account.title().into(), words.clone());
                }
                self.sound(Sound::Wrong);
                self.say_bad(words);
                if looked_at {
                    self.ask(id, What::List);
                }
            }
            Word::About(which, about) => _ = self.waiting.abouts.insert(which, about),
            Word::Picture(at, picture, colour) => _ = self.waiting.pictures.insert(at, (picture, colour)),
        }
    }

    fn take_items(&mut self, id: &str, items: Vec<Item>) {
        let pictures = items.iter().filter_map(|item| item.picture.clone()).collect();
        let Some(known) = self.waiting.all.get_mut(id) else { return };
        known.insides.retain(|inside, _| items.iter().any(|item| item.id == *inside));
        known.items = Some(items);
        motion::begin(&self.ctx, moved());
        if self.waiting.who == id {
            if self.waiting.open.is_some() && self.waiting.opened().is_none() {
                self.waiting.open = None;
            }
            // All of those that were counted have to be there still.
            let there = |item: &Item| self.waiting.items().iter().any(|now| now.id == item.id);
            if self.waiting.sure.as_ref().is_some_and(|sure| !sure.iter().all(there)) {
                self.waiting.sure = None;
                // What's under it comes up right where its buttons were.
                self.waiting.turn(&self.ctx, 0.5);
            }
            self.open_first();
        }
        if self.looked_at() {
            self.fetch(id, pictures, Vec::new());
        }
    }

    /// Something is always shown if there's anything. As it may come up right where another one was just answered, it takes longer
    /// before this one can be.
    fn open_first(&mut self) {
        if self.waiting.open.is_none() && self.waiting.sure.is_none() {
            self.waiting.open = self.waiting.groups().iter().flat_map(|(_, items)| items).next().map(|item| item.id.clone());
            self.waiting.turn(&self.ctx, 0.5);
        }
    }

    fn answer(&mut self, items: Vec<Item>, yes: bool) {
        let calm = self.ctx.input(|i| i.time) - self.waiting.since > CALM;
        if calm && !items.is_empty() {
            let id = self.waiting.who.clone();
            self.ask(&id, What::Answer(items, yes));
        }
    }

    /// Closes what's open on top of it. False if nothing was.
    pub(super) fn step_out(&mut self) -> bool {
        if std::mem::take(&mut self.waiting.choosing) {
            return true;
        }
        let some = self.waiting.sure.take().is_some();
        if some {
            self.waiting.turn(&self.ctx, 0.0);
        }
        some
    }

    // ------------------------------------------------------------ how it looks

    /// Those that have their codes here, as nobody else can be approved for.
    fn approvers(&self) -> Vec<Account> {
        self.sorted("").into_iter().map(|i| &self.contents.accounts[i]).filter(|a| !a.secret.is_empty()).cloned().collect()
    }

    /// Whoever was last looked at, or who's signed in, or the first there is.
    pub(super) fn open_waiting(&mut self, id: Option<&str>) {
        let all = self.approvers();
        let there = |id: &str| all.iter().any(|a| a.id == id);
        let here = || self.current().map(|a| a.id.clone()).filter(|id| there(id));
        let was = Some(self.waiting.who.clone()).filter(|id| there(id));
        let who = id.map(str::to_owned).or(was).or_else(here).or_else(|| all.first().map(|a| a.id.clone()));
        match who {
            Some(who) => self.show_waiting(&who),
            None => self.waiting.who.clear(),
        }
    }

    /// The whole section: whose they are and what's waiting in the column, and everything about the chosen one beside it.
    pub(super) fn confirmations(&mut self, ui: &mut egui::Ui, room: Rect, there: f32) -> Option<Way> {
        let ctx = ui.ctx().clone();
        if let Some(pointed) = &mut self.waiting.pointed {
            pointed.now = false;
        }
        let column = room.with_max_x(room.left() + COLUMN);
        let main = room.with_min_x(column.right());
        let Some(person) = self.account(&self.waiting.who).filter(|a| !a.secret.is_empty()).cloned().map(|a| self.person(&a)) else {
            let middle = room.center() - vec2(0.0, 50.0);
            self.picture_of(ui, middle, Icon::Shield, LEAF);
            write_mid(ui.painter(), middle + vec2(0.0, 58.0), "No account has its codes here", bold(15.0), room.width(), TEXT);
            let rect = Rect::from_center_size(middle + vec2(0.0, 100.0), vec2(130.0, 34.0));
            return button(ui, rect, Id::unique("one with codes"), "Add account", Some(Icon::Plus), Kind::Main, true).then_some(Way::Add);
        };
        ui.painter().vline(column.right() - 0.5, column.y_range(), Stroke::new(1.0, white(14)));
        let busy = self.waiting.known().and_then(|known| known.busy);
        let wheel = if self.waiting.choosing { take_wheel(&ctx) } else { Vec::new() };

        // Who, and looking again.
        let inner = column.shrink2(vec2(8.0, 12.0));
        let again = Rect::from_min_size(pos2(inner.right() - 36.0, inner.top()), Vec2::splat(36.0));
        let who = Rect::from_min_max(inner.min, pos2(again.left() - 6.0, again.bottom()));
        let answer = press(ui, who, Id::unique("whose"), "Another account");
        let choosing = motion::turn(&ctx, Id::unique("choosing"), self.waiting.choosing, motion::QUICK);
        let lit = near(&ctx, &answer).max(choosing);
        ui.painter().rect_filled(who, round(10.0), white((13.0 + 15.0 * lit) as u8));
        focused(ui.painter(), who, 10.0, &answer);
        self.face(ui.painter(), Rect::from_center_size(who.left_center() + vec2(19.0, 0.0), Vec2::splat(24.0)), 6.5, &person, 1.0);
        write(ui.painter(), who.left_center() + vec2(39.0, 0.0), &person.title, bold(13.5), who.width() - 66.0, TEXT);
        let (tip, ink) = (who.right_center() - vec2(16.0, 0.0), QUIET.lerp_to_gamma(TEXT, lit));
        paint::line(ui.painter(), &[tip + vec2(-3.5, -1.75), tip + vec2(0.0, 1.75)], false, 1.6, ink);
        paint::line(ui.painter(), &[tip + vec2(3.5, -1.75), tip + vec2(0.0, 1.75)], false, 1.6, ink);
        if answer.clicked() {
            self.waiting.choosing = true;
            self.waiting.people = 0.0;
        }
        let answer = press(ui, again, Id::unique("look again"), "Look again");
        let lit = near(&ctx, &answer);
        ui.painter().rect_filled(again, round(10.0), white((13.0 + 15.0 * lit) as u8));
        focused(ui.painter(), again, 10.0, &answer);
        if busy.is_some() {
            spinner(ui, again.center(), 18.0, TEXT);
        } else {
            draw(ui.painter(), again.center(), Icon::Again, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
            if answer.clicked() {
                let open = self.waiting.open.clone().unwrap_or_default();
                if let Some(known) = self.waiting.all.get_mut(&person.id) {
                    known.insides.remove(&open);
                }
                self.look_again();
            }
        }

        // What there is.
        let list = Rect::from_min_max(pos2(column.left(), inner.top() + 42.0), pos2(column.right() - 1.0, column.bottom()));
        self.waiting_list(ui, list);

        let mut page = part(ui, main);
        let gone = motion::run(&ctx, turned(), motion::SMOOTH).map_or(1.0, |at| motion::ease(at / motion::SMOOTH));
        page.multiply_opacity(there.min(gone));
        let known = self.waiting.known();
        let middle = pos2(main.center().x, main.center().y - 40.0);
        let mut way = None;
        if let Some(trouble) = known.and_then(|known| known.trouble.clone()) {
            way = self.trouble(&page, middle, main.width() - 2.0 * EDGE, &trouble, busy.is_some());
        } else if known.is_none_or(|known| known.items.is_none()) {
            spinner(&page, main.center(), 36.0, TEXT);
        } else if let Some(sure) = self.waiting.sure.clone() {
            self.all_of_them(&page, main, &sure, busy);
        } else if let Some(item) = self.waiting.opened().cloned() {
            self.one(&page, main, &item, busy);
        } else {
            self.picture_of(&page, middle, Icon::Tick, LEAF);
            write_mid(page.painter(), middle + vec2(0.0, 58.0), "Nothing waiting", bold(16.0), main.width(), TEXT);
            let rect = Rect::from_center_size(middle + vec2(0.0, 100.0), vec2(118.0, 34.0));
            if button(&page, rect, Id::unique("check again"), "Look again", None, Kind::Quiet, busy.is_none()) {
                self.look_again();
            }
        }
        self.item_card(ui, main);
        ctx.input_mut(|i| i.events.extend(wheel));
        self.whose_menu(ui, who, room);
        way
    }

    /// Everyone there is something to approve for, dropping down from who's shown.
    fn whose_menu(&mut self, ui: &egui::Ui, from: Rect, area: Rect) {
        const HIGH: f32 = 40.0;
        let ctx = ui.ctx().clone();
        let open = self.waiting.choosing;
        let there = motion::turn(&ctx, Id::unique("choosing"), open, motion::QUICK);
        if there == 0.0 {
            return;
        }
        if open && ui.interact(area, Id::unique("beside choosing"), Sense::click()).clicked() {
            self.waiting.choosing = false;
        }
        let people: Vec<Person> = self.approvers().iter().map(|a| self.person(a)).collect();
        let all = people.len() as f32 * HIGH;
        let corner = pos2(from.left(), from.bottom() + 6.0 - 5.0 * (1.0 - there));
        let rect = Rect::from_min_size(corner, vec2(COLUMN - 16.0, all.min(9.0 * HIGH) + 10.0));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        painter.add(egui::Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(rect, round(11.0)));
        painter.rect(rect, round(11.0), RAISED, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        let inside = rect.shrink(5.0);
        let mut scroll = self.waiting.people;
        let at = roll(ui, Id::unique("people scroll"), &mut scroll, inside, all, HIGH);
        self.waiting.people = scroll;
        let mut inner = part(ui, inside);
        inner.multiply_opacity(there);
        let mut chosen = None;
        for (n, person) in people.iter().enumerate() {
            let row = Rect::from_min_size(pos2(inside.left(), inside.top() + n as f32 * HIGH - at), vec2(inside.width(), HIGH));
            if !inside.intersects(row.shrink(1.0)) {
                continue;
            }
            let mine = person.id == self.waiting.who;
            let mut lit = 0.0;
            if open {
                let answer = press(&inner, row, Id::unique(("whose", &person.id)), &person.title);
                lit = near(&ctx, &answer);
                focused(inner.painter(), row, 7.0, &answer);
                if answer.clicked() {
                    chosen = Some(person.id.clone());
                }
            }
            glow(inner.painter(), row, 7.0, 20, if mine { 1.0 } else { lit });
            self.face(inner.painter(), Rect::from_center_size(row.left_center() + vec2(20.0, 0.0), Vec2::splat(26.0)), 7.0, person, 1.0);
            write(inner.painter(), row.left_center() + vec2(43.0, 0.0), &person.title, medium(13.5), row.width() - 80.0, TEXT);
            if mine {
                draw(inner.painter(), row.right_center() - vec2(18.0, 0.0), Icon::Tick, 14.0, 2.2, VIOLET);
            }
        }
        scroll_bar(&painter, inside.with_max_x(inside.right() + 4.0), all, at);
        if let Some(id) = chosen {
            self.waiting.choosing = false;
            if id != self.waiting.who {
                self.show_waiting(&id);
            }
        }
    }

    fn picture_of(&self, ui: &egui::Ui, middle: Pos2, icon: Icon, colour: Color32) {
        let rect = Rect::from_center_size(middle, Vec2::splat(64.0));
        ui.painter().rect_filled(rect, round(18.0), look::PANEL.lerp_to_gamma(colour, 0.34));
        draw(ui.painter(), middle, icon, 32.0, 1.6, colour.lerp_to_gamma(Color32::WHITE, 0.55));
    }

    fn trouble(&mut self, ui: &egui::Ui, middle: Pos2, wide: f32, trouble: &Trouble, busy: bool) -> Option<Way> {
        let (icon, colour) = match trouble {
            Trouble::NoKey | Trouble::NoPassword | Trouble::WrongPassword | Trouble::WrongCode => (Icon::Key, ORANGE),
            Trouble::Phone => (Icon::Phone, LEAF),
            Trouble::Wait(_) => (Icon::Clock, ORANGE),
            _ => (Icon::Alert, RED),
        };
        self.picture_of(ui, middle, icon, colour);
        write_mid(ui.painter(), middle + vec2(0.0, 58.0), &why(trouble), bold(16.0), wide, TEXT);
        let row = middle + vec2(0.0, 100.0);
        if *trouble == Trouble::NoKey {
            let rect = Rect::from_center_size(row, vec2(124.0, 34.0));
            return button(ui, rect, Id::unique("from file"), "Use a maFile", None, Kind::Main, true).then_some(Way::File);
        }
        let change = matches!(trouble, Trouble::NoPassword | Trouble::WrongPassword | Trouble::WrongCode);
        let rect = Rect::from_center_size(row, vec2(110.0, 34.0));
        if !button(ui, rect, Id::unique("trouble"), if change { "Change it" } else { "Try again" }, None, Kind::Main, !busy) {
            return None;
        }
        if change {
            return Some(Way::Edit);
        }
        self.look_again();
        None
    }

    fn called(&self, item: &Item) -> (String, String) {
        called(item, self.waiting.known().and_then(|known| known.insides.get(&item.id)?.as_ref().ok()))
    }

    /// The picture of one, or a drawing of its kind.
    fn item_picture(&mut self, painter: &Painter, rect: Rect, item: &Item, title: &str) {
        let radius = rect.width() * 0.25;
        let face = self.waiting.known().and_then(|known| known.insides.get(&item.id)?.as_ref().ok()?.face.clone());
        let at = if item.kind == Sort::Trade { item.picture.clone().or(face) } else { item.picture.clone() };
        if let Some((picture, colour)) = at.as_ref().and_then(|at| self.waiting.pictures.get(at)).cloned().filter(|_| !item.kind.is_about_account()) {
            let texture = self.texture(painter.ctx(), at.as_deref().unwrap_or(""), &picture, rect.width());
            if item.kind == Sort::Sale {
                backed(painter, rect, radius, colour);
                cover(painter, rect.shrink(rect.width() * 0.06), round(radius), &texture, Color32::WHITE);
            } else {
                cover(painter, rect, round(radius), &texture, Color32::WHITE);
            }
        } else if item.kind == Sort::Trade {
            letter(painter, rect, radius, title, own_colour(title));
        } else {
            let (icon, colour) = drawing(item.kind);
            badge(painter, rect.center(), icon, colour, rect.width());
        }
    }

    fn waiting_list(&mut self, ui: &egui::Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let groups: Vec<(&str, Vec<Item>)> = self.waiting.groups().into_iter().filter(|(_, items)| !items.is_empty()).map(|(words, items)| (words, items.into_iter().cloned().collect())).collect();
        let high = groups.iter().map(|(_, items)| LABEL + items.len() as f32 * LINE).sum::<f32>() + 8.0;
        let mut scroll = self.waiting.scroll;
        let at = roll(ui, rolled(), &mut scroll, area, high, LINE);
        self.waiting.scroll = scroll;
        let ui = &part(ui, area);
        let painter = ui.painter().clone();
        let sure = self.waiting.sure.is_some();
        let (left, wide) = (area.left() + 8.0, area.width() - 15.0);
        let gliding = motion::run(&ctx, moved(), motion::SMOOTH + 0.05).is_some();
        let slide = |what: Id, y: f32| {
            if gliding {
                return motion::follow(&ctx, what, y, motion::SMOOTH);
            }
            motion::jump(&ctx, what, y);
            y
        };
        let from = area.top() - at;
        let mut y = 0.0;
        let mut next = None;
        for (words, items) in groups {
            let label = Rect::from_min_size(pos2(left, from + slide(Id::unique(("group", words)), y)), vec2(wide, LABEL));
            write(&painter, label.left_center() + vec2(8.0, 0.0), words, bold(12.5), 100.0, QUIET);
            if items[0].kind == Sort::Sale && items.len() > 1 {
                let galley = layout(&painter, "Approve all", bold(13.0), 120.0, LINK);
                let rect = Rect::from_min_max(pos2(label.right() - galley.size().x - 16.0, label.top() + 2.0), label.max - vec2(0.0, 2.0));
                let answer = press(ui, rect, Id::unique("approve all"), "Approve all sales");
                let on = motion::turn(&ctx, answer.id.with("on"), sure, motion::QUICK);
                glow(&painter, rect, 8.0, 18, near(&ctx, &answer).max(on));
                focused(&painter, rect, 8.0, &answer);
                painter.galley(pos2(rect.left() + 8.0, motion::near(&ctx, rect.center().y - galley.size().y / 2.0)), galley, LINK);
                if answer.clicked() && !sure {
                    self.waiting.sure = Some(items.clone());
                    self.waiting.turn(&ctx, 0.0);
                }
            }
            y += LABEL;
            for item in items {
                let row = Rect::from_min_size(pos2(left, from + slide(Id::unique(("place", &item.id)), y)), vec2(wide, LINE));
                y += LINE;
                if !area.intersects(row.shrink(1.0)) {
                    continue;
                }
                let (title, under) = self.called(&item);
                let answer = press(ui, row, Id::unique(("waiting", &item.id)), &title);
                let chosen = match &self.waiting.sure {
                    Some(sure) => sure.iter().any(|one| one.id == item.id),
                    None => self.waiting.open.as_ref() == Some(&item.id),
                };
                let on = motion::turn(&ctx, answer.id.with("on"), chosen, motion::QUICK);
                glow(&painter, row.shrink2(vec2(0.0, 1.0)), 10.0, 26, on.max(0.45 * near(&ctx, &answer)));
                focused(&painter, row.shrink2(vec2(0.0, 1.0)), 10.0, &answer);
                self.item_picture(&painter, Rect::from_center_size(row.left_center() + vec2(26.0, 0.0), Vec2::splat(36.0)), &item, &title);
                let start = row.left_center() + vec2(55.0, 0.0);
                let room = row.width() - 55.0 - 10.0;
                write(&painter, start - vec2(0.0, if under.is_empty() { 0.0 } else { 9.0 }), &title, bold(14.5), room, TEXT);
                write(&painter, start + vec2(0.0, 9.5), &under, medium(12.5), room, QUIET);
                if answer.clicked() && (sure || !chosen) {
                    next = Some(item.id);
                }
            }
        }
        scroll_bar(&painter, area, high, at);
        if let Some(id) = next {
            if let Some(known) = self.waiting.all.get_mut(&self.waiting.who) {
                // What couldn't be read is tried again.
                known.insides.retain(|_, inside| inside.as_ref().is_ok_and(|inside| inside.whole));
            }
            (self.waiting.open, self.waiting.sure) = (Some(id), None);
            self.waiting.turn(&ctx, 0.0);
        }
    }

    /// The two buttons at the bottom of the page: whether the left or the right one was pressed.
    fn two(&self, ui: &egui::Ui, main: Rect, left: (&str, bool), right: (&str, bool)) -> (bool, bool) {
        let row = Rect::from_min_max(pos2(main.left() + EDGE, main.bottom() - FOOT), pos2(main.right() - EDGE, main.bottom() - FOOT + 38.0));
        let half = (row.width() - APART) / 2.0;
        let no = button(ui, row.with_max_x(row.left() + half), Id::unique("no"), left.0, None, Kind::Quiet, left.1);
        let yes = button(ui, row.with_min_x(row.right() - half), Id::unique("yes"), right.0, None, Kind::Main, right.1);
        (no, yes && !no)
    }

    /// All sales at once, shown once more before the second press.
    fn all_of_them(&mut self, ui: &egui::Ui, main: Rect, sure: &[Item], busy: Option<Busy>) {
        let left = main.left() + EDGE;
        write(ui.painter(), pos2(left, main.top() + 42.0), &format!("Approve {} sales?", sure.len()), bold(20.0), main.width() - 2.0 * EDGE - 40.0, TEXT);
        let card = Rect::from_min_max(pos2(left, main.top() + TOP - 16.0), pos2(main.right() - EDGE, main.bottom() - FOOT - 16.0));
        let all = sure.len() as f32 * LINE + 8.0;
        let card = card.with_max_y(card.bottom().min(card.top() + all));
        ui.painter().rect_filled(card, round(13.0), CARD);
        let mut scroll = self.waiting.page;
        let at = roll(ui, paged(), &mut scroll, card, all, LINE);
        self.waiting.page = scroll;
        let inner = part(ui, card);
        for (n, item) in sure.iter().enumerate() {
            let row = Rect::from_min_size(pos2(card.left(), card.top() + 4.0 + n as f32 * LINE - at), vec2(card.width(), LINE));
            if !card.intersects(row) {
                continue;
            }
            let (title, price) = self.called(item);
            let painter = inner.painter();
            if n > 0 {
                painter.hline(row.left() + 14.0..=row.right(), row.top(), Stroke::new(1.0, white(14)));
            }
            self.item_picture(painter, Rect::from_center_size(row.left_center() + vec2(33.0, 0.0), Vec2::splat(38.0)), item, &title);
            let end = write_to(painter, row.right_center() - vec2(16.0, 0.0), &price, medium(14.0), row.width() * 0.45, QUIET);
            write(painter, row.left_center() + vec2(64.0, 0.0), &title, bold(14.5), end.left() - row.left() - 76.0, TEXT);
        }
        scroll_bar(inner.painter(), card, all, at);
        let (no, yes) = self.two(ui, main, ("Cancel", busy != Some(Busy::Answering)), (&format!("Approve {}", sure.len()), busy.is_none()));
        if no {
            self.step_out();
        } else if yes {
            self.answer(sure.to_vec(), true);
        }
    }

    /// Everything about one.
    fn one(&mut self, ui: &egui::Ui, main: Rect, item: &Item, busy: Option<Busy>) {
        let inside = self.waiting.known().and_then(|known| known.insides.get(&item.id)).cloned();
        let (title, under) = self.called(item);
        let under = match item.kind {
            Sort::Trade => "Trade".to_owned(),
            Sort::Sale => under,
            _ if item.called == title => String::new(),
            _ => item.called.clone(),
        };
        let (left, wide) = (main.left() + EDGE, main.width() - 2.0 * EDGE);
        self.item_picture(ui.painter(), Rect::from_min_size(pos2(left, main.top() + 20.0), Vec2::splat(56.0)), item, &title);
        let words = pos2(left + 71.0, main.top() + 48.0);
        // A long name gets a second line sooner than being cut off.
        let room = wide - 71.0 - 24.0;
        let lay = |size: f32, wide: f32, rows: usize| {
            let mut job = egui::text::LayoutJob::simple(title.clone(), bold(size), TEXT, wide);
            job.wrap.max_rows = rows;
            ui.painter().layout_job(job)
        };
        let whole = lay(20.0, f32::INFINITY, 1);
        let galley = if whole.size().x <= room { whole } else { lay(16.0, room, 2) };
        let tall = galley.size().y;
        let high = tall + if under.is_empty() { 0.0 } else { 18.0 };
        let top = motion::near(ui.ctx(), words.y - high / 2.0);
        ui.painter().galley(pos2(words.x, top), galley, TEXT);
        write(ui.painter(), pos2(words.x, top + tall + 10.0), &under, medium(13.5), room, QUIET);

        let body = Rect::from_min_max(pos2(main.left(), main.top() + TOP), pos2(main.right(), main.bottom() - FOOT - 8.0));
        let blocks = blocks(item, inside.as_ref());
        let all = blocks.iter().map(|block| block.high(ui.painter(), wide) + APART).sum::<f32>();
        let mut scroll = self.waiting.page;
        let at = roll(ui, paged(), &mut scroll, body, all, 60.0);
        self.waiting.page = scroll;
        let inner = part(ui, body);
        let painter = inner.painter();
        let mut y = body.top() - at;
        for block in blocks {
            let rect = Rect::from_min_size(pos2(left, y), vec2(wide, block.high(painter, wide)));
            y = rect.bottom() + APART;
            match block {
                Block::Things(words, things) => self.things(&inner, rect, words, &things),
                Block::Picture => {
                    let (icon, own) = drawing(item.kind);
                    match item.picture.clone().and_then(|at| Some((self.waiting.pictures.get(&at).cloned()?, at))).filter(|_| item.kind == Sort::Sale) {
                        Some(((picture, colour), at)) => {
                            coloured(painter, rect, 14.0, colour.unwrap_or(own));
                            let texture = self.texture(ui.ctx(), &at, &picture, 116.0);
                            let place = Rect::from_center_size(rect.center(), Vec2::splat(112.0));
                            let answer = inner.interact(rect, Id::unique("for sale"), Sense::hover());
                            let lit = motion::turn(ui.ctx(), answer.id.with("near"), answer.hovered(), motion::QUICK);
                            cover(painter, place.expand(2.0 * lit), round(8.0), &texture, Color32::WHITE);
                            if answer.hovered() {
                                let about = inside.as_ref().and_then(|inside| inside.as_ref().ok()?.about.clone()).unwrap_or_else(|| About { name: title.clone(), ..Default::default() });
                                self.waiting.pointed = Some(Pointed { tile: place.expand(4.0), picture: at, about, now: true });
                            }
                        }
                        None => {
                            coloured(painter, rect, 14.0, own);
                            draw(painter, rect.center(), icon, 60.0, 1.3, own.lerp_to_gamma(Color32::WHITE, 0.7));
                        }
                    }
                }
                Block::Facts(facts) => {
                    painter.rect_filled(rect, round(13.0), CARD);
                    for (n, (what, is)) in facts.iter().enumerate() {
                        let row = Rect::from_min_size(rect.min + vec2(0.0, n as f32 * FACT), vec2(rect.width(), FACT));
                        if n > 0 {
                            painter.hline(row.left() + 14.0..=row.right(), row.top(), Stroke::new(1.0, white(14)));
                        }
                        let label = write(painter, row.left_center() + vec2(14.0, 0.0), what, medium(14.0), 100.0, QUIET);
                        write_to(painter, row.right_center() - vec2(14.0, 0.0), is, medium(14.0), row.right() - 30.0 - label.right(), TEXT);
                    }
                }
                Block::Words(words) => {
                    painter.rect_filled(rect, round(13.0), CARD);
                    painter.galley(rect.min + vec2(14.0, 13.0), wrapped(painter, &words, 14.0, rect.width() - 28.0, TEXT), TEXT);
                }
                Block::Bar(words) => {
                    painter.rect(rect, round(13.0), AMBER.gamma_multiply(0.11), Stroke::new(1.0, AMBER.gamma_multiply(0.24)), egui::StrokeKind::Inside);
                    draw(painter, rect.left_center() + vec2(24.0, 0.0), Icon::Alert, 18.0, 1.7, AMBER);
                    let galley = wrapped(painter, &words, 14.0, rect.width() - 60.0, BAR);
                    painter.galley(pos2(rect.left() + 46.0, motion::near(ui.ctx(), rect.center().y - galley.size().y / 2.0)), galley, BAR);
                }
                Block::Loading => {
                    painter.rect_filled(rect, round(13.0), CARD);
                    spinner(&inner, rect.center(), 28.0, TEXT);
                }
            }
        }
        // What goes on below fades into the page.
        let left_over = (all - APART - at - body.height()).clamp(0.0, 24.0);
        if left_over > 0.0 {
            let mut shade = egui::Mesh::default();
            for (y, dark) in [(body.bottom() - left_over, 0.0), (body.bottom(), 1.0)] {
                for x in [left, left + wide] {
                    shade.colored_vertex(pos2(x, y), look::PANEL.gamma_multiply(dark));
                }
            }
            shade.add_triangle(0, 1, 2);
            shade.add_triangle(1, 2, 3);
            painter.add(shade);
        }
        scroll_bar(painter, body, all - APART, at);

        // Nobody says yes to a trade before it's there to be seen.
        let seen = item.kind != Sort::Trade || inside.is_some();
        let (no, yes) = self.two(ui, main, ("Decline", busy.is_none()), ("Approve", busy.is_none() && seen));
        if no || yes {
            self.answer(vec![item.clone()], yes);
        }
    }

    /// One side of a trade, each with its name.
    fn things(&mut self, ui: &egui::Ui, rect: Rect, words: &str, things: &[Thing]) {
        let (ctx, painter) = (ui.ctx().clone(), ui.painter());
        painter.rect_filled(rect, round(13.0), CARD);
        write(painter, rect.min + vec2(14.0, 19.0), words, bold(13.0), 100.0, QUIET);
        if things.len() > 1 {
            write_to(painter, pos2(rect.right() - 14.0, rect.top() + 19.0), &things.len().to_string(), medium(13.0), 40.0, QUIET);
        }
        let wide = (rect.width() - 24.0 - (EACH - 1) as f32 * APART) / EACH as f32;
        let (mut pictures, mut names) = (Vec::new(), Vec::new());
        for (at, thing) in things.iter().enumerate() {
            let corner = rect.min + vec2(12.0 + (at % EACH) as f32 * (wide + APART), 36.0 + (at / EACH) as f32 * (TILE + APART));
            let tile = Rect::from_min_size(corner, vec2(wide, TILE));
            if !ui.clip_rect().intersects(tile) {
                continue;
            }
            let about = thing.which.and_then(|which| self.waiting.abouts.get(&which)).cloned();
            let name = about.as_ref().map(|about| about.name.clone()).or_else(|| thing.name.clone());
            let answer = ui.interact(tile, Id::unique((words, at)), Sense::hover());
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name.as_deref().unwrap_or("An item")));
            let lit = motion::turn(&ctx, answer.id.with("near"), answer.hovered(), motion::QUICK);
            let picture = self.waiting.pictures.get(&thing.picture).cloned();
            backed(painter, tile, 11.0, picture.as_ref().and_then(|(_, colour)| *colour));
            painter.rect_filled(tile, round(11.0), white((14.0 * lit) as u8));
            match picture {
                Some((picture, _)) => {
                    let texture = self.texture(&ctx, &thing.picture, &picture, 59.0);
                    cover(painter, Rect::from_center_size(tile.center_top() + vec2(0.0, 38.0), Vec2::splat(56.0 + 3.0 * lit)), round(6.0), &texture, Color32::WHITE);
                }
                None => pictures.push(thing.picture.clone()),
            }
            if let Some(name) = &name {
                // How worn it is and the like is on its card, as there's only room for two lines.
                let wear = about.as_ref().and_then(|about| about.wear.as_ref()).map(|wear| format!(" ({wear})"));
                let short = wear.and_then(|wear| name.strip_suffix(&*wear)).unwrap_or(name).replacen(" | ", "\n", 1);
                let mut job = egui::text::LayoutJob::simple(short, medium(12.0), TEXT, wide - 10.0);
                (job.halign, job.wrap.max_rows) = (egui::Align::Center, 2);
                let galley = painter.layout_job(job);
                painter.galley(pos2(tile.center().x, motion::near(&ctx, tile.bottom() - 21.0 - galley.size().y / 2.0)), galley, TEXT);
            }
            if about.is_none() {
                names.extend(thing.which);
            }
            if answer.hovered() {
                let about = about.unwrap_or_else(|| About { name: name.unwrap_or_else(|| "No name yet".into()), ..Default::default() });
                self.waiting.pointed = Some(Pointed { tile, picture: thing.picture.clone(), about, now: true });
            }
        }
        // A big trade is asked about as it's scrolled through. Each is only asked for once.
        if !pictures.is_empty() || !names.is_empty() {
            let id = self.waiting.who.clone();
            self.fetch(&id, pictures, names);
        }
    }

    /// Everything about the item that's pointed at, above or below it and never past the edge.
    fn item_card(&mut self, ui: &egui::Ui, room: Rect) {
        const WIDE: f32 = 272.0;
        const EDGE: f32 = 14.0;
        const PICTURE: f32 = 60.0;
        let ctx = ui.ctx().clone();
        let now = self.waiting.pointed.as_ref().is_some_and(|pointed| pointed.now) && !self.waiting.choosing;
        let there = motion::turn(&ctx, Id::unique("item card"), now, motion::QUICK);
        if there == 0.0 {
            self.waiting.pointed = None;
            return;
        }
        let Some(Pointed { tile, picture, about, .. }) = self.waiting.pointed.take() else { return };
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let cut = |words: &str, font: egui::FontId, ink: Color32, wide: f32, rows: usize| {
            let mut job = egui::text::LayoutJob::simple(words.to_owned(), font, ink, wide);
            job.wrap.max_rows = rows;
            painter.layout_job(job)
        };
        let beside = WIDE - 2.0 * EDGE - PICTURE - 12.0;
        let name = cut(&about.name, bold(14.5), ink_of(&about), beside, 4);
        let game = game_of(&about).map(|game| cut(&game, medium(12.5), QUIET, beside, 1));
        let head = name.size().y + game.as_ref().map_or(0.0, |game| 3.0 + game.size().y);
        let facts: Vec<_> = [("Type", &about.kind), ("Wear", &about.wear)].into_iter().filter_map(|(what, is)| Some((what, is.as_ref()?))).collect();
        // One line for each but the first, which is what it says about itself.
        let more: Vec<_> = about.more.iter().take(2).map(|line| cut(line, medium(12.5), QUIET, WIDE - 2.0 * EDGE, 2)).collect();
        let mut high = EDGE + head.max(PICTURE) + EDGE;
        if !facts.is_empty() {
            high += facts.len() as f32 * 22.0 + 6.0;
        }
        high += more.iter().map(|line| line.size().y + 6.0).sum::<f32>();

        let space = room.shrink(10.0);
        let above = tile.top() - 8.0 - high;
        let top = if above >= space.top() { above + 4.0 * (1.0 - there) } else { (tile.bottom() + 8.0).min(space.bottom() - high) - 4.0 * (1.0 - there) };
        let left = (tile.center().x - WIDE / 2.0).clamp(space.left(), space.right() - WIDE);
        let card = Rect::from_min_size(pos2(motion::near(&ctx, left), motion::near(&ctx, top)), vec2(WIDE, high));
        painter.add(egui::Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(card, round(13.0)));
        painter.rect(card, round(13.0), RAISED, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        let face = Rect::from_min_size(card.min + Vec2::splat(EDGE), Vec2::splat(PICTURE));
        let had = self.waiting.pictures.get(&picture).cloned();
        backed(&painter, face, 11.0, had.as_ref().and_then(|(_, colour)| *colour));
        if let Some((drawn, _)) = had {
            let texture = self.texture(&ctx, &picture, &drawn, 52.0);
            cover(&painter, face.shrink(4.0), round(6.0), &texture, Color32::WHITE);
        }
        let mut y = face.top() + ((PICTURE - head) / 2.0).max(0.0);
        let start = face.right() + 12.0;
        let tall = name.size().y;
        painter.galley(pos2(start, motion::near(&ctx, y)), name, TEXT);
        y += tall + 3.0;
        if let Some(game) = game {
            painter.galley(pos2(start, motion::near(&ctx, y)), game, QUIET);
        }
        y = face.top() + head.max(PICTURE) + 6.0;
        for (what, is) in facts {
            y += 22.0;
            let label = write(&painter, pos2(face.left(), y - 9.0), what, medium(12.5), 60.0, QUIET);
            write_to(&painter, pos2(card.right() - EDGE, y - 9.0), is, medium(12.5), card.right() - EDGE - label.right() - 12.0, TEXT);
        }
        for line in more {
            y += 6.0;
            let tall = line.size().y;
            painter.galley(pos2(face.left(), motion::near(&ctx, y)), line, QUIET);
            y += tall;
        }
        self.waiting.pointed = Some(Pointed { tile, picture, about, now });
    }
}

/// What an item lies on, in its own colour.
fn backed(painter: &Painter, rect: Rect, radius: f32, colour: Option<Color32>) {
    let colour = colour.unwrap_or(GREY);
    painter.rect(rect, round(radius), look::PANEL.lerp_to_gamma(colour, 0.26), Stroke::new(1.0, colour.gamma_multiply(0.42)), egui::StrokeKind::Inside);
}
