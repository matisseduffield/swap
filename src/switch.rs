//! Going from one Steam account to another. Everything that touches the real Steam is behind `Driver`, so all of this runs in
//! tests with a Steam that's made up.

use crate::{guard, vault::Secret};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// What Steam's sign-in window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// There's no window, or nothing in it yet.
    Nothing,
    Loading,
    /// "Who's playing?"
    Picker,
    /// The boxes for the name and the password.
    Form,
    /// "Use the Steam app to confirm", with a way to enter a code instead.
    Phone,
    /// The five places for a code.
    Code,
    /// It says something was wrong.
    Wrong,
    /// Steam itself, signed in.
    Client,
}

/// What's in the sign-in window, counted. The button that leads back isn't, as it may be on any of them.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub inputs: usize,
    pub buttons: usize,
    /// How many of those are the same size, as the places for a code are.
    pub alike: usize,
    pub groups: usize,
    pub images: usize,
    pub texts: Vec<String>,
    pub total: usize,
}

/// Which of these buttons only leads back, by how wide and high they are: the first, if it's narrower than it's high and none of the
/// others is like it. The places for a code are narrow too, but there are five of them.
pub fn back(buttons: &[(i32, i32)]) -> Option<usize> {
    let first = *buttons.first()?;
    let like = |other: &&(i32, i32)| (other.0 - first.0).abs() <= 2 && (other.1 - first.1).abs() <= 2;
    (first.0 > 0 && first.0 < first.1 && !buttons[1..].iter().any(|other| like(&other))).then_some(0)
}

/// The most buttons there are of one size.
pub fn alike(buttons: &[(i32, i32)]) -> Vec<usize> {
    let like = |one: &(i32, i32)| (0..buttons.len()).filter(|at| (buttons[*at].0 - one.0).abs() <= 2 && (buttons[*at].1 - one.1).abs() <= 2).collect::<Vec<_>>();
    buttons.iter().map(like).max_by_key(Vec::len).unwrap_or_default()
}

/// The window has no names for its screens, so they're told apart by what's on them. The counts are from an older app, where they've
/// worked for a long time.
pub fn screen(look: &Look) -> Screen {
    let texts = look.texts.len();
    let says = |words: &[&str]| look.texts.iter().any(|text| words.iter().any(|word| text.to_lowercase().contains(word)));
    match look.total {
        0 => return Screen::Nothing,
        2 if look.inputs == 0 => return Screen::Loading,
        _ => {}
    }
    if look.inputs >= 2 && look.buttons >= 1 {
        return if says(&["check your password"]) { Screen::Wrong } else { Screen::Form };
    }
    if look.inputs > 0 {
        return Screen::Loading;
    }
    if says(&["enter a code instead"]) {
        return Screen::Phone;
    }
    let picker = says(&["who's playing", "who’s playing"]);
    if look.alike == 5 && look.groups == 0 && texts >= 3 && !picker {
        return Screen::Code;
    }
    if look.images == 1 && (look.buttons == 2 && says(&["error", "problem"]) || look.buttons == 1 && texts == 2) {
        return Screen::Wrong;
    }
    if picker || texts <= 2 && (look.images >= 2 || look.groups >= 2) {
        return Screen::Picker;
    }
    Screen::Loading
}

pub struct Job {
    pub login: String,
    pub password: Secret,
    pub secret: Secret,
    pub steam: Option<u64>,
    /// Whether Steam can sign it in without the password.
    pub remembered: bool,
    /// Whether Steam may remember it from now on.
    pub stay: bool,
    /// Whether to end Steam if it won't close by itself.
    pub force: bool,
    /// Whether friends are to see it as offline from now on, or not any more. None leaves it the way it is in Steam.
    pub offline: Option<bool>,
    pub quiet: bool,
}

/// How Steam should come up.
pub struct Start<'a> {
    pub job: &'a Job,
    /// Signing in by itself, rather than asking who it is.
    pub alone: bool,
}

pub trait Driver {
    /// Time that only goes forward.
    fn time(&self) -> Duration;
    /// Seconds since 1970.
    fn clock(&self) -> u64;
    fn rest(&mut self, long: Duration);
    fn running(&mut self) -> bool;
    /// Why its files can't be changed later on, if that's already known. Asked while Steam still runs.
    fn check(&mut self) -> Result<(), String>;
    /// Neither waits for Steam to be gone. False if it can't even be asked, such as one that runs as administrator.
    fn close(&mut self) -> bool;
    fn end(&mut self) -> bool;
    /// Only called while Steam isn't running.
    fn prepare(&mut self, start: &Start<'_>) -> Result<(), String>;
    fn launch(&mut self, quiet: bool) -> Result<(), String>;
    /// The short number of whoever is signed in.
    fn signed_in(&mut self) -> Option<u32>;
    fn screen(&mut self) -> Screen;
    /// These say whether they could.
    fn fill(&mut self, login: &str, password: &Secret, stay: bool) -> bool;
    fn other_account(&mut self) -> bool;
    fn code_instead(&mut self) -> bool;
    fn enter(&mut self, code: &str) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Closing,
    Opening,
    Password,
    Code,
    /// Someone has to say yes on their phone.
    Phone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    WrongPassword,
    WrongCode,
    NeedsPassword,
    WontClose,
    NoSteam,
    WrongAccount,
    Slow,
    Cancelled,
    Other(String),
}

const TICK: Duration = Duration::from_millis(150);
const CLOSING: Duration = Duration::from_secs(30);
const ENDING: Duration = Duration::from_secs(12);
const STARTING: Duration = Duration::from_secs(15);
/// Steam may well update itself first.
const OVERALL: Duration = Duration::from_secs(240);
/// How long someone has to find their phone.
const ON_PHONE: Duration = Duration::from_secs(300);
/// The form standing there this long after it was filled in means it wasn't taken.
const TAKEN: Duration = Duration::from_secs(20);
const CODE_TAKEN: Duration = Duration::from_secs(12);
/// Steam's window being there this long without saying who's in it.
const SETTLED: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;
const CLICKS: u32 = 6;
/// A code with less time than this left would run out on the way.
const TOO_LATE: u64 = 4;

/// Who's signed in now, if Steam says so. Runs until it's done, on a thread of its own.
pub fn run(job: &Job, steam: &mut impl Driver, stop: &AtomicBool, tell: &mut dyn FnMut(Stage)) -> Result<Option<u32>, Fail> {
    let target = job.steam.and_then(crate::steam::short);
    // Before anything is closed.
    if !job.remembered && job.password.is_empty() {
        return Err(Fail::NeedsPassword);
    }
    if !job.secret.is_empty() && guard::code(&job.secret, 0).is_none() {
        return Err(Fail::WrongCode);
    }
    let stopped = || if stop.load(Ordering::Relaxed) { Err(Fail::Cancelled) } else { Ok(()) };
    let running = steam.running();
    if running && target.is_some() && steam.signed_in() == target {
        // Only its window has to come up.
        steam.launch(false).map_err(Fail::Other)?;
        return Ok(target);
    }
    let started = steam.time();
    if running {
        steam.check().map_err(Fail::Other)?;
        tell(Stage::Closing);
        if !(if job.force { steam.end() } else { steam.close() }) {
            return Err(Fail::WontClose);
        }
        let since = steam.time();
        loop {
            while steam.running() {
                stopped()?;
                if steam.time() - since > if job.force { ENDING } else { CLOSING } {
                    return Err(Fail::WontClose);
                }
                steam.rest(TICK);
            }
            // Whatever it had open is let go of a moment later, and a new one that comes too early gives up.
            steam.rest(Duration::from_millis(600));
            // Someone may have opened it again by then, and it would write its own list over the one that's changed below.
            if !steam.running() {
                break;
            }
            stopped()?;
            if !(if job.force { steam.end() } else { steam.close() }) {
                return Err(Fail::WontClose);
            }
        }
    }
    stopped()?;
    steam.prepare(&Start { job, alone: job.remembered }).map_err(Fail::Other)?;
    tell(Stage::Opening);
    launch(job, steam, &stopped)?;

    let (mut filled, mut left_form) = (None, false);
    let (mut entered, mut last_code, mut tries) = (None, String::new(), 0);
    let (mut clicks, mut clicked) = (0, None::<Duration>);
    let (mut wrong, mut gone, mut client) = (0, None, None);
    let mut phone: Option<Duration> = None;
    let mut waited = Duration::ZERO;
    loop {
        stopped()?;
        steam.rest(TICK);
        let now = steam.time();
        if let Some(who) = steam.signed_in() {
            return if target.is_none_or(|target| target == who) { Ok(Some(who)) } else { Err(Fail::WrongAccount) };
        }
        if now - started > OVERALL + waited.min(ON_PHONE) {
            return Err(Fail::Slow);
        }
        // While it updates itself it's gone for a moment.
        if steam.running() {
            gone = None;
        } else if now - *gone.get_or_insert(now) > STARTING {
            return Err(Fail::Slow);
        }
        let shown = steam.screen();
        // Reading the window takes a moment, and nothing is pressed or typed in it any more after that.
        stopped()?;
        if shown != Screen::Client {
            client = None;
        }
        if shown != Screen::Wrong {
            wrong = 0;
        }
        if !matches!(shown, Screen::Phone | Screen::Code) && let Some(since) = phone.take() {
            waited += now - since;
        }
        if filled.is_some() && !matches!(shown, Screen::Form | Screen::Wrong) {
            left_form = true;
        }
        // Not more often than a page takes to change.
        let ready = clicked.is_none_or(|at| now - at > Duration::from_secs(2));
        match shown {
            Screen::Nothing | Screen::Loading => {}
            Screen::Client => {
                if now - *client.get_or_insert(now) > SETTLED {
                    return Ok(None);
                }
            }
            Screen::Wrong => {
                wrong += 1;
                // Seen three times, as pages look like all sorts of things while they change.
                if wrong >= 3 {
                    return Err(match (entered.is_some(), filled.is_some()) {
                        (true, _) => Fail::WrongCode,
                        (false, true) => Fail::WrongPassword,
                        // It never got that far: Steam has a problem of its own.
                        _ => Fail::Slow,
                    });
                }
            }
            Screen::Picker if ready => {
                if clicks >= CLICKS {
                    return Err(Fail::Slow);
                }
                // A page that's still loading may look like this one, and has nothing to press.
                if steam.other_account() {
                    (clicks, clicked) = (clicks + 1, Some(now));
                }
            }
            Screen::Form => match filled {
                None if job.password.is_empty() => return Err(Fail::NeedsPassword),
                None => {
                    tell(Stage::Password);
                    if steam.fill(&job.login, &job.password, job.stay) {
                        filled = Some(steam.time());
                    }
                }
                // Back again after a code: that's what wasn't right.
                Some(_) if entered.is_some() => return Err(Fail::WrongCode),
                Some(at) if left_form && now - at > Duration::from_secs(2) || now - at > TAKEN => return Err(Fail::WrongPassword),
                Some(_) => {}
            },
            Screen::Phone | Screen::Code if job.secret.is_empty() => {
                if phone.is_none() {
                    phone = Some(now);
                    tell(Stage::Phone);
                }
                // Counted as it goes, or time would run out while someone's still looking for it.
                if let Some(since) = phone.replace(now) {
                    waited += now - since;
                }
            }
            Screen::Phone if ready => {
                if clicks >= CLICKS {
                    return Err(Fail::Slow);
                }
                if steam.code_instead() {
                    (clicks, clicked) = (clicks + 1, Some(now));
                }
            }
            Screen::Code => {
                if entered.is_some_and(|at| now - at < CODE_TAKEN) {
                    continue;
                }
                if tries >= TRIES {
                    return Err(Fail::WrongCode);
                }
                tell(Stage::Code);
                let clock = steam.clock();
                let code = guard::code(&job.secret, clock).unwrap_or_default();
                // Steam takes each code once.
                if guard::left(clock) >= TOO_LATE && code != last_code && steam.enter(&code) {
                    (entered, last_code) = (Some(steam.time()), code);
                    tries += 1;
                }
            }
            Screen::Picker | Screen::Phone => {}
        }
    }
}

/// Steam started right after it closed may hand over to the one that's closing and be gone again, so it's watched for a moment.
fn launch(job: &Job, steam: &mut impl Driver, stopped: &dyn Fn() -> Result<(), Fail>) -> Result<(), Fail> {
    for _ in 0..TRIES {
        steam.launch(job.quiet).map_err(Fail::Other)?;
        let (since, mut up) = (steam.time(), None);
        while steam.time() - since < STARTING {
            stopped()?;
            steam.rest(TICK);
            if !steam.running() {
                up = None;
            } else if steam.time().saturating_sub(*up.get_or_insert(steam.time())) > Duration::from_secs(3) || steam.screen() != Screen::Nothing {
                return Ok(());
            }
        }
    }
    Err(Fail::Slow)
}
