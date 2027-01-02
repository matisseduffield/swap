//! Changing Steam's own files while it isn't running: who signs in, and whether friends see them.

use crate::{
    disk, steam,
    switch::Start,
};
use std::{fs, io::ErrorKind, path::Path, time::Duration};

const DAMAGED: &str = "Steam’s list of accounts is damaged";
const HELD: &str = "Another program is using Steam’s files";

/// Where bytes that aren't part of any letter go in text. Nobody uses these.
const LOOSE: u32 = 0x10_FF00;

/// All of it as text, also if a name was cut short halfway through a letter.
fn to_text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for part in bytes.utf8_chunks() {
        out.push_str(part.valid());
        out.extend(part.invalid().iter().filter_map(|b| char::from_u32(LOOSE + u32::from(*b))));
    }
    out
}

fn to_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match u8::try_from(u32::from(c).wrapping_sub(LOOSE)) {
            Ok(loose) => out.push(loose),
            Err(_) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    out
}

/// What's in one of Steam's files, or None if there's no such file. One that's there but can't be read is another matter.
fn there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match disk::patiently(|| fs::read(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(HELD.into()),
    }
}

/// Changes one of Steam's files, if it's there and there's something to change. What was there is kept beside it, once per change.
pub(crate) fn change(path: &Path, how: impl FnOnce(&str) -> Result<Option<String>, String>) -> Result<(), String> {
    // Steam may only just be letting go of it.
    let Some(was) = there(path)? else { return Ok(()) };
    let text = to_text(&was);
    let Some(next) = how(&text)?.filter(|next| *next != text) else { return Ok(()) };
    if to_bytes(&text) != was {
        return Err("One of Steam’s files is damaged".into());
    }
    let mut spare = path.as_os_str().to_owned();
    spare.push(".swap-backup");
    disk::write(Path::new(&spare), &was)?;
    disk::write(path, &to_bytes(&next))
}

/// Whether Steam's list of accounts is whole. It may be halfway through writing it, so it's looked at more than once.
pub fn check_files(folder: &Path) -> Result<(), String> {
    for _ in 0..5 {
        if there(&steam::logins(folder))?.is_none_or(|bytes| steam::choose(&to_text(&bytes), None).is_some()) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(DAMAGED.into())
}

/// Everything about who signs in that's in files. Apart from the registry, so it can be tested.
pub fn prepare_files(folder: &Path, start: &Start<'_>) -> Result<(), String> {
    let who = start.job.steam.filter(|_| start.alone);
    change(&steam::logins(folder), |text| steam::choose(text, who).map(Some).ok_or(DAMAGED.into()))?;
    // Not worth stopping for.
    if let Some((id, on)) = start.job.steam.and_then(steam::short).zip(start.job.offline) {
        let _ = change(&steam::local_config(folder, id), |text| Ok(steam::offline(text, id, on)));
    }
    Ok(())
}

/// Its name, with the capitals that Steam has for it: typed in here it may have others.
pub fn as_steam_writes(folder: &Path, login: &str) -> String {
    steam::read_users(folder).into_iter().map(|user| user.login).find(|there| there.eq_ignore_ascii_case(login)).unwrap_or_else(|| login.into())
}
