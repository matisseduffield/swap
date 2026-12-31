//! The real Steam: its process, its settings and its sign-in window. The name and password go in through Windows' accessibility,
//! straight into their boxes. Only the five letters of a code are typed, and only while Steam's window is in front.

use crate::{
    disk, steam,
    switch::{self, Driver, Look, Screen, Start, screen},
    vault::Secret,
};
use popup::store::{self, Value};
use std::{
    fs,
    io::ErrorKind,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UI::Accessibility::*,
    },
    core::{BSTR, Interface},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HWND as Handle, INVALID_HANDLE_VALUE, LPARAM},
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        Registry::*,
        Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
        WindowsProgramming::QueryUnbiasedInterruptTime,
    },
    UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput},
        WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetForegroundWindow, WM_GETTEXT},
    },
};
use zeroize::{Zeroize, Zeroizing};

const KEY: &str = "Software\\Valve\\Steam";
const ACTIVE: &str = "Software\\Valve\\Steam\\ActiveProcess";
const NO_CONSOLE: u32 = 0x0800_0000;
const DAMAGED: &str = "Steam’s list of accounts is damaged";
const HELD: &str = "Another program is using Steam’s files";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn read_text(key: &str, name: &str) -> Option<String> {
    let mut out = [0u16; 1024];
    let mut size = size_of_val(&out) as u32;
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), out.as_mut_ptr().cast(), &mut size) };
    let text = String::from_utf16_lossy(&out[..(size as usize / 2).saturating_sub(1).min(out.len())]);
    (done == 0 && !text.is_empty()).then_some(text)
}

fn read_number(key: &str, name: &str) -> Option<u32> {
    let (mut out, mut size) = (0u32, 4);
    let done = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), (&raw mut out).cast(), &mut size) };
    (done == 0).then_some(out)
}

/// What the copy from the Store writes itself Steam never sees, so there it's done from outside.
fn write(key: &str, name: &str, value: &Value) -> Result<(), String> {
    let set = |kind, bytes: &[u8]| unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), kind, bytes.as_ptr().cast(), bytes.len() as u32) == 0 };
    let done = match value {
        value if store::from_store() => store::write_outside(key, name, value),
        Value::Number(number) => set(REG_DWORD, &number.to_le_bytes()),
        Value::Words(words) => set(REG_SZ, &wide(words).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>()),
        Value::Bytes(bytes) => set(REG_BINARY, bytes),
    };
    if done { Ok(()) } else { Err("Windows wouldn’t change who Steam signs in".into()) }
}

/// Where Steam is, if it's installed.
pub fn folder() -> Option<PathBuf> {
    read_text(KEY, "SteamPath").map(PathBuf::from).filter(|path| path.join("steam.exe").is_file())
}

/// Whoever is signed in now, by their short number. If Steam was ended rather than closed, its last word on this is still there.
pub fn signed_in() -> Option<u32> {
    read_number(ACTIVE, "ActiveUser").filter(|id| *id != 0 && running())
}

/// The game that's running, if any. The same goes for this.
pub fn playing() -> Option<u32> {
    read_number(KEY, "RunningAppID").filter(|id| *id != 0 && running())
}

/// What a game is called, if Steam noted that.
pub fn game_name(app: u32) -> Option<String> {
    read_text(&format!("{KEY}\\Apps\\{app}"), "Name")
}

struct Process {
    id: u32,
    parent: u32,
    name: String,
}

fn processes() -> Vec<Process> {
    let mut all = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let long = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            all.push(Process { id: entry.th32ProcessID, parent: entry.th32ParentProcessID, name: String::from_utf16_lossy(&entry.szExeFile[..long]).to_lowercase() });
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    all
}

/// Asks the Steam that's running to show one of its own pages.
pub fn show_page(folder: &Path, page: &str) {
    let _ = Command::new(folder.join("steam.exe")).arg(page).current_dir(folder).spawn();
}

/// Whoever is signed in and the game that's running, from one look at everything that runs.
pub fn state() -> (Option<u32>, Option<u32>) {
    let read = |key, name| read_number(key, name).filter(|id| *id != 0);
    let (who, game) = (read(ACTIVE, "ActiveUser"), read(KEY, "RunningAppID"));
    if (who.is_some() || game.is_some()) && running() { (who, game) } else { (None, None) }
}

pub fn running() -> bool {
    processes().iter().any(|p| p.name == "steam.exe")
}

/// Every window, with whose it is.
fn windows_open() -> Vec<(isize, u32)> {
    unsafe extern "system" fn add(window: Handle, all: LPARAM) -> i32 {
        unsafe {
            let mut owner = 0;
            GetWindowThreadProcessId(window, &mut owner);
            if IsWindowVisible(window) != 0 {
                (*(all as *mut Vec<(isize, u32)>)).push((window as isize, owner));
            }
        }
        1
    }
    let mut all = Vec::new();
    unsafe { EnumWindows(Some(add), (&raw mut all) as LPARAM) };
    all
}

fn title(window: isize) -> String {
    let (mut text, mut long) = ([0u16; 256], 0usize);
    // Another program's window may be stuck, and that mustn't hold this one up.
    unsafe { SendMessageTimeoutW(window as Handle, WM_GETTEXT, text.len(), text.as_mut_ptr() as LPARAM, SMTO_ABORTIFHUNG, 200, &mut long) };
    String::from_utf16_lossy(&text[..long.min(text.len())])
}

/// Windows' accessibility, on the thread that made it. COM is left set up: that thread ends soon after.
pub struct Reader {
    tree: IUIAutomation,
}

impl Reader {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let why = |_| "Windows’ accessibility isn’t there".to_owned();
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(why)?;
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map(|tree| Self { tree }).map_err(why)
        }
    }

    fn all(&self, of: &IUIAutomationElement, scope: TreeScope) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(found) = self.tree.CreateTrueCondition().and_then(|any| of.FindAll(scope, &any)) else { return Vec::new() };
            (0..found.Length().unwrap_or(0)).filter_map(|i| found.GetElement(i).ok()).collect()
        }
    }

    /// What's right on a page, without the button that leads back.
    fn parts(&self, page: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        let mut all = self.all(page, TreeScope_Children);
        let buttons: Vec<usize> = (0..all.len()).filter(|at| kind(&all[*at]) == UIA_ButtonControlTypeId).collect();
        let sizes: Vec<_> = buttons.iter().map(|at| size(&all[*at])).collect();
        if let Some(back) = switch::back(&sizes) {
            all.remove(buttons[back]);
        }
        all
    }

    /// The page in a window.
    fn page(&self, window: isize) -> Option<IUIAutomationElement> {
        unsafe {
            let window = self.tree.ElementFromHandle(HWND(window as _)).ok()?;
            let page = self.tree.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_DocumentControlTypeId.0.into()).ok()?;
            window.FindFirst(TreeScope_Descendants, &page).ok()
        }
    }

    pub fn look(&self, window: isize) -> Look {
        let Some(page) = self.page(window) else { return Look::default() };
        let mut look = Look::default();
        let mut sizes = Vec::new();
        for part in self.parts(&page) {
            look.total += 1;
            match kind(&part) {
                k if k == UIA_EditControlTypeId => look.inputs += 1,
                k if k == UIA_ButtonControlTypeId => {
                    look.buttons += 1;
                    sizes.push(size(&part));
                }
                k if k == UIA_GroupControlTypeId => look.groups += 1,
                k if k == UIA_ImageControlTypeId => look.images += 1,
                k if k == UIA_TextControlTypeId => look.texts.push(name(&part)),
                _ => {}
            }
        }
        look.alike = switch::alike(&sizes).len();
        look
    }

    pub fn fill(&self, window: isize, login: &str, password: &Secret, stay: bool) -> bool {
        let Some(page) = self.page(window) else { return false };
        let parts = self.parts(&page);
        let of = |what| parts.iter().filter(move |part| kind(part) == what);
        let mut boxes = of(UIA_EditControlTypeId);
        let (Some(name), Some(pass)) = (boxes.next(), boxes.next()) else { return false };
        // The one that signs in comes after the password. Any other leads away from here.
        let after = parts.iter().skip_while(|part| !std::ptr::eq(*part, pass));
        let Some(go) = after.into_iter().find(|part| kind(part) == UIA_ButtonControlTypeId) else { return false };
        // The password goes nowhere but into a box that hides it.
        let hides = unsafe { pass.CurrentIsPassword() }.is_ok_and(|is| is.as_bool());
        if !hides || !unsafe { go.CurrentIsEnabled() }.is_ok_and(|on| on.as_bool()) || !set(name, login) || !set(pass, password.show()) {
            return false;
        }
        let inside = self.all(&page, TreeScope_Descendants);
        if let Some(tick) = inside.iter().find(|part| kind(part) == UIA_CheckBoxControlTypeId)
            && let Ok(toggle) = unsafe { tick.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) }
            && unsafe { toggle.CurrentToggleState() }.is_ok_and(|state| (state == ToggleState_On) != stay)
        {
            let _ = unsafe { toggle.Toggle() };
        } else if let Some(tick) = of(UIA_GroupControlTypeId).next()
            && !inside.iter().any(|part| kind(part) == UIA_CheckBoxControlTypeId)
        {
            // Drawn rather than a real one: it has a picture in it when it's ticked.
            let ticked = self.all(tick, TreeScope_Children).iter().any(|part| kind(part) == UIA_ImageControlTypeId);
            if ticked != stay {
                press(tick);
            }
        }
        press(go)
    }

    /// The + is the last of the row of square pictures. The cross that closes the window isn't in that row.
    pub fn other_account(&self, window: isize) -> bool {
        let Some(page) = self.page(window) else { return false };
        let tiles: Vec<_> = self
            .all(&page, TreeScope_Descendants)
            .into_iter()
            .filter(|part| [UIA_GroupControlTypeId, UIA_ButtonControlTypeId, UIA_ImageControlTypeId].contains(&kind(part)))
            .filter_map(|part| {
                let at = unsafe { part.CurrentBoundingRectangle() }.ok()?;
                let (w, h) = (at.right - at.left, at.bottom - at.top);
                ((40..=220).contains(&w) && (40..=220).contains(&h) && (w - h).abs() <= 40).then_some((part, at.left + w / 2, at.top + h / 2))
            })
            .collect();
        let row = tiles.iter().map(|tile| tile.2).max_by_key(|y| tiles.iter().filter(|tile| (tile.2 - y).abs() <= 24).count());
        let Some(row) = row else { return false };
        tiles.iter().filter(|tile| (tile.2 - row).abs() <= 24).max_by_key(|tile| tile.1).is_some_and(|tile| press(&tile.0))
    }

    pub fn code_instead(&self, window: isize) -> bool {
        let Some(page) = self.page(window) else { return false };
        self.all(&page, TreeScope_Descendants).iter().find(|part| name(part).to_lowercase().contains("enter a code instead")).is_some_and(press)
    }

    pub fn enter(&self, window: isize, code: &str) -> bool {
        let Some(page) = self.page(window) else { return false };
        let places: Vec<_> = self.parts(&page).into_iter().filter(|part| kind(part) == UIA_ButtonControlTypeId).collect();
        let alike = switch::alike(&places.iter().map(size).collect::<Vec<_>>());
        let places: Vec<_> = alike.into_iter().map(|at| &places[at]).collect();
        if places.len() != code.chars().count() {
            return false;
        }
        unsafe {
            SetForegroundWindow(window as Handle);
            let _ = self.tree.ElementFromHandle(HWND(window as _)).and_then(|window| window.SetFocus());
        }
        std::thread::sleep(Duration::from_millis(120));
        for (place, letter) in places.into_iter().zip(code.encode_utf16()) {
            press(place);
            // Never into anything else, such as a chat that came up in between.
            if unsafe { GetForegroundWindow() } as isize != window {
                return false;
            }
            key(letter);
            let since = Instant::now();
            while since.elapsed() < Duration::from_millis(500) && !self.all(place, TreeScope_Children).iter().any(|part| kind(part) == UIA_TextControlTypeId && !name(part).is_empty()) {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        true
    }
}

fn kind(part: &IUIAutomationElement) -> UIA_CONTROLTYPE_ID {
    unsafe { part.CurrentControlType() }.unwrap_or_default()
}

fn size(part: &IUIAutomationElement) -> (i32, i32) {
    unsafe { part.CurrentBoundingRectangle() }.map(|at| (at.right - at.left, at.bottom - at.top)).unwrap_or_default()
}

fn name(part: &IUIAutomationElement) -> String {
    unsafe { part.CurrentName() }.map(|name| name.to_string()).unwrap_or_default()
}

fn set(part: &IUIAutomationElement, to: &str) -> bool {
    let mut letters = Zeroizing::new(Vec::with_capacity(to.len()));
    letters.extend(to.encode_utf16());
    let text = BSTR::from_wide(&letters);
    unsafe {
        let done = part.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|value| value.SetValue(&text));
        // Windows keeps these for the next one that needs one, with what was in them.
        std::slice::from_raw_parts_mut(text.as_ptr().cast_mut(), text.len()).zeroize();
        done.is_ok()
    }
}

fn press(part: &IUIAutomationElement) -> bool {
    unsafe {
        let _ = part.SetFocus();
        let invoked = part.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|button| button.Invoke());
        // Words that can be clicked aren't a button, but they do have something they do.
        invoked.or_else(|_| part.GetCurrentPattern(UIA_LegacyIAccessiblePatternId).and_then(|p| p.cast::<IUIAutomationLegacyIAccessiblePattern>()).and_then(|p| p.DoDefaultAction())).is_ok()
    }
}

fn key(letter: u16) {
    let press = |flags| {
        let mut input: INPUT = unsafe { std::mem::zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki.wScan = letter;
        input.Anonymous.ki.dwFlags = KEYEVENTF_UNICODE | flags;
        input
    };
    let both = [press(0), press(KEYEVENTF_KEYUP)];
    unsafe { SendInput(2, both.as_ptr(), size_of::<INPUT>() as i32) };
}

/// The real one. Made on the thread that uses it.
pub struct Steam {
    folder: PathBuf,
    reader: Reader,
}

impl Steam {
    pub fn new(folder: &Path) -> Result<Self, String> {
        Ok(Self { folder: folder.to_path_buf(), reader: Reader::new()? })
    }

    /// The window that asks who it is, or else Steam's own.
    fn window(&self) -> Option<(isize, bool)> {
        let processes = processes();
        let steam: Vec<u32> = processes.iter().filter(|p| p.name == "steam.exe").map(|p| p.id).collect();
        let ours: Vec<u32> = processes.iter().filter(|p| p.name == "steamwebhelper.exe" && steam.contains(&p.parent)).map(|p| p.id).chain(steam.iter().copied()).collect();
        let named: Vec<(isize, String)> = windows_open().into_iter().filter(|(_, owner)| ours.contains(owner)).map(|(window, _)| (window, title(window))).collect();
        let own = |title: &str| title == "Steam" || title == "蒸汽平台";
        let asks = |title: &str| title.contains("Steam") && title.chars().count() > 5 || title == "蒸汽平台登录";
        named.iter().find(|(_, title)| asks(title)).map(|(window, _)| (*window, false)).or_else(|| named.iter().find(|(_, title)| own(title)).map(|(window, _)| (*window, true)))
    }

    fn at(&self, act: impl Fn(&Reader, isize) -> bool) -> bool {
        self.window().is_some_and(|(window, _)| act(&self.reader, window))
    }
}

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
fn change(path: &Path, how: impl FnOnce(&str) -> Result<Option<String>, String>) -> Result<(), String> {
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

impl Driver for Steam {
    fn time(&self) -> Duration {
        // Without the time the PC slept, or a switch would be too late the moment it wakes. In tenths of a microsecond.
        let mut now = 0;
        unsafe { QueryUnbiasedInterruptTime(&mut now) };
        Duration::from_nanos(now * 100)
    }

    fn clock(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
    }

    fn rest(&mut self, long: Duration) {
        std::thread::sleep(long);
    }

    fn running(&mut self) -> bool {
        running()
    }

    fn check(&mut self) -> Result<(), String> {
        check_files(&self.folder)
    }

    fn close(&mut self) -> bool {
        // Windows doesn't start it from here if it's set to run as administrator.
        Command::new(self.folder.join("steam.exe")).arg("-shutdown").creation_flags(NO_CONSOLE).spawn().is_ok()
    }

    fn end(&mut self) -> bool {
        let mut can = true;
        for process in processes().iter().filter(|p| p.name == "steam.exe" || p.name == "steamwebhelper.exe") {
            unsafe {
                let handle = OpenProcess(PROCESS_TERMINATE, 0, process.id);
                if !handle.is_null() {
                    TerminateProcess(handle, 1);
                    CloseHandle(handle);
                } else if process.name == "steam.exe" && GetLastError() == ERROR_ACCESS_DENIED {
                    can = false;
                }
            }
        }
        can
    }

    fn prepare(&mut self, start: &Start<'_>) -> Result<(), String> {
        prepare_files(&self.folder, start)?;
        write(KEY, "AutoLoginUser", &Value::Words(&if start.alone { as_steam_writes(&self.folder, &start.job.login) } else { String::new() }))?;
        if start.alone {
            write(KEY, "RememberPassword", &Value::Number(1))?;
        }
        // What's in here afterwards is who signed in this time.
        write(ACTIVE, "ActiveUser", &Value::Number(0))
    }

    fn launch(&mut self, quiet: bool) -> Result<(), String> {
        let mut steam = Command::new(self.folder.join("steam.exe"));
        if quiet {
            steam.arg("-silent");
        }
        steam.current_dir(&self.folder).spawn().map(|_| ()).map_err(|_| "Steam couldn’t be started".into())
    }

    fn signed_in(&mut self) -> Option<u32> {
        signed_in()
    }

    fn screen(&mut self) -> Screen {
        let Some((window, own)) = self.window() else { return Screen::Nothing };
        let look = self.reader.look(window);
        match screen(&look) {
            // Steam's own window with something in it that isn't about signing in.
            Screen::Loading if own && look.total > 2 => Screen::Client,
            shown => shown,
        }
    }

    fn fill(&mut self, login: &str, password: &Secret, stay: bool) -> bool {
        self.at(|reader, window| reader.fill(window, login, password, stay))
    }

    fn other_account(&mut self) -> bool {
        self.at(Reader::other_account)
    }

    fn code_instead(&mut self) -> bool {
        self.at(Reader::code_instead)
    }

    fn enter(&mut self, code: &str) -> bool {
        self.at(|reader, window| reader.enter(window, code))
    }
}
