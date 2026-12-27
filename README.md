<p align="center"><img src="docs/banner.webp" alt="Swap: your other Steam account in one click"></p>

<p align="center"><b><a href="https://github.com/matisseduffield/swap/releases/latest/download/Swap.exe">Download for Windows</a></b><br>
<sub>One small program. No installer, and no account besides your Steam ones.</sub></p>

- **Change accounts** from the taskbar. Steam closes and comes back signed in to the other one.
- **Steam Guard codes** for each account. Click the code to copy it.
- **Confirmations.** Look inside a trade or a sale, then approve it, or approve them all.
- **Locked.** Everything is encrypted on your PC with your master password. Swap only ever talks to Steam.

<p align="center"><img src="docs/settings.png" width="760" alt="Swap's settings"></p>

> [!IMPORTANT]
> Keep your Steam recovery codes somewhere safe: nobody can reset your master password, and the encryption hasn't been checked by an outside expert yet. Swap isn't made or endorsed by Valve.

Windows may warn the first time, because the program isn't signed: choose **More info**, then **Run anyway**.

## Build it yourself

With Rust 1.95 or newer: `cargo build --release`. More in the [notes](docs/notes.md).

## Licence

[MIT](LICENSE). Steam and its logo belong to Valve. Other people's code is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).
