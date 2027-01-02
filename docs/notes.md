# Notes on Swap

Another of your own Steam accounts in one click, from the taskbar. Windows, Rust, eframe/egui 0.38.

- `src/app` is what's seen: `popup_page.rs`, `list.rs`, `settings.rs`, `settings/account.rs`, `settings/adding.rs`, `door.rs`.
- `src/*.rs` is the store, the codes and the switching. `popup` is the crate shared in spirit with Mixer and Charge.
- Confirmations: `confirm.rs` (list, look inside, answer), `session.rs` (signing in for them), `web.rs` (Steam's own sites only; besides that only `renew/` goes online, if it's switched on), `pretend.rs` (a made-up Steam) and `src/app/confirm_page.rs` (the page). Steam is asked while that page is open, and once each time the popup opens how many are waiting for whoever is on the card (`glance`): only with the session that's kept, never with the password, at most every 15 seconds, quietly if it fails, and not at all with "Show waiting confirmations" off. An answer is sent once.
- The card by the clock: `src/app/card.rs` (what it says and looks like) and `popup/src/card.rs` (its window, the same as in Charge). Off until "Notify me" under the confirmations is switched on. Then Steam is asked every 30 seconds for whoever is signed in, the same quiet way as `glance`, and only while Swap is unlocked: it doesn't put off the locking, and locking takes the card away. What was there before is no news. The card only tells; pressing it opens Swap at that confirmation.
- Recovery codes: `src/app/settings/recovery.rs`. An account whose codes are made here lacks one (`lacks_recovery`) until it came with a maFile, was typed, or is said to be kept elsewhere. Whether a code is right can't be asked of Steam without using it up, so only its shape is looked at: an R and five digits. It's never shown again, only copied. It belongs to one key: another key takes it away, after a question. Steam's own way there is Steam Guard, the cog, Recovery code.
- "Appear offline" writes into Steam's own settings of an account just before it signs in. Swap keeps count of whom it did that to (`made_offline`) and only takes it back for them, so someone who's invisible by their own choice in Steam stays so.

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

## What's new

`CHANGELOG.md` has every version, newest first. It's written once and used three times: About shows the line below the newest heading,
GitHub's release has the whole entry, and `update.txt` gets its short lines from it.

- The heading is `## 0.0.0 · 1 January 2027`, and the line below it says the main thing in at most 60 characters, without markdown.
- Then what someone notices, a line each, about five at most. New things first.
- Small faults aren't listed one by one: "Bug fixes and improvements" covers them. One gets its own line only if people ran into it, or have to do something.

## New versions

A card above the popup asks once how someone wants them: automatically, only to be told, or not at all. Until there's an answer, and after a
no, GitHub is never asked for anything. The About page has a switch for each, and resetting the settings brings the card back. Someone who
answered in Kit isn't asked again here, and a copy from the Microsoft Store has neither card nor switches. With either switch on it asks
GitHub right away and then once a day, for one small text beside the newest release, `update.txt`. GitHub sees the name Swap and an
address, as with any download, and nothing else.

- `renew/` does the work and has no window code: looking, getting, checking, putting in place. `popup/src/notice.rs` is what's seen: a
  dot on the icon, a badge on the popup's corner, the page it opens, a line in the menu, and the card and switch on the About page.
  Both are the same in every app.
- With "Update automatically" on, a new version is got and put in place by itself, but only while everything is locked and nothing's open, and not over a
  game or a film. Without internet it tries again later without a word. A version that didn't start isn't tried a second time by itself.
  Kit leaves an app that's running and does this alone, so the two never do it at once.
- Leaving the badge alone changes nothing. **Later** hides it for that version; the menu and the About page still have the update. The
  badge comes back with the next version.
- `update.txt` says the version, the size and the SHA-256 of the program, and is signed (ECDSA, P-256, by Windows' own code). The public
  half of the key is `KEYS` in `renew/src/lib.rs`. The other half is only on the PC that makes the releases, where Windows doesn't give
  it out. Another app's text, an older version, or a text or program with one bit changed is refused before anything is run. Windows'
  virus scanner sees it too.
- The new program is put beside the old one, the locked store and the settings are copied to `previous`, and the two change names. If the new one doesn't say
  within a minute that it has started, the old one and its files come back. Otherwise the old one stays as `Swap (previous).exe`.
- Swap locks before the new one starts, and waits as long as someone's being signed in or something's typed.

A release, on the PC with the key:

1. The tag `v0.3.0` makes GitHub test, build and put up a draft, which nobody else sees. The build's log has the SHA-256 of `Swap.exe`.
2. Download `Swap.exe` from the draft and compare: `Get-FileHash Swap.exe` has to say the same as the log.
3. Sign it with the tool there, which writes `update.txt`, and upload that to the draft.
4. Only then publish the draft as the latest release. Apps look at the latest one only, and one without `update.txt` tells nobody anything.

`cargo test -p renew --features renew/trial` runs the whole of it with programs that take each other's place. With that feature
`RENEW_FROM` and `RENEW_KEY` say whom to ask and which key counts; the real program doesn't have it.

## The links in About

Below the version are the app's page on taskbar.cc, its source code and an address to write to (`popup/src/links.rs`, the same file in every app).
The app itself doesn't go online for them: a press hands the address to the browser, or to whatever someone writes mail with. As not every
PC has that, the button then shows the address for a few seconds.

The row below them says what the newest version brought: the first line of `CHANGELOG.md`, which is built into the program. A press
opens the whole list on GitHub. A test holds that the list starts with the version in `Cargo.toml`. While a new version waits, its card
has that place.

## Linux

- `popup/src/linux` is the part all the apps share (the icon, the window, keys, the clipboard, the keyring), and `src/linux.rs` is this app's own. Windows' code is as it was: everything else sits behind `cfg`. Words that differ go through `here(windows, linux)`, and the tests see those of Windows.
- The window goes through X11, also on Wayland: only there may a program put its popup beside the bar. Started once more, the app opens its popup, so any desktop can put it on a key.
- Keys are locked with the desktop's keyring (Secret Service). Without one nothing secret is written.
- `linux/pack.py` makes the `.deb` and the `.tar.gz`, `linux/try.sh` installs one and starts it, and `linux/THIRD-PARTY.txt` lists what's built into the program there.
- A release has a tag of its own, `linux-v` and the version, and is never marked as the latest: that's where the apps on Windows look for theirs. GitHub makes a draft with the text in `linux/news.md`. The link in the README goes to that release, so it changes along.

### New versions on Linux

The card, the switches and the code are the same as on Windows, and so is the key. What's different is in `renew/src/linux`:

- The signed text is in this repository: `linux/new/deb.txt` for the package and `linux/new/tar.txt` for the archive. It's only put there
  once the release is public. Without it nobody is told anything.
- Each text names what it's for, "Swap for Linux" or "Swap for Linux, deb", so none of them goes for the other, for another app or for Windows.
- Unpacked somewhere you may write, Swap swaps its own program, as on Windows. The old one stays beside it as `swap (previous)`.
- The `.deb` is the system's. It brings a small program, `renew-swap`, which the system runs as its administrator through `pkexec`. That
  one trusts nothing it's handed: it checks the signature and the sum once more, takes only this app's package and nothing older than
  what's there, and lets `apt-get` install it. As it can do nothing else, whoever sits at the computer isn't asked for a password
  (`allow_active` in the rule that `linux/pack.py` writes). Anyone else is.
- A copy that came some other way, such as a package somebody else made, has neither card nor switches.
- By itself it only happens while nothing of Swap can be seen, nothing fills the screen, and what was copied here last isn't needed anymore.

A release for Linux: the draft's two files are compared with the build's log and signed, each for its own name:
`sign "Swap for Linux" 0.9.1 Swap-0.9.1-linux.tar.gz` and `sign "Swap for Linux, deb" 0.9.1 Swap-0.9.1.deb`. Publish the release, never as the
latest, and only then commit the two texts to `linux/new`.
