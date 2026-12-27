//! Fills a folder with a made-up Steam and made-up accounts, for trying the app by hand:
//! `cargo run --example made_up -- <folder>`, then start Swap with `SWAP_DIR=<folder>/own` and `SWAP_STEAM=<folder>/steam`.
//! The master password is `madeup12`.

use std::path::{Path, PathBuf};
use swap::vault::{self, Account, Contents, Lock, Secret};

const NAMES: [&str; 11] = ["Northwind", "Hollowpine", "Lowtide", "Moonmoth", "Kestrel", "Emberfall", "Farorbit", "Fernway", "Dustline", "Rosewell", "Voltaire"];
const KEYS: [&str; 3] = ["cnOgv/KdpLoP6Nbh0GMkXkPXALQ=", "AAECAwQFBgcICQoLDA0ODxAREhM=", "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA="];

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() { copy_all(&entry.path(), &to) } else { _ = std::fs::copy(entry.path(), to).unwrap() }
    }
}

fn main() {
    let folder = PathBuf::from(std::env::args_os().nth(1).expect("which folder?"));
    assert!(!folder.exists(), "that folder is already there");
    copy_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steam"), &folder.join("steam"));
    let own = folder.join("own");
    std::fs::create_dir_all(&own).unwrap();
    let account = |(at, name): (usize, &&str)| Account {
        id: format!("a{at}"),
        login: format!("{}_demo", name.to_lowercase()),
        password: Secret::new("made up"),
        secret: Secret::new(if at == 4 { "" } else { KEYS[at % 3] }),
        identity: Secret::new(if at == 2 { "" } else { "CwsLCwsLCwsLCwsLCwsLCwsLCws=" }),
        persona: name.to_string(),
        favourite: at == 1,
        ..Default::default()
    };
    let mut contents = Contents { accounts: NAMES.iter().enumerate().map(account).collect(), ..Default::default() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    vault::save(&own, &mut contents, &mut Lock::new("madeup12").unwrap(), now).unwrap();
}
