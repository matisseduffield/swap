//! For apps that keep secrets: nothing strange gets loaded, a crash leaves nothing behind, and what's copied is wiped again.
//! All of it is from Stash.

use crate::platform::{WIPE, later};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    path::Path,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, GlobalFree, HWND},
    System::{DataExchange::*, Diagnostics::Debug::*, ErrorReporting::*, LibraryLoader::*, Memory::*, Ole::CF_UNICODETEXT, SystemInformation::GetTickCount64, Threading::*, Time::*},
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, SW_SHOWNORMAL},
    },
};
use zeroize::Zeroizing;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Before anything else: nothing gets loaded from next to the program or by old-style hooks, and a crash leaves
/// no picture of the memory behind.
pub fn harden() {
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS);
        // Nothing from the network or from low-trust folders, and System32 first; no hook or AppInit libraries.
        // Graphics drivers don't mind these. They would mind stricter ones, such as no generated code.
        for (policy, flags) in [(ProcessImageLoadPolicy, 0b111u32), (ProcessExtensionPointDisablePolicy, 1)] {
            SetProcessMitigationPolicy(policy, (&raw const flags).cast(), 4);
        }
        WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP);
        SetUnhandledExceptionFilter(Some(crashed));
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        wipe_after_crash();
    }));
}

/// Ends the program there and then, so there's no crash report either.
unsafe extern "system" fn crashed(_: *const EXCEPTION_POINTERS) -> i32 {
    wipe_after_crash();
    1 // EXCEPTION_EXECUTE_HANDLER
}

/// Memory for the whole program that's wiped as it's given back.
pub struct Wiping<A = System>(pub A);

unsafe impl<A: GlobalAlloc> GlobalAlloc for Wiping<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc_zeroed(layout) }
    }

    // Growing isn't one of its own here, so it goes through both of the others and what was too small is wiped as well.
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe {
            at.write_bytes(0, layout.size());
            // Someone may still look, as far as the compiler knows, so it can't leave that out.
            std::hint::black_box(at);
            self.0.dealloc(at, layout);
        }
    }
}

/// The secret on the clipboard, and when it has to go. Locked for as long as either is being changed.
static COPIED: Mutex<Option<(Zeroizing<Vec<u16>>, u64)>> = Mutex::new(None);
/// Windows counts every change of the clipboard; this is the count after ours.
static COPY_NUMBER: AtomicU32 = AtomicU32::new(0);

/// Opened by a window of its own, for as long as it's open, so that nothing else has it meanwhile.
struct OpenClip(HWND);

impl OpenClip {
    /// Another program may be using it for a moment.
    fn new() -> Option<Self> {
        let window = unsafe { CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null()) };
        let open = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            unsafe { OpenClipboard(window) != 0 }
        });
        if !open {
            unsafe { DestroyWindow(window) };
        }
        open.then_some(Self(window))
    }

    fn put(&self, format: u32, data: &[u8]) -> bool {
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
            let spot = GlobalLock(memory);
            if spot.is_null() {
                return false;
            }
            ptr::copy_nonoverlapping(data.as_ptr(), spot.cast(), data.len());
            GlobalUnlock(memory);
            let taken = format != 0 && !SetClipboardData(format, memory).is_null();
            if !taken {
                GlobalFree(memory);
            }
            taken
        }
    }

    /// Compared where it is, so no copies are left lying around.
    fn holds(&self, text: &[u16]) -> bool {
        unsafe {
            let memory = GetClipboardData(CF_UNICODETEXT.into());
            let spot = GlobalLock(memory).cast::<u16>();
            if spot.is_null() {
                return false;
            }
            let same = GlobalSize(memory) >= size_of_val(text) && std::slice::from_raw_parts(spot, text.len()) == text;
            GlobalUnlock(memory);
            same
        }
    }
}

impl Drop for OpenClip {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
            DestroyWindow(self.0);
        }
    }
}

/// Copies a password or code and wipes it again after a while, unless something else was copied since.
/// It is kept out of clipboard history, cloud sync and programs that watch the clipboard.
pub fn copy_secret(secret: &str, seconds: u64) -> Result<(), String> {
    // Given its room up front: growing would leave pieces behind.
    let mut text = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
    text.extend(secret.encode_utf16().chain([0]));
    let mut copied = COPIED.lock().unwrap();
    let clip = OpenClip::new().ok_or("another program is using the clipboard.")?;
    unsafe { EmptyClipboard() };
    // The requests to keep it private go first. Without them the secret doesn't go on at all.
    let private = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "Clipboard Viewer Ignore"]
        .iter()
        .all(|name| clip.put(unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }, &0u32.to_ne_bytes()));
    let bytes = unsafe { std::slice::from_raw_parts(text.as_ptr().cast(), size_of_val(&text[..])) };
    if !private || !clip.put(CF_UNICODETEXT.into(), bytes) {
        unsafe { EmptyClipboard() };
        return Err("Windows didn't take it.".into());
    }
    drop(clip);
    COPY_NUMBER.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
    *copied = Some((text, unsafe { GetTickCount64() } + seconds * 1000));
    if !later(WIPE, 500) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(seconds));
            while !wiped() {
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    Ok(())
}

/// Clears the clipboard if the last secret is still on it. False if another program kept it busy: then the timer goes on trying, as its
/// time is up from now on.
pub fn forget_copied() -> bool {
    let mut copied = COPIED.lock().unwrap();
    let Some((text, until)) = &mut *copied else { return true };
    *until = 0;
    let Some(clip) = OpenClip::new() else { return false };
    if clip.holds(text) && unsafe { EmptyClipboard() } == 0 {
        return false;
    }
    *copied = None;
    COPY_NUMBER.store(0, Relaxed);
    true
}

/// The same before the program ends, when nothing comes round to try again: whoever keeps it busy gets up to three seconds.
pub fn forget_at_last() {
    for _ in 0..20 {
        if forget_copied() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Takes no locks and no memory, as either may be what went wrong.
fn wipe_after_crash() {
    unsafe {
        let number = COPY_NUMBER.swap(0, Relaxed);
        if number != 0 && number == GetClipboardSequenceNumber() && OpenClipboard(ptr::null_mut()) != 0 {
            EmptyClipboard();
            CloseClipboard();
        }
    }
}

/// The timer came round. True once there's nothing left to wipe: until then it's not due yet, or the clipboard was busy.
pub(crate) fn wiped() -> bool {
    COPIED.lock().unwrap().as_ref().is_none_or(|(_, at)| *at <= unsafe { GetTickCount64() }) && forget_copied()
}

/// Opens a folder in File Explorer.
pub fn show_folder(folder: &Path) {
    let folder = wide(&crate::store::really(folder).to_string_lossy());
    unsafe { ShellExecuteW(ptr::null_mut(), wide("explore").as_ptr(), folder.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
}

/// How far the clock on the wall was, is or will be ahead of the one in London without summer time, in seconds.
pub fn ahead_of_utc(unix_seconds: u64) -> i64 {
    // Tenths of a microsecond since 1601.
    const EPOCH: u64 = 11_644_473_600;
    let ticks = (unix_seconds + EPOCH) * 10_000_000;
    let there = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    unsafe {
        let (mut utc, mut local, mut here) = (std::mem::zeroed(), std::mem::zeroed(), there);
        if FileTimeToSystemTime(&there, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(ptr::null(), &utc, &mut local) == 0 || SystemTimeToFileTime(&local, &mut here) == 0 {
            return 0;
        }
        let here = (u64::from(here.dwHighDateTime) << 32 | u64::from(here.dwLowDateTime)) / 10_000_000;
        here as i64 - (unix_seconds + EPOCH) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// `cargo test --locked -p popup at_the_end -- --ignored`
    #[test]
    #[ignore = "it uses the real clipboard"]
    fn at_the_end_it_waits_for_whoever_has_the_clipboard() {
        copy_secret("made up", 60).unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            // With a window of its own, or it would count as the same one. This one can't be seen.
            unsafe {
                let window = CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null());
                assert!(OpenClipboard(window) != 0);
                send.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(600));
                CloseClipboard();
                DestroyWindow(window);
            }
        });
        receive.recv().unwrap();
        assert!(!wiped(), "its time isn't up");
        assert!(!forget_copied(), "the other one has it");
        forget_at_last();
        other.join().unwrap();
        assert!(unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.into()) } == 0);
    }

    /// What was copied has to go when the app locks, not once its time is up, even if another program has the clipboard just then.
    /// `cargo test --locked -p popup by_the_timer -- --ignored`
    #[test]
    #[ignore = "it uses the real clipboard"]
    fn what_couldnt_be_wiped_at_once_goes_by_the_timer() {
        copy_secret("made up", 60).unwrap();
        let there = || unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.into()) } != 0;
        unsafe {
            let window = CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null());
            assert!(OpenClipboard(window) != 0);
            assert!(!std::thread::spawn(forget_copied).join().unwrap(), "it's in use");
            assert!(!std::thread::spawn(wiped).join().unwrap() && there());
            CloseClipboard();
            DestroyWindow(window);
        }
        assert!(wiped() && !there(), "the next time the timer comes round");
        // One that's still wanted stays.
        copy_secret("made up", 60).unwrap();
        assert!(!wiped() && there());
        assert!(forget_copied() && !there());
    }

    /// `cargo test --locked -p popup reads_along -- --ignored`
    #[test]
    #[ignore = "it uses the real clipboard"]
    fn a_program_that_reads_along_changes_nothing() {
        use std::sync::atomic::AtomicBool;
        static DONE: AtomicBool = AtomicBool::new(false);
        // It names no window, as many don't.
        let other = std::thread::spawn(|| {
            let mut got = 0;
            while !DONE.load(Relaxed) {
                unsafe {
                    if OpenClipboard(ptr::null_mut()) != 0 {
                        got += 1;
                        GetClipboardData(CF_UNICODETEXT.into());
                        CloseClipboard();
                    }
                }
                std::thread::sleep(Duration::from_micros(300));
            }
            got
        });
        let (mut lost, mut stayed) = (0, 0);
        for _ in 0..300 {
            lost += usize::from(copy_secret("made up", 60).is_err());
            while !forget_copied() {}
            stayed += usize::from(unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.into()) } != 0);
        }
        DONE.store(true, Relaxed);
        assert!(other.join().unwrap() > 0, "the other one never had a turn");
        assert_eq!((lost, stayed), (0, 0), "none is left out, and none stays");
    }

    /// Counts what's given back to it, and what of that wasn't wiped.
    #[derive(Default)]
    struct Below(AtomicUsize, AtomicUsize);

    unsafe impl GlobalAlloc for Below {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
            self.0.fetch_add(1, Relaxed);
            if unsafe { std::slice::from_raw_parts(at, layout.size()) }.iter().any(|byte| *byte != 0) {
                self.1.fetch_add(1, Relaxed);
            }
            unsafe { System.dealloc(at, layout) }
        }
    }

    #[test]
    fn what_is_given_back_is_wiped() {
        let memory = Wiping(Below::default());
        let small = Layout::from_size_align(24, 8).unwrap();
        unsafe {
            let first = memory.alloc(small);
            first.copy_from(b"some made-up words, 24 c".as_ptr(), 24);
            // Too small, so it moves: what was there comes along, and nothing of it stays behind.
            let second = memory.realloc(first, small, 5000);
            assert_eq!(std::slice::from_raw_parts(second, 24), b"some made-up words, 24 c");
            second.add(24).write_bytes(7, 4976);
            memory.dealloc(second, Layout::from_size_align(5000, 8).unwrap());
        }
        assert_eq!((memory.0.0.load(Relaxed), memory.0.1.load(Relaxed)), (2, 0));
    }
}
