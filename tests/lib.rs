use std::{
    cell::Cell,
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use swap::{
    bring, disk, guard,
    order::{self, Seen},
    prefs::{Prefs, Sort, Then},
    steam,
    switch::{Driver, Fail, Job, Look, Screen, Stage, Start, run, screen},
    vault::{self, Account, Contents, Lock, OpenError, Secret},
    vdf,
};

const SECRET: &str = "cnOgv/KdpLoP6Nbh0GMkXkPXALQ=";
const NOW: u64 = 1_798_300_000;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("swap-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn account(login: &str) -> Account {
    Account { id: vault::new_id(), login: login.into(), password: Secret::new("made up"), ..Default::default() }
}

// ---------------------------------------------------------------- the store

#[test]
fn it_opens_with_its_password_only() {
    let at = folder("opens");
    let mut contents = Contents { accounts: vec![account("northwind_demo")], saved: 0 };
    let mut lock = Lock::new("correct horse").unwrap();
    vault::save(&at, &mut contents, &mut lock, NOW).unwrap();
    let bytes = vault::read(&vault::file(&at)).unwrap();
    assert_eq!(vault::open(&bytes, "correct horse").unwrap().0, contents);
    assert_eq!(vault::open(&bytes, "Correct horse").err(), Some(OpenError::WrongPassword));
    assert!(lock.fits("correct horse") && !lock.fits("correct horsf"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.contains("northwind") && !text.contains("made up"));
    assert_eq!((bytes.len() - 36 - 24 - 16) % 1024, 0);
}

#[test]
fn a_changed_byte_anywhere_is_noticed() {
    let at = folder("bytes");
    let mut lock = Lock::new("correct horse").unwrap();
    vault::save(&at, &mut Contents::default(), &mut lock, NOW).unwrap();
    let good = vault::read(&vault::file(&at)).unwrap();
    // A piece of each part: magic, salt, costs, nonce, contents, tag. The first byte of the memory cost keeps it cheap.
    for place in [0, 10, 24, 40, 100, good.len() - 1] {
        let mut bad = good.clone();
        bad[place] ^= 1;
        assert!(vault::open(&bad, "correct horse").is_err(), "{place}");
    }
    for cut in [0, 7, 36, 59, 75, good.len() - 1] {
        assert!(vault::open(&good[..cut], "correct horse").is_err(), "{cut}");
    }
    let mut greedy = good.clone();
    greedy[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(vault::open(&greedy, "correct horse").err(), Some(OpenError::Unreadable));
    assert!(vault::is_broken(&greedy) && vault::is_broken(&[0; 2000]) && !vault::is_broken(&good));
}

#[test]
fn copies_are_kept_and_a_strange_file_is_set_aside() {
    let at = folder("copies");
    let mut contents = Contents::default();
    let mut lock = Lock::new("correct horse").unwrap();
    for day in 0..14 {
        contents.accounts.push(account(&format!("a{day}")));
        vault::save(&at, &mut contents, &mut lock, NOW + day * 86_400).unwrap();
        vault::save(&at, &mut contents, &mut lock, NOW + day * 86_400 + 60).unwrap();
    }
    let names = || fs::read_dir(vault::backups(&at)).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert_eq!(names().len(), 11, "{:?}", names());
    // Another one in its place, such as from a synced folder: it may be the only one there is.
    let mut other = Contents { accounts: vec![account("other")], saved: 0 };
    let elsewhere = folder("elsewhere");
    vault::save(&elsewhere, &mut other, &mut Lock::new("another one").unwrap(), NOW).unwrap();
    fs::copy(vault::file(&elsewhere), vault::file(&at)).unwrap();
    vault::save(&at, &mut contents, &mut lock, NOW + 20 * 86_400).unwrap();
    let aside = names().into_iter().find(|name| name.len() > "accounts 2026-12-27.dat".len()).unwrap();
    let kept = vault::read(&vault::backups(&at).join(aside)).unwrap();
    assert_eq!(vault::open(&kept, "another one").unwrap().0, other);
    // Broken by a power cut: the latest copy still opens.
    fs::write(vault::file(&at), [0; 500]).unwrap();
    let spare = vault::read(&vault::spares(&at)[0]).unwrap();
    assert_eq!(vault::open(&spare, "correct horse").unwrap().0, contents);
}

#[test]
fn a_new_master_password_locks_out_the_old_one() {
    let at = folder("change");
    let mut contents = Contents { accounts: vec![account("a")], saved: 0 };
    let mut lock = Lock::new("the first one").unwrap();
    vault::save(&at, &mut contents, &mut lock, NOW).unwrap();
    let mut lock = Lock::new("the second one").unwrap().replacing(&lock);
    vault::save(&at, &mut contents, &mut lock, NOW + 5).unwrap();
    let bytes = vault::read(&vault::file(&at)).unwrap();
    assert!(vault::open(&bytes, "the first one").is_err());
    assert!(vault::open(&bytes, "the second one").is_ok());
}

#[test]
fn secrets_dont_show_up_in_messages() {
    let text = format!("{:?}", account("a"));
    assert!(text.contains("(secret)") && !text.contains("made up"));
}

#[test]
fn days_are_right() {
    assert_eq!(vault::date(0), "1970-01-01");
    assert_eq!(vault::date(951_782_400), "2000-02-29");
    assert_eq!(vault::date(1_798_329_600), "2026-12-27");
}

// ---------------------------------------------------------------- codes

#[test]
fn codes_are_what_steam_expects() {
    assert_eq!(guard::code(&Secret::new(SECRET), 1_464_047_497).as_deref(), Some("TWR4W"));
    let hex = "7273a0bff29da4ba0fe8d6e1d063245e43d700b4";
    for other in [&*SECRET.replace('/', "_"), &*SECRET.replace("=", ""), &*format!("\"{}\"", SECRET.replace("/", "\\/")), &*format!(" {SECRET}\n"), hex, &*hex.to_uppercase()] {
        assert_eq!(guard::code(&Secret::new(other), 1_464_047_497).as_deref(), Some("TWR4W"), "{other}");
    }
    for bad in ["", "hello", "cnOgv", "not a secret at all!", "cnOgv/KdpLoP6Nbh0GMkXkPXALQcnOg"] {
        assert!(!guard::is_secret(bad), "{bad}");
    }
    assert_eq!((guard::left(60), guard::left(61), guard::left(89)), (30, 29, 1));
}

// ---------------------------------------------------------------- Steam's files

const LOGINS: &str = "\"users\"\n{\n\t\"76561197960365728\"\n\t{\n\t\t\"AccountName\"\t\t\"northwind_demo\"\n\t\t\"PersonaName\"\t\t\"North \\\"W\\\" ind\"\n\t\t\"RememberPassword\"\t\t\"1\"\n\t\t\"WantsOfflineMode\"\t\t\"0\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t\t\"AllowAutoLogin\"\t\t\"1\"\n\t\t\"Timestamp\"\t\t\"1798200000\"\n\t}\n\t\"76561197960465728\"\n\t{\n\t\t\"AccountName\"\t\t\"hollowpine_demo\"\n\t\t\"PersonaName\"\t\t\"Hollowpine\"\n\t\t\"RememberPassword\"\t\t\"1\"\n\t\t\"mostrecent\"\t\t\"0\"\n\t\t\"Timestamp\"\t\t\"1798100000\"\n\t}\n}\n";

#[test]
fn accounts_are_read() {
    let users = steam::users(LOGINS);
    assert_eq!(users.len(), 2);
    assert_eq!((users[0].persona.as_str(), users[0].remembered, users[0].time), ("North \"W\" ind", true, 1_798_200_000));
    assert_eq!(steam::short(users[1].id), Some(200_000));
    assert!(steam::users("\"users\" { \"7656").is_empty());
}

#[test]
fn choosing_someone_changes_nothing_else() {
    let next = steam::choose(LOGINS, Some(steam::long(200_000))).unwrap();
    let pairs = vdf::read(&next).unwrap();
    let get = |id: &str, name: &str| vdf::value(&next, &pairs, &["users", id, name]).unwrap();
    assert_eq!((get("76561197960365728", "MostRecent"), get("76561197960365728", "AllowAutoLogin")), ("0".into(), "0".into()));
    assert_eq!((get("76561197960465728", "MostRecent"), get("76561197960465728", "AllowAutoLogin")), ("1".into(), "1".into()));
    // Still remembered, all of them.
    assert_eq!(steam::users(&next).iter().filter(|user| user.remembered).count(), 2);
    assert_eq!(steam::users(&next), steam::users(LOGINS));
    let nobody = steam::choose(&next, None).unwrap();
    assert!(!nobody.contains("AllowAutoLogin\"\t\t\"1"));
    assert_eq!(steam::choose(&nobody, None).unwrap(), nobody);
    assert!(steam::choose(&LOGINS[..300], None).is_none(), "half a file is left alone");
}

#[test]
fn values_are_put_where_they_belong() {
    let text = "\"a\"\n{\n\t\"b\"\n\t{\n\t\t\"c\"\t\t\"1\"\n\t}\n}\n";
    assert_eq!(vdf::set(text, &["A", "B", "C"], "2").unwrap(), text.replace("\"1\"", "\"2\""));
    let more = vdf::set(text, &["a", "x", "y", "z"], "say \"hi\" \\ bye").unwrap();
    let pairs = vdf::read(&more).unwrap();
    assert_eq!(vdf::value(&more, &pairs, &["a", "x", "y", "z"]).unwrap(), "say \"hi\" \\ bye");
    assert_eq!(vdf::value(&more, &pairs, &["a", "b", "c"]).unwrap(), "1");
    assert!(more.starts_with("\"a\"\n{\n\t\"b\"\n\t{\n\t\t\"c\"\t\t\"1\"\n\t}\n\t\"x\"\n\t{\n\t\t\"y\"\n\t\t{\n\t\t\t\"z\""), "{more}");
    let tight = vdf::set("\"a\" { \"b\" \"1\" }", &["a", "c"], "2").unwrap();
    assert_eq!(vdf::value(&tight, &vdf::read(&tight).unwrap(), &["a", "c"]).unwrap(), "2");
    let bare = vdf::set("", &["a", "c"], "2").unwrap();
    assert_eq!(vdf::value(&bare, &vdf::read(&bare).unwrap(), &["a", "c"]).unwrap(), "2");
    for odd in ["\"a\"", "\"a\" {", "}", "\"a", "\"a\" \"b\\", "{ }"] {
        assert!(vdf::read(odd).is_none(), "{odd}");
    }
    assert!(vdf::read(&"\"a\" {".repeat(5000)).is_none(), "very deep doesn't run out of room");
}

const LOCAL: &str = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Name\"\t\t\"North\"\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"10\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"86400\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"90\"\n\t\t\t\t\t}\n\t\t\t\t\t\"20\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1798000000\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"900\"\n\t\t\t\t\t}\n\t\t\t\t\t\"30\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"cloud\"\n\t\t\t\t\t\t{\n\t\t\t\t\t\t}\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

#[test]
fn games_come_most_played_first() {
    let games = steam::games(LOCAL);
    assert_eq!(games.iter().map(|g| (g.app, g.minutes, g.last)).collect::<Vec<_>>(), [(20, 900, 1_798_000_000), (10, 90, 0)]);
}

#[test]
fn appearing_offline_can_be_taken_back() {
    let on = steam::offline(LOCAL, 200_000, true).unwrap();
    let read = |text: &str| vdf::value(text, &vdf::read(text).unwrap(), &["UserLocalConfigStore", "WebStorage", "FriendStoreLocalPrefs_200000"]).unwrap();
    assert!(read(&on).contains("\"ePersonaState\":7"));
    assert!(steam::offline(&on, 200_000, true).is_none());
    let off = steam::offline(&on, 200_000, false).unwrap();
    assert!(read(&off).contains("\"ePersonaState\":1"));
    // Someone who's never asked for it doesn't get anything changed.
    assert!(steam::offline(LOCAL, 200_000, false).is_none());
    assert_eq!(steam::games(&on), steam::games(LOCAL));
}

#[test]
fn files_are_prepared_and_the_old_ones_kept() {
    let at = folder("prepare");
    disk::write(&steam::logins(&at), LOGINS.as_bytes()).unwrap();
    disk::write(&steam::local_config(&at, 200_000), LOCAL.as_bytes()).unwrap();
    assert_eq!(["Northwind_DEMO", "someone_else"].map(|login| swap::drive::as_steam_writes(&at, login)), ["northwind_demo", "someone_else"]);
    let job = Job { offline: Some(true), ..job() };
    swap::drive::prepare_files(&at, &Start { job: &job, alone: true }).unwrap();
    assert_eq!(fs::read_to_string(steam::logins(&at)).unwrap(), steam::choose(LOGINS, job.steam).unwrap());
    assert_eq!(fs::read_to_string(at.join("config/loginusers.vdf.swap-backup")).unwrap(), LOGINS);
    assert!(fs::read_to_string(steam::local_config(&at, 200_000)).unwrap().contains("ePersonaState"));
    // Left alone it stays, and it can be taken back.
    let is = |job: &Job| { swap::drive::prepare_files(&at, &Start { job, alone: true }).unwrap(); steam::is_offline(&at, 200_000) };
    assert_eq!([None, Some(false), None, Some(true)].map(|offline| is(&Job { offline, ..self::job() })), [true, false, false, true]);
    fs::write(steam::logins(&at), &LOGINS[..200]).unwrap();
    assert!(swap::drive::prepare_files(&at, &Start { job: &job, alone: true }).is_err());
    assert_eq!(fs::read_to_string(steam::logins(&at)).unwrap(), LOGINS[..200], "a damaged one isn't touched");
}

#[test]
fn a_name_thats_cut_in_half_doesnt_hide_the_rest() {
    let at = folder("halves");
    // Steam cuts long names by their bytes, also in the middle of a letter.
    let cut = |text: &str, after: &str| {
        let (before, rest) = text.split_once(after).unwrap();
        [before.as_bytes(), after.as_bytes(), b"\xE2\x9C", rest.as_bytes()].concat()
    };
    let (logins, local) = (cut(LOGINS, "Hollowpin"), cut(LOCAL, "\"Valve\"\n\t\t{\n\t\t\t\"Name\"\t\t\"North"));
    disk::write(&steam::logins(&at), &logins).unwrap();
    disk::write(&steam::local_config(&at, 200_000), &local).unwrap();
    assert_eq!(steam::read_users(&at).iter().map(|user| (user.login.as_str(), user.remembered)).collect::<Vec<_>>(), [("northwind_demo", true), ("hollowpine_demo", true)]);
    assert_eq!(steam::read_games(&at, 200_000).unwrap().len(), 2);
    let job = Job { offline: Some(true), ..job() };
    swap::drive::prepare_files(&at, &Start { job: &job, alone: true }).unwrap();
    let whole = |bytes: &[u8]| bytes.windows(2).any(|two| two == b"\xE2\x9C");
    let next = fs::read(steam::logins(&at)).unwrap();
    assert!(whole(&next), "every other byte stays as it was");
    let text = String::from_utf8_lossy(&next);
    assert_eq!(vdf::value(&text, &vdf::read(&text).unwrap(), &["users", "76561197960465728", "MostRecent"]).unwrap(), "1");
    let next = fs::read(steam::local_config(&at, 200_000)).unwrap();
    assert!(whole(&next) && String::from_utf8_lossy(&next).contains("ePersonaState"));
}

// ---------------------------------------------------------------- bringing accounts

#[test]
fn mafiles_and_bare_secrets_are_understood() {
    let file = format!("\u{feff}{{\"shared_secret\":\"{}\",\"account_name\":\"kestrel_demo\",\"Session\":{{\"SteamID\":76561197960365728}}}}", SECRET.replace('/', "\\/"));
    let found = bring::guard_file(&file).unwrap();
    assert_eq!((found.login.as_str(), found.secret.show(), found.steam), ("kestrel_demo", SECRET, Some(steam::long(100_000))));
    assert_eq!(bring::guard_file(SECRET).unwrap().secret.show(), SECRET);
    assert!(bring::guard_file("{\"shared_secret\":\"\"}").is_none() && bring::guard_file("hello").is_none() && bring::guard_file("[]").is_none());
}

#[test]
fn nothing_there_is_replaced_by_what_comes() {
    let mut contents = Contents { accounts: vec![Account { name: "Mine".into(), ..account("Northwind_demo") }], saved: 0 };
    let id = contents.accounts[0].id.clone();
    let new = vec![Account { password: Secret::new("another"), secret: Secret::new(SECRET), name: "Theirs".into(), ..account("northwind_demo") }, account("kestrel_demo")];
    assert_eq!(bring::merge(&mut contents, new.clone()), (1, 1));
    let first = &contents.accounts[0];
    assert_eq!((first.name.as_str(), first.password.show(), first.secret.show(), &first.id), ("Mine", "made up", SECRET, &id));
    assert_eq!(bring::merge(&mut contents, new), (0, 0));
}

#[test]
fn two_authenticators_are_never_mixed() {
    let old = Account { identity: Secret::new("CwsLCwsLCwsLCwsLCwsLCwsLCws="), device: "android:old".into(), recovery: Secret::new("R00000"), secret: Secret::new("AAECAwQFBgcICQoLDA0ODxAREhM="), ..account("northwind_demo") };
    let there = Account { secret: Secret::new(SECRET), ..account("northwind_demo") };
    let mut contents = Contents { accounts: vec![there.clone()], saved: 0 };
    assert_eq!(bring::merge(&mut contents, vec![old.clone()]), (0, 0));
    assert_eq!(contents.accounts[0], there);
    // The same key written another way is the same one.
    let same = Account { secret: Secret::new(SECRET.replace('/', "_").replace('=', "")), ..old.clone() };
    assert_eq!(bring::merge(&mut contents, vec![same]), (0, 1));
    assert_eq!((&contents.accounts[0].identity, contents.accounts[0].secret.show()), (&old.identity, SECRET));
}

// ---------------------------------------------------------------- order and words

#[test]
fn accounts_are_in_the_chosen_order() {
    let named = |name: &str, favourite| Account { name: name.into(), favourite, ..account(&name.to_lowercase()) };
    let all = [named("Bee", false), named("ant", true), named("Cat", false)];
    let seen = |a: &Account| match a.title() {
        "Bee" => Seen { used: 5, played: 1 },
        "Cat" => Seen { used: 9, played: 7 },
        _ => Seen::default(),
    };
    let order = |sort, first| order::sorted(&all, seen, sort, first, "");
    assert_eq!(order(Sort::Recent, false), [2, 0, 1]);
    assert_eq!(order(Sort::Recent, true), [1, 2, 0]);
    assert_eq!(order(Sort::Name, false), [1, 0, 2]);
    assert_eq!(order(Sort::Played, false), [2, 0, 1]);
    assert_eq!(order(Sort::Mine, true), [0, 1, 2]);
    assert_eq!(order::sorted(&all, seen, Sort::Name, true, " A T"), [1, 2]);
}

#[test]
fn times_are_short() {
    let now = NOW;
    for (gone, text) in [(5, "now"), (120, "2 m"), (7200, "2 h"), (86_400 * 3, "3 d"), (86_400 * 15, "2 w"), (86_400 * 130, "Aug"), (86_400 * 800, "2024")] {
        assert_eq!(order::ago(now - gone, now), text);
    }
    assert_eq!(order::ago(0, now), "");
    assert_eq!((order::when(now, now).as_str(), order::when(now - 86_400, now).as_str(), order::when(now - 86_400 * 40, now).as_str(), order::when(0, now).as_str()), ("Today", "Yesterday", "16 Nov", "Not used yet"));
    assert_eq!((order::hours(5), order::hours(90), order::hours(120), order::hours(12_720)), ("5 min".into(), "1.5 h".into(), "2 h".into(), "212 h".into()));
}

#[test]
fn a_shortcut_never_takes_keys_that_others_need() {
    use swap::keys::{ALT, CTRL, SHIFT, allowed, named, says};
    let key = |name| named(name).unwrap();
    for (held, name) in [(CTRL, "C"), (ALT, "F4"), (SHIFT, "A"), (0, "F5")] {
        assert!(!allowed(held, key(name)), "{name}");
    }
    assert!(allowed(CTRL | ALT, key("S")) && allowed(CTRL | SHIFT, key("F12")) && !allowed(8 | CTRL, key("S")) && !allowed(CTRL | ALT, 0x2E));
    assert_eq!((says(CTRL | ALT | SHIFT, key("7")), says(CTRL | ALT, key("F12"))), ("Ctrl + Alt + Shift + 7".into(), "Ctrl + Alt + F12".into()));
    assert_eq!((named("F13"), named("Escape"), named("F")), (None, None, Some(0x46)));
}

#[test]
fn choices_survive_a_strange_file() {
    let path = folder("prefs").join("prefs.json");
    assert_eq!(Prefs::load(&path), Prefs::default());
    // Before 0.3.8 nobody kept count of whom it had made to appear offline.
    let made = |words: &str| { fs::write(&path, words).unwrap(); Prefs::load(&path).made_offline };
    assert_eq!([made(r#"{"appear_offline":true}"#), made(r#"{"appear_offline":false}"#), made(r#"{"appear_offline":true,"made_offline":[7]}"#)], [None, Some(vec![]), Some(vec![7])]);
    let mine = Prefs { sort: Sort::Mine, lock_after: 60, clear_after: 10, then: Then::Friends, shortcut: Some((3, 0x53)), covered: true, moving: false, anchor: Some((3, 4)), ..Prefs::default() };
    mine.save(&path).unwrap();
    assert_eq!(Prefs::load(&path), mine);
    fs::write(&path, r#"{"sort":"Sideways","lock_after":0,"clear_after":9999,"shortcut":[2,67],"stay":false}"#).unwrap();
    assert_eq!(Prefs::load(&path), Prefs { stay: false, ..Prefs::default() });
}

#[test]
fn a_damaged_file_with_choices_is_put_aside() {
    let path = folder("aside").join("settings.json");
    for damaged in [&b"{\"sort\":\"Mi"[..], &[0; 40], b"", b"[1]"] {
        fs::write(&path, damaged).unwrap();
        assert_eq!(Prefs::look(&path), Some(Prefs::default()));
        assert!(!path.exists());
        assert_eq!(fs::read(path.with_file_name("settings damaged.json")).unwrap(), damaged);
    }
}

#[test]
fn choices_made_before_the_file_could_be_read_go_on_top_of_it() {
    let there = Prefs { sort: Sort::Mine, lock_after: 60, moving: false, ..Prefs::default() };
    let since = Prefs { sort: Sort::Name, covered: true, ..Prefs::default() };
    assert_eq!(there.but_for(&since), Prefs { sort: Sort::Name, covered: true, ..there });
}

/// Nobody can keep a file from others like that on Linux.
#[cfg(not(windows))]
fn held(_: &std::path::Path) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

/// Has it to itself for a moment, the way a virus scanner does.
#[cfg(windows)]
fn held(path: &std::path::Path) -> std::thread::JoinHandle<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        drop(file);
    })
}

#[test]
fn a_file_thats_held_for_a_moment_is_waited_for() {
    let at = folder("held");
    let path = at.join("settings.json");
    let mine = Prefs { sort: Sort::Mine, ..Prefs::default() };
    mine.save(&path).unwrap();
    let holder = held(&path);
    assert_eq!(Prefs::load(&path), mine, "or the usual ones would be saved over them");
    holder.join().unwrap();
    vault::save(&at, &mut Contents::default(), &mut Lock::new("correct horse").unwrap(), NOW).unwrap();
    let latest = vault::backups(&at).join("accounts latest.dat");
    let holder = held(&latest);
    assert_eq!(vault::spares(&at), [latest]);
    holder.join().unwrap();
    disk::write(&steam::logins(&at), LOGINS.as_bytes()).unwrap();
    let holder = held(&steam::logins(&at));
    swap::drive::prepare_files(&at, &Start { job: &job(), alone: true }).unwrap();
    assert_eq!(fs::read_to_string(steam::logins(&at)).unwrap(), steam::choose(LOGINS, job().steam).unwrap());
    holder.join().unwrap();
}

// ---------------------------------------------------------------- switching, with a Steam that's made up

const TARGET: u32 = 200_000;

fn job() -> Job {
    Job { login: "hollowpine_demo".into(), password: Secret::new("made up"), secret: Secret::new(SECRET), steam: Some(steam::long(TARGET)), remembered: false, stay: true, force: false, offline: None, quiet: false }
}

/// What it shows, for how many milliseconds, or until something is done to it.
#[derive(Clone, Copy, Debug)]
enum Step {
    Show(Screen, u64),
    /// Until it's filled in, clicked or given a code.
    Until(Screen),
    /// Not there for a while, as when it updates.
    Gone(u64),
    In(u32),
}
use Step::*;

struct Fake {
    now: Duration,
    up: bool,
    /// How long it takes to close when it's asked to. None if it won't.
    closes: Option<u64>,
    closing: Option<Duration>,
    who: Option<u32>,
    steps: VecDeque<Step>,
    since: Duration,
    done: Vec<String>,
    launches_lost: u32,
    enter_works: Cell<bool>,
    /// It runs as administrator.
    above: bool,
    damaged: bool,
    /// Whether there's anyone to press on "Who's playing?".
    tiles: bool,
    /// When somebody opens it again, if it's closed by then.
    reopened: Option<Duration>,
    /// When it's cancelled, with what.
    cancelled: Option<(Duration, Arc<AtomicBool>)>,
}

impl Fake {
    fn new(steps: &[Step]) -> Self {
        Self { now: Duration::ZERO, up: true, closes: Some(2000), closing: None, who: Some(100_000), steps: steps.iter().copied().collect(), since: Duration::ZERO, done: Vec::new(), launches_lost: 0, enter_works: Cell::new(true), above: false, damaged: false, tiles: true, reopened: None, cancelled: None }
    }

    fn step(&mut self) -> Option<Step> {
        while let Some(Show(_, long) | Gone(long)) = self.steps.front().copied()
            && self.now - self.since >= Duration::from_millis(long)
        {
            self.next();
        }
        self.steps.front().copied().filter(|_| self.up)
    }

    fn next(&mut self) {
        self.steps.pop_front();
        self.since = self.now;
    }

    fn act(&mut self, on: Screen, what: String) -> bool {
        self.done.push(what);
        if matches!(self.step(), Some(Until(shown)) if shown == on) {
            self.next();
        }
        true
    }

    fn did(&self, what: &str) -> usize {
        self.done.iter().filter(|done| done.starts_with(what)).count()
    }
}

impl Driver for Fake {
    fn time(&self) -> Duration {
        self.now
    }
    fn clock(&self) -> u64 {
        NOW + self.now.as_secs()
    }
    fn rest(&mut self, long: Duration) {
        self.now += long;
        if let Some((_, stop)) = self.cancelled.take_if(|(at, _)| self.now >= *at) {
            stop.store(true, Ordering::Relaxed);
            self.done.push("cancelled".into());
        }
    }
    fn running(&mut self) -> bool {
        if self.closing.is_some_and(|at| self.now >= at) {
            (self.up, self.closing) = (false, None);
        }
        if !self.up && self.reopened.is_some_and(|at| self.now >= at) {
            (self.up, self.reopened) = (true, None);
        }
        self.up && !matches!(self.step(), Some(Gone(_)))
    }
    fn check(&mut self) -> Result<(), String> {
        if self.damaged { Err("damaged".into()) } else { Ok(()) }
    }
    fn close(&mut self) -> bool {
        self.done.push("close".into());
        self.closing = self.closes.filter(|_| !self.above).map(|long| self.now + Duration::from_millis(long));
        !self.above
    }
    fn end(&mut self) -> bool {
        self.done.push("end".into());
        self.closing = (!self.above).then_some(self.now + Duration::from_millis(300));
        !self.above
    }
    fn prepare(&mut self, start: &Start<'_>) -> Result<(), String> {
        assert!(!self.running(), "its files may only change while it's closed");
        self.done.push(format!("prepare {}", start.alone));
        self.who = None;
        Ok(())
    }
    fn launch(&mut self, _: bool) -> Result<(), String> {
        self.done.push("launch".into());
        if self.launches_lost > 0 {
            self.launches_lost -= 1;
        } else {
            (self.up, self.since) = (true, self.now);
        }
        Ok(())
    }
    fn signed_in(&mut self) -> Option<u32> {
        if let Some(In(who)) = self.step() {
            self.who = Some(who);
        }
        self.who
    }
    fn screen(&mut self) -> Screen {
        match self.step() {
            Some(Show(shown, _) | Until(shown)) => shown,
            _ => Screen::Nothing,
        }
    }
    fn fill(&mut self, login: &str, password: &Secret, stay: bool) -> bool {
        self.act(Screen::Form, format!("fill {login} {} {stay}", password.show()))
    }
    fn other_account(&mut self) -> bool {
        self.act(Screen::Picker, "other".into()) && self.tiles
    }
    fn code_instead(&mut self) -> bool {
        self.act(Screen::Phone, "instead".into())
    }
    fn enter(&mut self, code: &str) -> bool {
        assert!(guard::left(self.clock()) >= 4, "it would run out on the way");
        assert_eq!(guard::code(&Secret::new(SECRET), self.clock()).as_deref(), Some(code));
        if !self.enter_works.replace(true) {
            return false;
        }
        self.act(Screen::Code, format!("enter {code}"))
    }
}

fn go(job: &Job, fake: &mut Fake) -> (Result<Option<u32>, Fail>, Vec<Stage>) {
    let mut stages = Vec::new();
    let done = run(job, fake, &AtomicBool::new(false), &mut |stage| {
        if stages.last() != Some(&stage) {
            stages.push(stage);
        }
    });
    (done, stages)
}

#[test]
fn it_signs_in_all_the_way() {
    use Screen::*;
    let mut fake = Fake::new(&[Show(Nothing, 4000), Gone(5000), Show(Loading, 3000), Until(Picker), Show(Loading, 400), Until(Form), Show(Loading, 1500), Until(Phone), Until(Code), Show(Loading, 3000), In(TARGET)]);
    let (done, stages) = go(&job(), &mut fake);
    assert_eq!(done, Ok(Some(TARGET)));
    assert_eq!(stages, [Stage::Closing, Stage::Opening, Stage::Password, Stage::Code]);
    assert_eq!(fake.done.iter().map(|d| d.split(' ').next().unwrap()).collect::<Vec<_>>(), ["close", "prepare", "launch", "other", "fill", "instead", "enter"]);
    assert_eq!(fake.done[4], "fill hollowpine_demo made up true");
}

#[test]
fn a_remembered_one_needs_nothing_typed() {
    let mut fake = Fake::new(&[Show(Screen::Loading, 6000), In(TARGET)]);
    let job = Job { remembered: true, password: Secret::default(), ..job() };
    assert_eq!(go(&job, &mut fake), (Ok(Some(TARGET)), vec![Stage::Closing, Stage::Opening]));
    assert!(fake.done.contains(&"prepare true".into()));
    // Steam forgot it after all, so it's typed.
    let again = &[Show(Screen::Loading, 2000), Until(Screen::Form), Until(Screen::Code), In(TARGET)];
    assert_eq!(go(&Job { remembered: true, ..self::job() }, &mut Fake::new(again)).0, Ok(Some(TARGET)));
    assert_eq!(go(&job, &mut Fake::new(again)).0, Err(Fail::NeedsPassword));
}

#[test]
fn steam_isnt_closed_for_nothing() {
    for bad in [Job { password: Secret::default(), ..job() }, Job { secret: Secret::new("nonsense"), ..job() }] {
        let mut fake = Fake::new(&[]);
        assert!(go(&bad, &mut fake).0.is_err());
        assert!(fake.done.is_empty());
    }
    let mut there = Fake::new(&[]);
    there.who = Some(TARGET);
    assert_eq!(go(&job(), &mut there).0, Ok(Some(TARGET)));
    assert_eq!(there.done, ["launch"]);
}

#[test]
fn the_button_that_leads_back_isnt_any_other() {
    use swap::switch::{alike, back};
    // Steam's page with the name and the password, as it is since December 2026: back, then the one that signs in.
    assert_eq!(back(&[(20, 32), (270, 48)]), Some(0));
    assert_eq!(back(&[(30, 48), (405, 72)]), Some(0), "at 150%");
    assert_eq!(back(&[(270, 48)]), None);
    // The places for a code, without it and with it.
    assert_eq!(back(&[(40, 52); 5]), None);
    assert_eq!(back(&[(20, 32), (40, 52), (40, 52), (40, 52), (40, 52), (40, 52)]), Some(0));
    assert_eq!(back(&[(0, 0), (270, 48)]), None);
    assert_eq!(back(&[]), None);
    // A code goes into the five that are the same.
    assert_eq!(alike(&[(40, 52), (40, 52), (41, 52), (40, 52), (40, 52), (72, 36)]), [0, 1, 2, 3, 4]);
    assert_eq!(alike(&[(270, 48), (72, 36)]).len(), 1);
    assert!(alike(&[]).is_empty());
}

#[test]
fn a_page_with_nothing_to_press_doesnt_use_up_the_tries() {
    // One that's loading may look like "Who's playing?" for a while.
    let mut fake = Fake::new(&[Show(Screen::Picker, 40_000), Until(Screen::Form), Until(Screen::Code), In(TARGET)]);
    fake.tiles = false;
    assert_eq!(go(&job(), &mut fake).0, Ok(Some(TARGET)));
}

#[test]
fn a_wrong_password_is_told_from_a_wrong_code() {
    use Screen::*;
    let wrong = |steps: &[Step]| go(&job(), &mut Fake::new(steps)).0;
    assert_eq!(wrong(&[Until(Form), Show(Loading, 1000), Show(Form, 60_000)]), Err(Fail::WrongPassword));
    assert_eq!(wrong(&[Until(Form), Show(Wrong, 60_000)]), Err(Fail::WrongPassword));
    assert_eq!(wrong(&[Until(Form), Show(Form, 60_000)]), Err(Fail::WrongPassword));
    assert_eq!(wrong(&[Until(Form), Until(Code), Show(Loading, 500), Show(Form, 60_000)]), Err(Fail::WrongCode));
    // A page that only looks like an error for a blink isn't one.
    assert_eq!(wrong(&[Until(Form), Show(Wrong, 200), Until(Code), In(TARGET)]), Ok(Some(TARGET)));
    let mut stuck = Fake::new(&[Until(Form), Show(Code, 200_000)]);
    assert_eq!(go(&job(), &mut stuck).0, Err(Fail::WrongCode));
    assert_eq!(stuck.did("enter"), 3);
    stuck.done.retain(|d| d.starts_with("enter"));
    stuck.done.dedup();
    assert_eq!(stuck.done.len(), 3, "each code is only used once");
}

#[test]
fn a_code_waits_for_steam_to_be_in_front() {
    let mut fake = Fake::new(&[Until(Screen::Form), Until(Screen::Code), In(TARGET)]);
    fake.enter_works.set(false);
    assert_eq!(go(&job(), &mut fake).0, Ok(Some(TARGET)));
    assert_eq!(fake.did("enter"), 1);
}

#[test]
fn without_a_secret_it_waits_for_the_phone() {
    let job = Job { secret: Secret::default(), ..job() };
    // Longer than all of it may usually take.
    let mut fake = Fake::new(&[Until(Screen::Form), Show(Screen::Phone, 260_000), In(TARGET)]);
    assert_eq!(go(&job, &mut fake), (Ok(Some(TARGET)), vec![Stage::Closing, Stage::Opening, Stage::Password, Stage::Phone]));
    assert_eq!(fake.did("instead") + fake.did("enter"), 0);
    assert_eq!(go(&job, &mut Fake::new(&[Until(Screen::Form), Show(Screen::Phone, 9_000_000)])).0, Err(Fail::Slow));
}

#[test]
fn a_steam_that_wont_close_is_only_forced_when_asked() {
    let mut fake = Fake::new(&[Until(Screen::Form), In(TARGET)]);
    fake.closes = None;
    assert_eq!(go(&job(), &mut fake), (Err(Fail::WontClose), vec![Stage::Closing]));
    assert_eq!(fake.did("end") + fake.did("prepare"), 0);
    assert_eq!(go(&Job { force: true, ..job() }, &mut fake).0, Ok(Some(TARGET)));
    assert_eq!(fake.did("end"), 1);
}

#[test]
fn nothing_more_is_done_once_its_cancelled() {
    for at in (0..12_000).step_by(50) {
        let stop = Arc::new(AtomicBool::new(false));
        let mut fake = Fake::new(&[Show(Screen::Loading, 1000), Until(Screen::Picker), Until(Screen::Form), Show(Screen::Loading, 1500), Until(Screen::Phone), Until(Screen::Code), Show(Screen::Loading, 90_000)]);
        fake.reopened = Some(Duration::from_millis(2400));
        fake.cancelled = Some((Duration::from_millis(at), stop.clone()));
        assert_eq!(run(&job(), &mut fake, &stop, &mut |_| {}), Err(Fail::Cancelled), "after {at} ms");
        assert_eq!(fake.done.last().map(String::as_str), Some("cancelled"), "after {at} ms: {:?}", fake.done);
    }
}

#[test]
fn a_steam_thats_opened_again_is_closed_again() {
    let mut fake = Fake::new(&[Until(Screen::Form), Until(Screen::Code), In(TARGET)]);
    // It takes two seconds to close.
    fake.reopened = Some(Duration::from_millis(2400));
    assert_eq!(go(&job(), &mut fake).0, Ok(Some(TARGET)));
    assert_eq!((fake.did("close"), fake.did("prepare")), (2, 1));
}

#[cfg(windows)]
#[test]
fn a_list_that_cant_be_read_is_told() {
    use std::os::windows::fs::OpenOptionsExt;
    let at = folder("kept from us");
    disk::write(&steam::logins(&at), LOGINS.as_bytes()).unwrap();
    let holder = fs::OpenOptions::new().read(true).share_mode(0).open(steam::logins(&at)).unwrap();
    // Otherwise Steam would be closed, and sign in whoever it was before.
    assert!(swap::drive::check_files(&at).is_err());
    assert!(swap::drive::prepare_files(&at, &Start { job: &job(), alone: true }).is_err());
    drop(holder);
    assert!(swap::drive::check_files(&at).is_ok());
}

#[test]
fn a_steam_that_cant_be_reached_is_told_at_once() {
    for force in [false, true] {
        let mut fake = Fake::new(&[]);
        fake.above = true;
        assert_eq!(go(&Job { force, ..job() }, &mut fake).0, Err(Fail::WontClose));
        assert_eq!((fake.now, fake.up), (Duration::ZERO, true));
    }
}

#[test]
fn a_damaged_list_is_told_before_steam_is_closed() {
    let mut fake = Fake::new(&[]);
    fake.damaged = true;
    assert_eq!(go(&job(), &mut fake).0, Err(Fail::Other("damaged".into())));
    assert!(fake.up && fake.done.is_empty());
    let at = folder("damaged");
    assert!(swap::drive::check_files(&at).is_ok(), "there may be none yet");
    disk::write(&steam::logins(&at), LOGINS.as_bytes()).unwrap();
    assert!(swap::drive::check_files(&at).is_ok());
    // Halfway through being written.
    fs::write(steam::logins(&at), &LOGINS[..200]).unwrap();
    let path = steam::logins(&at);
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        fs::write(path, LOGINS).unwrap();
    });
    assert!(swap::drive::check_files(&at).is_ok());
    writer.join().unwrap();
    fs::write(steam::logins(&at), &LOGINS[..200]).unwrap();
    assert!(swap::drive::check_files(&at).is_err());
}

#[test]
fn odd_endings_are_told() {
    use Screen::*;
    let mut lost = Fake::new(&[Until(Form), In(TARGET)]);
    lost.launches_lost = 2;
    assert_eq!(go(&job(), &mut lost).0, Ok(Some(TARGET)));
    lost = Fake::new(&[]);
    lost.launches_lost = 9;
    assert_eq!(go(&job(), &mut lost).0, Err(Fail::Slow));
    let end = |steps: &[Step]| go(&job(), &mut Fake::new(steps)).0;
    assert_eq!(end(&[Until(Form), In(300_000)]), Err(Fail::WrongAccount));
    assert_eq!(end(&[Show(Loading, 9_000_000)]), Err(Fail::Slow));
    assert_eq!(end(&[Show(Loading, 5000), Gone(9_000_000)]), Err(Fail::Slow));
    assert_eq!(end(&[Show(Picker, 9_000_000)]), Err(Fail::Slow));
    // It's in, but doesn't say who.
    assert_eq!(end(&[Until(Form), Show(Client, 60_000)]), Ok(None));
    // One that was typed in by hand isn't known until it's in.
    assert_eq!(go(&Job { steam: None, ..job() }, &mut Fake::new(&[Until(Form), In(300_000)])).0, Ok(Some(300_000)));
    let mut fake = Fake::new(&[Until(Form)]);
    assert_eq!(run(&job(), &mut fake, &AtomicBool::new(true), &mut |_| {}), Err(Fail::Cancelled));
    assert_eq!(fake.did("prepare"), 0);
}

#[test]
fn screens_are_told_apart() {
    let look = |inputs, buttons, groups, images, texts: &[&str]| Look { inputs, buttons, alike: buttons, groups, images, texts: texts.iter().map(|t| t.to_string()).collect(), total: inputs + buttons + groups + images + texts.len() };
    assert_eq!(screen(&Look::default()), Screen::Nothing);
    assert_eq!(screen(&look(0, 0, 1, 1, &[])), Screen::Loading);
    assert_eq!(screen(&look(2, 1, 1, 1, &["Sign in", "Password", "Remember me"])), Screen::Form);
    assert_eq!(screen(&look(2, 1, 1, 1, &["Please check your password and account name and try again."])), Screen::Wrong);
    assert_eq!(screen(&look(0, 0, 0, 3, &["a", "b", "c", "d", "e", "f", "Enter a code instead"])), Screen::Phone);
    assert_eq!(screen(&look(0, 5, 0, 3, &["a", "b", "c", "d", "e"])), Screen::Code);
    assert_eq!(screen(&look(0, 0, 0, 2, &["Who's playing?"])), Screen::Picker);
    assert_eq!(screen(&look(0, 2, 0, 1, &["There was a problem", "x"])), Screen::Wrong);
    assert_eq!(screen(&look(0, 1, 0, 1, &["x", "y"])), Screen::Wrong);
    // As it is since December 2026, with another button for a new QR code.
    let words = ["SIGN IN WITH ACCOUNT NAME", "PASSWORD", "Remember me", " ", "OR SIGN IN WITH QR", "Use the", "to sign in via QR Code"];
    assert_eq!(screen(&Look { alike: 1, ..look(2, 2, 0, 2, &words) }), Screen::Form);
    assert_eq!(screen(&Look { alike: 5, ..look(0, 6, 0, 2, &["a", "b", "c"]) }), Screen::Code);
    assert_eq!(screen(&look(0, 5, 0, 2, &["Who's playing?", "b", "c"])), Screen::Picker);
    assert_eq!(screen(&look(0, 8, 9, 5, &["Store", "Library", "Community"])), Screen::Loading);
}

#[test]
fn a_file_is_only_read_again_once_it_changed() {
    let file = std::env::temp_dir().join(format!("swap-kept-{}", std::process::id()));
    let write = |text: &str, minutes: u64| {
        std::fs::write(&file, text).unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60 * minutes)).unwrap();
    };
    let (mut kept, times) = (steam::Kept::default(), std::cell::Cell::new(0));
    let read = |kept: &mut steam::Kept<String>| {
        times.set(0);
        let text = kept.get(&file, || {
            times.set(1);
            std::fs::read_to_string(&file).ok()
        });
        (text, times.get())
    };
    write("one", 60);
    assert_eq!(read(&mut kept), (Some("one".into()), 1));
    assert_eq!(read(&mut kept), (Some("one".into()), 0));
    // As long as before, but written later, and then the other way round.
    write("two", 50);
    assert_eq!(read(&mut kept), (Some("two".into()), 1));
    write("three", 50);
    assert_eq!(read(&mut kept), (Some("three".into()), 1));
    // What was written just now may be written once more within the same moment.
    write("four", 0);
    assert_eq!([read(&mut kept).1, read(&mut kept).1], [1, 1]);
    // Nobody asked for it in a whole look-up.
    write("five", 40);
    read(&mut kept);
    kept.tidy();
    assert_eq!(read(&mut kept).1, 0);
    kept.tidy();
    kept.tidy();
    assert_eq!(read(&mut kept).1, 1);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(read(&mut kept).0, None);
}
