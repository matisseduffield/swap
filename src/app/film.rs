//! Only in the copy that's filmed (`--features film`): everything in it is made up and lies beside the program, and it starts the
//! same way every time. It has another name, so it never meets the real one.

use super::local::Source;
use std::path::{Path, PathBuf};
use swap::{
    sounds::{self, Sound, Volume},
    vault::{self, Account, Contents, Lock, Secret},
};

const PASSWORD: &str = "madeup12";
const KEYS: [&str; 3] = ["cnOgv/KdpLoP6Nbh0GMkXkPXALQ=", "AAECAwQFBgcICQoLDA0ODxAREhM=", "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA="];
const NAMES: [&str; 11] = ["Northwind", "Hollowpine", "Lowtide", "Moonmoth", "Kestrel", "Emberfall", "Farorbit", "Fernway", "Dustline", "Rosewell", "Voltaire"];

/// The folder for its files, and the made-up Steam.
pub fn set() -> (PathBuf, Source) {
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).expect("it lies somewhere");
    let (own, steam) = (beside.join("files"), beside.join("steam"));
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(&own).expect("its own folder");
    let _ = std::fs::copy(beside.join("start.json"), steam.join("made-up.json"));
    let account = |(at, name): (usize, &&str)| Account {
        id: format!("a{at}"),
        login: format!("{}_demo", name.to_lowercase()),
        password: Secret::new("made up"),
        secret: Secret::new(KEYS[at % 3]),
        identity: Secret::new("CwsLCwsLCwsLCwsLCwsLCwsLCws="),
        persona: name.to_string(),
        favourite: at == 1,
        ..Default::default()
    };
    let mut contents = Contents { accounts: NAMES.iter().enumerate().map(account).collect(), ..Default::default() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut lock = Lock::new(PASSWORD).expect("a lock");
    vault::save(&own, &mut contents, &mut lock, now).expect("the made-up accounts");
    std::fs::write(own.join("settings.json"), r#"{"sounds": true}"#).expect("its settings");
    let heard = beside.join("sounds");
    let _ = std::fs::create_dir_all(&heard);
    for which in [Sound::Copy, Sound::Open, Sound::Wrong, Sound::Lock, Sound::Switch, Sound::Done, Sound::Gone] {
        let _ = std::fs::write(heard.join(format!("{which:?}.wav").to_lowercase()), sounds::wav(which, Volume::Normal));
    }
    (own, Source { folder: steam, made_up: true })
}
