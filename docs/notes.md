# Notes on Swap

Another of your own Steam accounts in one click, from the taskbar. Windows, Rust, eframe/egui 0.38.

- `src/app` is what's seen: `popup_page.rs`, `list.rs`, `settings.rs`, `settings/account.rs`, `settings/adding.rs`, `door.rs`.
- `src/*.rs` is the store, the codes and the switching. `popup` is the crate shared in spirit with Mixer and Charge.
- Confirmations: `confirm.rs` (list, look inside, answer), `session.rs` (signing in for them), `web.rs` (the only way to the internet, Steam's own sites only), `pretend.rs` (a made-up Steam) and `src/app/confirm_page.rs` (the page). Steam is only asked while that page is open, and an answer is sent once.

## Windows' own taskbar, and others

`popup/src/taskbar.rs` finds out whose bar is in use. With Windows' own the popup stays 8 px from it, also on a small screen, from under the ^ arrow, and with a bar that hides by itself or sits on another edge. White parts of the icon turn dark on a light bar. If the icon is under the ^ arrow, one message says so, once ever (`tip-shown` beside the settings). With another bar, such as Smooth, none of that counts: the popup stands on the bar and the icon stays as it was.

`popup/src/watch.rs`: a popup that Windows never gave the focus goes when someone clicks beside it or another program comes to the front. It looks only until it has the focus or is closed.

## Building
Rust 1.95 or newer: `cargo build --release`. The program is `target\release\swap.exe`.

## Trying it without real accounts
- `cargo run --example made_up -- <new folder>` makes a made-up Steam and store (master password `madeup12`).
- Start with `SWAP_DIR=<folder>/own` and `SWAP_STEAM=<folder>/steam`. The real Steam is then never looked at.
- `cargo test --workspace` for the tests.
- `SWAP_PICTURES=<folder> cargo test --bin swap pictures -- --ignored` draws every page.

In the moving picture on the page, the app's own code drew its windows, with made-up content. The desktop, pointer and captions were drawn around them, and some waits are shorter than in real life. It isn't a recording of a screen.
