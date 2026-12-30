//! Secrets that are left lying in memory that's given back. On its own, as it watches every piece that is.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Duration,
};
use swap::{
    guard, session,
    vault::{self, Account, Contents, Lock, Secret},
    web::{Answer, Ask, Silence, Web},
};
use zeroize::Zeroizing;

/// In every secret here. It's also a good key: 20 bytes in hex.
const MARK: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9001122334";
/// As much of it as counts as finding it.
const PIECE: usize = 12;

static LEFT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
}

struct Watch;

unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }
    // Growing goes through both of these, as realloc isn't one of its own here.
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        if WATCHED.try_with(Cell::get).unwrap_or(false) {
            let given_back = unsafe { std::slice::from_raw_parts(at, layout.size()) };
            if given_back.windows(PIECE).any(|piece| piece == &MARK.as_bytes()[..PIECE]) {
                LEFT.fetch_add(1, Relaxed);
            }
        }
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Watch = Watch;

/// How many pieces that were given back while this ran still had the secret in them.
fn left(act: impl FnOnce()) -> usize {
    let before = LEFT.load(Relaxed);
    WATCHED.set(true);
    act();
    WATCHED.set(false);
    LEFT.load(Relaxed) - before
}

/// Gives another day to whoever asks.
struct Yes;

impl Web for Yes {
    fn ask(&self, _: &Ask) -> Result<Answer, Silence> {
        WATCHED.set(false);
        let body = Zeroizing::new(format!("{{\"response\":{{\"access_token\":\"{MARK}\"}}}}").into_bytes());
        WATCHED.set(true);
        Ok(Answer { status: 200, result: Some(1), body, ..Default::default() })
    }
    fn clock(&self) -> u64 {
        0
    }
    fn rest(&self, _: Duration) {}
}

// One test, as they'd count each other's.
#[test]
fn nothing_secret_is_left_behind() {
    assert_eq!(left(|| drop(MARK.to_owned())), 1, "it does see it");
    let key = Secret::new(MARK);
    assert_eq!(left(|| assert!(guard::code(&key, 0).is_some())), 0, "making a code");

    let account = Account { steam: Some(76_561_197_960_365_728), session: Secret::new(MARK), ..Default::default() };
    assert_eq!(left(|| assert_eq!(session::enter(&Yes, &account).unwrap().short.show(), MARK)), 0, "another day");

    let at = std::env::temp_dir().join(format!("swap-traces-{}", std::process::id()));
    let mut contents = Contents { accounts: vec![Account { password: Secret::new(MARK), ..account }], saved: 0 };
    let mut lock = Lock::new("correct horse").unwrap();
    assert_eq!(left(|| vault::save(&at, &mut contents, &mut lock, 1_798_300_000).unwrap()), 0, "saving");
    let bytes = vault::read(&vault::file(&at)).unwrap();
    assert_eq!(left(|| drop(vault::open(&bytes, "correct horse").unwrap())), 0, "opening");
    let _ = std::fs::remove_dir_all(at);
}
