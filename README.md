<p align="center"><img src="docs/banner.webp" alt="Swap: your other Steam account in one click"></p>

<p align="center"><a href="https://github.com/matisseduffield/swap/releases/latest/download/Swap.exe"><img src="docs/download.webp" width="260" alt="Download for Windows"></a><br>
<sub>One small program. No installer, and no account besides your Steam ones.</sub></p>

- **Change accounts** from the taskbar. Steam closes and comes back signed in to the other one.
- **Steam Guard codes** for each account. Click the code to copy it.
- **Confirmations.** Look inside a trade or a sale, then approve it, or approve them all. The popup says how many are waiting, and a small card can tell you when a new one comes.
- **Recovery codes.** An amber shield marks each account that has none. Type it in and it's kept with the rest, and Swap warns you before the only copy goes.
- **Locked.** Everything is encrypted on your PC with your master password. Swap only talks to Steam, and to GitHub for new versions if you say yes to that.

<p align="center"><img src="docs/moving.webp" width="100%" align="top" alt="Swap moving: one click to switch, codes built in, trades approved"><img src="docs/accounts.webp" width="100%" align="top" alt="Accounts: Each with its code, games and friend code"><img src="docs/confirmations.webp" width="100%" align="top" alt="Confirmations: See what you give and get before you approve"><img src="docs/card.webp" width="100%" align="top" alt="Tells you when a trade is waiting: What you give and get, on a small card by the clock"></p>

> [!IMPORTANT]
> Only your master password opens it, and nobody can reset it. We tested it: wrong passwords and changed files are refused, and nothing in the file can be read without it. Keep your Steam recovery codes somewhere safe too.

Windows may warn the first time, because the program isn't signed: choose **More info**, then **Run anyway**.

**On Linux?** There's a [version for Linux](https://github.com/matisseduffield/swap/releases/tag/linux-v0.9.0) too. It's new: tried on virtual desktops, but not on a real Linux PC yet.

## What's new

[Every version, newest first](CHANGELOG.md).

## Build it yourself

With Rust 1.95 or newer: `cargo build --release`. More in the [notes](docs/notes.md).

## Licence

[MIT](LICENSE). Steam and its logo belong to Valve. Games, cards and items in the pictures belong to their makers. Other people's code is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

<br>

<p align="center"><sub><a href="https://taskbar.cc">More small apps for the taskbar</a></sub><br>
<a href="https://github.com/matisseduffield/kit"><img src="https://raw.githubusercontent.com/matisseduffield/kit/main/assets/icon.png" width="48" title="Kit" alt="Kit: gets, updates and backs up all of them"></a>
<a href="https://github.com/matisseduffield/stash"><img src="https://raw.githubusercontent.com/matisseduffield/stash/main/assets/icon.png" width="48" title="Stash" alt="Stash: passwords and codes"></a>
<a href="https://github.com/matisseduffield/charge"><img src="https://raw.githubusercontent.com/matisseduffield/charge/main/assets/icon.png" width="48" title="Charge" alt="Charge: battery levels"></a>
<a href="https://github.com/matisseduffield/mixer"><img src="https://raw.githubusercontent.com/matisseduffield/mixer/main/assets/icon.png" width="48" title="Mixer" alt="Mixer: volume for each app"></a>
<a href="https://github.com/matisseduffield/clips"><img src="https://raw.githubusercontent.com/matisseduffield/clips/main/assets/icon.png" width="48" title="Clips" alt="Clips: clipboard history"></a>
<a href="https://github.com/matisseduffield/scenes"><img src="https://raw.githubusercontent.com/matisseduffield/scenes/main/assets/icon.png" width="48" title="Scenes" alt="Scenes: sound, screens and apps"></a>
<a href="https://github.com/matisseduffield/tidy"><img src="https://raw.githubusercontent.com/matisseduffield/tidy/main/assets/icon.png" width="48" title="Tidy" alt="Tidy: drives and startup"></a>
<a href="https://github.com/matisseduffield/snap"><img src="https://raw.githubusercontent.com/matisseduffield/snap/main/assets/icon.png" width="48" title="Snap" alt="Snap: screenshots"></a></p>
