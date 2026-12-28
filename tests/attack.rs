//! What someone with a copy of the file could try. Made-up data only.

use std::{collections::HashSet, fs, path::PathBuf};
use swap::vault::{self, Account, Contents, Lock, OpenError, Secret};

const MASTER: &str = "Purple-Kettle 47 über Mond";
const NOW: u64 = 1_798_300_000;
/// Each of these is in the store, and none of it may be seen from outside.
const WORDS: [&str; 7] = ["northwind_demo", "Zq7#mossy-Password-19", "cnOgv/KdpLoP6Nbh0GMkXkPXALQ=", "R2FyZGVuTGFudGVybjEyMzQ1Ng==", "R48291", "eyJhbGciOiJFZERTQSJ9.made-up-session", "Lantern Fox"];

fn store() -> Contents {
    let [login, password, secret, identity, recovery, session, name] = WORDS;
    let one = Account {
        id: "a1".into(), login: login.into(), password: Secret::new(password), secret: Secret::new(secret), identity: Secret::new(identity),
        recovery: Secret::new(recovery), session: Secret::new(session), steam: Some(76_561_197_960_365_728), name: name.into(), persona: name.into(), ..Default::default()
    };
    Contents { accounts: vec![one], saved: 0 }
}

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("swap-attack-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    path
}

fn file(name: &str) -> (PathBuf, Vec<u8>) {
    let at = folder(name);
    vault::save(&at, &mut store(), &mut Lock::new(MASTER).unwrap(), NOW).unwrap();
    let bytes = fs::read(vault::file(&at)).unwrap();
    (at, bytes)
}

fn every_file(folder: &std::path::Path) -> Vec<PathBuf> {
    fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).flat_map(|p| if p.is_dir() { every_file(&p) } else { vec![p] }).collect()
}

/// Whether any stretch of it is there, plain or as Windows writes text.
fn shows(bytes: &[u8], word: &str) -> bool {
    let long = word.len().min(8);
    let wide: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    word.as_bytes().windows(long).chain(wide.windows(long * 2)).any(|piece| bytes.windows(piece.len()).any(|w| w == piece))
}

#[test]
fn nothing_readable_is_in_any_file() {
    let at = folder("plain");
    let (mut contents, mut lock) = (store(), Lock::new(MASTER).unwrap());
    assert!(shows(&serde_json::to_vec(&contents).unwrap(), WORDS[1]), "it does see it");
    for day in 0..3 {
        vault::save(&at, &mut contents, &mut lock, NOW + day * 86_400).unwrap();
    }
    let files = every_file(&at);
    assert!(files.len() >= 4, "{files:?}");
    for path in files {
        let bytes = fs::read(&path).unwrap();
        for word in WORDS.iter().chain([&MASTER, &"76561197960365728", &"password", &"accounts"]) {
            assert!(!shows(&bytes, word), "{word} in {}", path.display());
        }
    }
    let _ = fs::remove_dir_all(at);
}

#[test]
fn passwords_that_are_nearly_right() {
    let (at, bytes) = file("near");
    assert!(vault::open(&bytes, MASTER).is_ok());
    let mut all: Vec<String> = [&MASTER.to_uppercase(), &MASTER.to_lowercase(), &MASTER[1..], &MASTER[..MASTER.len() - 1], "", " ", "password"].map(str::to_owned).into();
    all.extend([format!("{MASTER} "), format!(" {MASTER}"), format!("{MASTER}\0"), MASTER.replace('ü', "u\u{308}"), MASTER.replace('ü', "u")]);
    for i in 0..MASTER.chars().count() {
        all.push(MASTER.chars().enumerate().map(|(n, c)| if n == i { if c == 'x' { 'y' } else { 'x' } } else { c }).collect());
    }
    for guess in all {
        assert_eq!(vault::open(&bytes, &guess).err(), Some(OpenError::WrongPassword), "{guess:?}");
    }
    let _ = fs::remove_dir_all(at);
}

/// With the right password, so that nothing but the seal can say no. Every byte, apart from the memory and time it asks for.
#[test]
#[ignore = "opening it thousands of times takes minutes"]
fn any_changed_byte_is_noticed_with_the_right_password() {
    let (at, bytes) = file("bytes");
    let places: Vec<usize> = (0..bytes.len()).filter(|at| !(24..36).contains(at)).collect();
    std::thread::scope(|scope| {
        for part in places.chunks(places.len().div_ceil(4)) {
            let bytes = &bytes;
            scope.spawn(move || {
                for &at in part {
                    let mut bad = bytes.clone();
                    bad[at] ^= 1 << (at % 8);
                    assert!(vault::open(&bad, MASTER).is_err(), "byte {at}");
                }
            });
        }
    });
    for extra in [&[0u8][..], b" ", &[7; 16]] {
        assert!(vault::open(&[&bytes[..], extra].concat(), MASTER).is_err());
    }
    let _ = fs::remove_dir_all(at);
}

/// Two saves with the same random number would give both away.
#[test]
fn no_random_number_comes_twice() {
    let (at, mut contents, mut lock) = (folder("nonces"), store(), Lock::new(MASTER).unwrap());
    let (mut nonces, mut starts) = (HashSet::new(), HashSet::new());
    for _ in 0..300 {
        vault::save(&at, &mut contents, &mut lock, NOW).unwrap();
        let bytes = fs::read(vault::file(&at)).unwrap();
        assert!(nonces.insert(bytes[36..60].to_vec()) && starts.insert(bytes[60..76].to_vec()));
    }
    let _ = fs::remove_dir_all(at);
}

/// For other people's code to read. `ATTACK_SAMPLE=<path>` turns it on.
#[test]
fn a_file_for_others() {
    let Some(path) = std::env::var_os("ATTACK_SAMPLE") else { return };
    let (at, bytes) = file("others");
    fs::write(path, bytes).unwrap();
    let _ = fs::remove_dir_all(at);
}
