//! The encrypted store on disk: one file, one sealed part, opened only by the master password. It's made the way Stash's is.
//!
//! Layout: magic (8), salt (16), Argon2id memory, passes and lanes (4 each), nonce (24), XChaCha20-Poly1305 ciphertext. Everything
//! before the ciphertext is authenticated along with it. Inside is JSON that ends in spaces up to a round size, so how big the file
//! is says little about what's in it.
//!
//! Beside it, in `backups`: the last save once more, the first state of each day something changed, and whatever was in the file's
//! place that this program didn't put there.

use crate::disk;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::AeadInOut};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt, fs, io,
    io::Write,
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"SWAP\0\0\0\x01";
const SALT: usize = 16;
const NONCE: usize = 24;
const TAG: usize = 16;
const HEADER: usize = 8 + SALT + 12;
/// The sealed part grows in steps of this many bytes.
const ROUND: usize = 1024;
/// The newest days and the newest files set aside that are kept.
const DAYS: usize = 10;
const ASIDE: usize = 10;
/// A master password has to have this many letters.
pub const SHORTEST: usize = 8;

/// Text that's wiped when it's no longer needed, and that can't end up in a message by mistake.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn show(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "(none)" } else { "(secret)" })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Its own, made here, so that it stays the same when anything else about it changes.
    pub id: String,
    /// What Steam's sign-in box takes.
    pub login: String,
    pub password: Secret,
    /// The authenticator's shared secret, as it came. Empty if the codes are on a phone.
    pub secret: Secret,
    /// The authenticator's other secret, which signs the answers to confirmations. Empty if it isn't known.
    pub identity: Secret,
    /// The phone the authenticator was made on, by Steam's name for it. Empty if it isn't known.
    pub device: String,
    /// What takes the authenticator off the account if everything else is lost. Empty if it isn't known.
    pub recovery: Secret,
    /// Whether they've said that code is kept somewhere else.
    pub elsewhere: bool,
    /// What Steam gave to stay signed in for confirmations.
    pub session: Secret,
    /// SteamID64. Not known until the first time, for one that was typed.
    pub steam: Option<u64>,
    /// What it's called here, if not what it's called on Steam.
    pub name: String,
    /// What it was called on Steam the last time anyone looked.
    pub persona: String,
    pub favourite: bool,
    /// When Swap last went to it, in seconds.
    pub used: u64,
}

impl Account {
    pub fn title(&self) -> &str {
        [&self.name, &self.persona, &self.login].into_iter().find(|name| !name.is_empty()).map_or("", |name| name)
    }

    /// Its codes are made here, and nobody has said where the one is that helps if they're lost.
    pub fn lacks_recovery(&self) -> bool {
        !self.secret.is_empty() && self.recovery.is_empty() && !self.elsewhere
    }
}

/// In the order someone has put them in by hand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contents {
    pub accounts: Vec<Account>,
    /// When this was saved, or a second after the save before it if the clock has gone back since.
    pub saved: u64,
}

pub fn new_id() -> String {
    let mut bytes = [0u8; 8];
    // Only has to differ from the others.
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, PartialEq)]
pub enum OpenError {
    WrongPassword,
    /// Not a store, damaged, or from a newer version.
    Unreadable,
    Io(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPassword => f.write_str("Wrong password"),
            Self::Unreadable => f.write_str("The file is damaged"),
            Self::Io(why) => write!(f, "The file couldn’t be opened: {why}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cost {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

const COST: Cost = Cost { memory_kib: 64 * 1024, passes: 3, lanes: 1 };

type Key = Zeroizing<[u8; 32]>;

/// The key and what it was made from, so saving doesn't need the password again.
pub struct Lock {
    key: Key,
    salt: [u8; SALT],
    cost: Cost,
    /// The file as it was last read or written, to notice when something else has changed it.
    seen: Option<[u8; 32]>,
}

impl Lock {
    pub fn new(password: &str) -> Result<Self, String> {
        let mut salt = [0; SALT];
        getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
        let key = derive(password, &salt, COST).ok_or("The password couldn’t be processed.")?;
        Ok(Self { key, salt, cost: COST, seen: None })
    }

    /// For a new master password: the file there now is still the one the old lock knows.
    pub fn replacing(self, old: &Self) -> Self {
        Self { seen: old.seen, ..self }
    }

    /// Whether this is the password it was made with.
    pub fn fits(&self, password: &str) -> bool {
        derive(password, &self.salt, self.cost).is_some_and(|key| key.iter().zip(self.key.iter()).fold(0, |all, (a, b)| all | (a ^ b)) == 0)
    }

    fn header(&self) -> Vec<u8> {
        let mut out = [&MAGIC[..], &self.salt].concat();
        for n in [self.cost.memory_kib, self.cost.passes, self.cost.lanes] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out
    }
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn derive(password: &str, salt: &[u8], cost: Cost) -> Option<Key> {
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32)).ok()?;
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(password.as_bytes(), salt, &mut *key).ok()?;
    Some(key)
}

fn read_header(bytes: &[u8]) -> Option<([u8; SALT], Cost)> {
    let header = bytes.get(..HEADER)?;
    if &header[..8] != MAGIC {
        return None;
    }
    let number = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let cost = Cost { memory_kib: number(24), passes: number(28), lanes: number(32) };
    // A tampered file mustn't be able to demand all of the machine's memory or hours of work.
    if cost.memory_kib > 1024 * 1024 || cost.passes > 32 || cost.lanes > 16 {
        return None;
    }
    Some((header[8..24].try_into().unwrap(), cost))
}

/// In a buffer that never has to grow and so leaves no copies behind.
fn pack(contents: &Contents) -> Result<Zeroizing<Vec<u8>>, String> {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut size = Count(0);
    serde_json::to_writer(&mut size, contents).map_err(|e| e.to_string())?;
    let full = size.0.next_multiple_of(ROUND);
    let mut out = Zeroizing::new(Vec::with_capacity(full + TAG));
    serde_json::to_writer(&mut *out, contents).map_err(|e| e.to_string())?;
    out.resize(full, b' ');
    Ok(out)
}

fn seal(contents: &Contents, lock: &Lock) -> Result<Vec<u8>, String> {
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let about = [&lock.header()[..], &nonce].concat();
    let mut plain = pack(contents)?;
    XChaCha20Poly1305::new((&*lock.key).into()).encrypt_in_place(&XNonce::from(nonce), &about, &mut *plain).map_err(|_| "Encryption failed.")?;
    let bytes = [&about[..], &plain].concat();
    // Opened again before anyone relies on it.
    if unseal(&bytes, &lock.key).is_ok_and(|again| again == *contents) { Ok(bytes) } else { Err("Something went wrong while encrypting, so nothing was saved.".into()) }
}

fn unseal(bytes: &[u8], key: &Key) -> Result<Contents, OpenError> {
    let (about, sealed) = bytes.split_at_checked(HEADER + NONCE).ok_or(OpenError::Unreadable)?;
    let nonce: [u8; NONCE] = about[HEADER..].try_into().unwrap();
    let mut plain = Zeroizing::new(sealed.to_vec());
    XChaCha20Poly1305::new((&**key).into()).decrypt_in_place(&XNonce::from(nonce), about, &mut *plain).map_err(|_| OpenError::WrongPassword)?;
    serde_json::from_slice(&plain).map_err(|_| OpenError::Unreadable)
}

pub fn open(bytes: &[u8], password: &str) -> Result<(Contents, Lock), OpenError> {
    let (salt, cost) = read_header(bytes).ok_or(OpenError::Unreadable)?;
    let key = derive(password, &salt, cost).ok_or(OpenError::Unreadable)?;
    let contents = unseal(bytes, &key)?;
    Ok((contents, Lock { key, salt, cost, seen: Some(digest(bytes)) }))
}

/// The same with the file that's there. One that's damaged further on looks just like a wrong password. But if that opens a copy with
/// the very same key, it's the file that's wrong, and it's put aside with the next save. Whether that was so comes along.
pub fn open_or_copy(folder: &Path, bytes: &[u8], password: &str) -> Result<(Contents, Lock, bool), OpenError> {
    let (salt, cost) = read_header(bytes).ok_or(OpenError::Unreadable)?;
    let key = derive(password, &salt, cost).ok_or(OpenError::Unreadable)?;
    let (bytes, contents, copy) = match unseal(bytes, &key) {
        Ok(contents) => (bytes.to_vec(), contents, false),
        Err(why) => {
            // One with another salt is from before the master password was changed.
            let copies = spares(folder).into_iter().filter_map(|path| read(&path).ok()).filter(|copy| read_header(copy) == Some((salt, cost)));
            copies.into_iter().find_map(|copy| unseal(&copy, &key).ok().map(|contents| (copy, contents, true))).ok_or(why)?
        }
    };
    Ok((contents, Lock { key, salt, cost, seen: Some(digest(&bytes)) }, copy))
}

/// Power cuts leave files empty or full of noughts, which can be told without the password.
pub fn is_broken(bytes: &[u8]) -> bool {
    read_header(bytes).is_none() || bytes.len() < HEADER + NONCE + TAG
}

pub fn read(path: &Path) -> Result<Vec<u8>, OpenError> {
    disk::patiently(|| fs::read(path)).map_err(|e| OpenError::Io(e.to_string()))
}

pub fn file(folder: &Path) -> PathBuf {
    folder.join("accounts.dat")
}

pub fn backups(folder: &Path) -> PathBuf {
    folder.join("backups")
}

fn latest(folder: &Path) -> PathBuf {
    backups(folder).join("accounts latest.dat")
}

/// The copies there are to go back to if the file itself is broken, newest first.
pub fn spares(folder: &Path) -> Vec<PathBuf> {
    let mut days: Vec<PathBuf> = fs::read_dir(backups(folder)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| day_in(p).is_some()).collect();
    days.sort();
    days.reverse();
    [latest(folder)].into_iter().chain(days).filter(|path| read(path).is_ok_and(|bytes| !is_broken(&bytes))).collect()
}

/// The day in a copy's name, with or without a time after it.
fn day_in(path: &Path) -> Option<&str> {
    let middle = path.file_name()?.to_str()?.strip_prefix("accounts ")?.strip_suffix(".dat")?;
    let shape = |text: &str, like: &str| text.len() == like.len() && text.bytes().zip(like.bytes()).all(|(t, l)| if l == b'0' { t.is_ascii_digit() } else { t == l });
    (shape(middle, "0000-00-00") || shape(middle, "0000-00-00 00-00-00")).then_some(middle)
}

/// Leaves the newest of each kind, and the last one with each master password there has been.
fn thin_out(folder: &Path) {
    let mut all: Vec<PathBuf> = fs::read_dir(backups(folder)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| day_in(p).is_some()).collect();
    all.sort();
    all.reverse();
    let (mut days, mut aside, mut salts) = (0, 0, Vec::new());
    for path in all {
        let count = if day_in(&path).is_some_and(|day| day.len() == 10) { &mut days } else { &mut aside };
        *count += 1;
        let enough = *count > DAYS.min(ASIDE);
        // One that can't be read now may well be fine, so it stays.
        let salt = fs::read(&path).ok().and_then(|bytes| read_header(&bytes)).map(|(salt, _)| salt);
        let known = salt.is_some_and(|salt| salts.contains(&salt));
        salts.extend(salt);
        if enough && known {
            let _ = fs::remove_file(path);
        }
    }
}

/// Saves everything. Before that, what's on disk is copied: once a day if it's what this program last read or saved there, and
/// always if it isn't, as then it may be the only one of its kind. `now` is in seconds, by the clock on the wall.
pub fn save(folder: &Path, contents: &mut Contents, lock: &mut Lock, now: u64) -> Result<(), String> {
    let mut next = contents.clone();
    next.saved = now.max(next.saved + 1);
    let sealed = seal(&next, lock)?;
    let (path, today) = (file(folder), date(now));
    // If it can't be read there's nothing to copy, and a good one in its place is only better.
    if let Ok(there) = read(&path) {
        if lock.seen == Some(digest(&there)) {
            let daily = backups(folder).join(format!("accounts {today}.dat"));
            // Failing to is no reason not to save.
            if !daily.exists() && disk::write(&daily, &there).is_ok() {
                thin_out(folder);
            }
        } else {
            let name = |at: u64| backups(folder).join(format!("accounts {} {:02}-{:02}-{:02}.dat", date(at), at / 3600 % 24, at / 60 % 60, at % 60));
            let free = (now..).map(name).find(|path| !path.exists()).expect("there's always a later second");
            let kept = disk::write(&free, &there);
            if !is_broken(&there) {
                kept.map_err(|_| "Something else changed the file, and that version couldn’t be put aside, so nothing was saved.")?;
            }
            thin_out(folder);
        }
    }
    disk::write(&path, &sealed)?;
    let _ = disk::write(&latest(folder), &sealed);
    lock.seen = Some(digest(&sealed));
    *contents = next;
    Ok(())
}

/// Year, month and day of a number of seconds since 1970.
pub fn day_of(seconds: u64) -> (i64, u32, u32) {
    let days = (seconds / 86400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

pub fn date(seconds: u64) -> String {
    let (year, month, day) = day_of(seconds);
    format!("{year:04}-{month:02}-{day:02}")
}
