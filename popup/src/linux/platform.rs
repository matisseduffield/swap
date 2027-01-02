//! What this app hears and asks for on Linux. All of the work is in `desk`.

pub use crate::desk::*;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event { Opened { menu: bool }, Shown, Closed, Beside, Middle, Refused, Locked, Due, Quit }

fn heard(what: Heard) -> Option<Event> {
    Some(match what {
        Heard::Opened { menu } => Event::Opened { menu },
        Heard::Again | Heard::Keys(_) => Event::Opened { menu: false },
        Heard::Shown => Event::Shown,
        Heard::Closed => Event::Closed,
        Heard::Beside => Event::Beside,
        Heard::Middle => Event::Middle,
        Heard::Refused(_) => Event::Refused,
        Heard::Locked => Event::Locked,
        Heard::Due => Event::Due,
        Heard::Quit => Event::Quit,
        _ => return None,
    })
}

pub fn start_shell(window: Window, tell: impl Fn(Event) + Send + Sync + 'static) {
    keys_open(true);
    start(window, move |what| _ = heard(what).map(&tell));
}

/// Which keys open the popup from anywhere, if any. `Event::Refused` comes if another program has them.
pub fn set_shortcut(keys: Option<(u32, u32)>) {
    set_all_keys(&[keys]);
}

/// Opens the popup where it was last.
pub fn show_popup() {
    open_popup();
}

/// The names of the open windows of a program. On Wayland only of those that go through X, as Steam's do.
pub fn windows_named(program: &str) -> Vec<String> {
    let Some(x) = x().filter(|_| is_real()) else { return vec![] };
    let words = |window, kind: u32| x.line.get_property(false, window, kind, AtomEnum::ANY, 0, 256).ok().and_then(|asked| asked.reply().ok()).map(|found| String::from_utf8_lossy(&found.value).into_owned()).unwrap_or_default();
    x.numbers(x.root, "_NET_CLIENT_LIST").unwrap_or_default().into_iter()
        .filter(|window| words(*window, AtomEnum::WM_CLASS.into()).to_lowercase().split('\0').any(|name| name.starts_with(program)))
        .map(|window| x.atom("_NET_WM_NAME").map(|name| words(window, name)).filter(|name| !name.is_empty()).unwrap_or_else(|| words(window, AtomEnum::WM_NAME.into())))
        .collect()
}

/// Only Windows has one that has to be closed from here. The desktop's stays until the person closes it, and what they choose is let go of.
pub fn this_thread() -> u32 { 0 }
pub fn close_dialogs(_: u32) {}

/// Kit on Linux asks the app itself.
pub fn say_free(_: bool) {}

/// The desktop decides by itself when its messages are shown.
pub fn is_taken() -> bool { false }
