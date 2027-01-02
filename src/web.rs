//! Asking Steam's own sites something, with the parts of Windows that do so. Besides `renew/`, which looks for new
//! versions if that's switched on, this is the only file that reaches the internet. It only goes to the addresses below, and nothing in
//! it runs until someone opens the confirmations.

use crate::vault::Secret;
use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::Duration,
};
use zeroize::Zeroizing;

pub const API: &str = "api.steampowered.com";
pub const COMMUNITY: &str = "steamcommunity.com";
/// Pictures of people and items.
const PICTURES: [&str; 2] = [".steamstatic.com", ".akamaihd.net"];
/// More than anything that's asked for here ever is.
const MOST: usize = 8 * 1024 * 1024;

pub struct Ask {
    pub host: String,
    pub path: Zeroizing<String>,
    pub cookie: Option<Secret>,
    /// Sent along as a form if there is one.
    pub form: Option<Zeroizing<String>>,
}

impl Ask {
    pub fn get(host: &str, path: impl Into<String>) -> Self {
        Self { host: host.into(), path: Zeroizing::new(path.into()), cookie: None, form: None }
    }

    pub fn post(host: &str, path: impl Into<String>, fields: &[(&str, &str)]) -> Self {
        Self { form: Some(form(fields)), ..Self::get(host, path) }
    }

    pub fn as_who(mut self, cookie: Secret) -> Self {
        self.cookie = Some(cookie);
        self
    }
}

#[derive(Default)]
pub struct Answer {
    pub status: u16,
    /// What Steam itself says came of it. 1 is good.
    pub result: Option<i32>,
    /// Seconds to stay away for.
    pub wait: Option<u64>,
    /// When it was sent, in seconds since 1970, by the clock over there.
    pub at: Option<u64>,
    pub body: Zeroizing<Vec<u8>>,
}

/// There was no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Silence;

pub trait Web {
    fn ask(&self, ask: &Ask) -> Result<Answer, Silence>;
    /// Seconds since 1970.
    fn clock(&self) -> u64;
    /// How many seconds this PC is ahead of Steam, going by its last answer. Below 0 it's behind.
    fn ahead(&self) -> Option<i64> {
        None
    }
    fn rest(&self, long: Duration);
}

pub fn is_steams(host: &str) -> bool {
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    plain && (host == API || host == COMMUNITY || PICTURES.iter().any(|end| host.ends_with(end)))
}

/// The host and the path of a picture's address, if it's one of Steam's.
pub fn picture_at(address: &str) -> Option<(&str, &str)> {
    let rest = address.strip_prefix("https://")?;
    let at = rest.find('/')?;
    let (host, path) = rest.split_at(at);
    let clean = path.bytes().all(|b| b.is_ascii_graphic());
    (clean && PICTURES.iter().any(|end| host.ends_with(end)) && is_steams(host)).then_some((host, path))
}

pub fn escape(text: &str) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(text.len() * 3));
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.extend(['%', HEX[usize::from(b >> 4)] as char, HEX[usize::from(b & 15)] as char]);
        }
    }
    out
}

pub fn form(fields: &[(&str, &str)]) -> Zeroizing<String> {
    // Never has to grow, and so leaves no copies behind.
    let size = fields.iter().map(|(name, value)| 3 * (name.len() + value.len()) + 2).sum();
    let mut out = Zeroizing::new(String::with_capacity(size));
    for (name, value) in fields {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&escape(name));
        out.push('=');
        out.push_str(&escape(value));
    }
    out
}

pub fn base64(bytes: &[u8]) -> Zeroizing<String> {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Zeroizing::new(String::with_capacity(bytes.len().div_ceil(3) * 4));
    for three in bytes.chunks(3) {
        let whole = three.iter().fold(0u32, |all, b| all << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for at in 0..4 {
            out.push(if at <= three.len() { LETTERS[(whole >> (18 - 6 * at) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The real one, for one thing that's done. It keeps its line to Steam open until then for pictures and names, which come by the dozen:
/// greeting Steam again for each took longer than getting them. Whatever has a key in it still goes over a line of its own.
#[derive(Default)]
pub struct Net {
    line: OnceLock<Option<windows::Session>>,
    ahead: Mutex<Option<i64>>,
}

impl Web for Net {
    fn ask(&self, ask: &Ask) -> Result<Answer, Silence> {
        if !is_steams(&ask.host) {
            return Err(Silence);
        }
        // Signing in also takes keys in an address.
        if ask.cookie.is_some() || ask.form.is_some() || ask.host == API {
            let answer = windows::Session::new()?.ask(ask, 443, true)?;
            // Pictures and names may have been kept somewhere on the way, with an old time on them. These never are.
            if let Some(at) = answer.at {
                *self.ahead.lock().unwrap_or_else(PoisonError::into_inner) = Some(self.clock() as i64 - at as i64);
            }
            return Ok(answer);
        }
        self.line.get_or_init(|| windows::Session::new().ok()).as_ref().ok_or(Silence)?.ask(ask, 443, true)
    }

    fn clock(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
    }

    fn ahead(&self) -> Option<i64> {
        *self.ahead.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn rest(&self, long: Duration) {
        std::thread::sleep(long);
    }
}

#[cfg(not(windows))]
#[path = "linux/web.rs"]
mod windows;

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::c_void, ptr::{null, null_mut}};
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Networking::WinHttp::*,
        System::Time::SystemTimeToFileTime,
    };

    struct Handle(*mut c_void);

    impl Handle {
        fn new(raw: *mut c_void) -> Result<Self, Silence> {
            if raw.is_null() { Err(Silence) } else { Ok(Self(raw)) }
        }

        fn set(&self, option: u32, value: u32) -> Result<(), Silence> {
            let done = unsafe { WinHttpSetOption(self.0, option, (&raw const value).cast(), 4) };
            if done == 0 { Err(Silence) } else { Ok(()) }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    pub(super) fn wide(text: &str) -> Zeroizing<Vec<u16>> {
        // Given its room up front: growing would leave pieces behind.
        let mut out = Zeroizing::new(Vec::with_capacity(text.len() + 1));
        out.extend(text.encode_utf16().chain([0]));
        out
    }

    fn heading(request: &Handle, name: &str) -> Option<String> {
        let name = wide(name);
        let mut text = [0u16; 128];
        let mut size = size_of_val(&text) as u32;
        let found = unsafe { WinHttpQueryHeaders(request.0, WINHTTP_QUERY_CUSTOM, name.as_ptr(), text.as_mut_ptr().cast(), &mut size, null_mut()) };
        (found != 0).then(|| String::from_utf16_lossy(&text[..(size as usize / 2).min(text.len())]).trim().to_owned())
    }

    fn sent(request: &Handle) -> Option<u64> {
        let (mut day, mut size) = (SYSTEMTIME::default(), size_of::<SYSTEMTIME>() as u32);
        let mut time = FILETIME::default();
        let found = unsafe {
            WinHttpQueryHeaders(request.0, WINHTTP_QUERY_DATE | WINHTTP_QUERY_FLAG_SYSTEMTIME, null(), (&raw mut day).cast(), &mut size, null_mut()) != 0
                && SystemTimeToFileTime(&day, &mut time) != 0
        };
        // Counted in tenths of a microsecond, from 1601.
        let since = (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) / 10_000_000;
        since.checked_sub(11_644_473_600).filter(|_| found)
    }

    pub struct Session(Handle);

    // Windows lets any thread use one.
    unsafe impl Send for Session {}
    unsafe impl Sync for Session {}

    impl Session {
        pub fn new() -> Result<Self, Silence> {
            // What Steam's own phone app says it is. Its confirmations turn away anything they don't know.
            let agent = wide("okhttp/4.9.2");
            let session = Handle::new(unsafe { WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0) })?;
            unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 20_000) };
            Ok(Self(session))
        }

        pub fn ask(&self, what: &Ask, port: u16, secure: bool) -> Result<Answer, Silence> {
            ask(&self.0, what, port, secure)
        }
    }

    fn ask(session: &Handle, ask: &Ask, port: u16, secure: bool) -> Result<Answer, Silence> {
        let (host, path) = (wide(&ask.host), wide(&ask.path));
        let verb = wide(if ask.form.is_some() { "POST" } else { "GET" });
        let mut heads = Zeroizing::new(String::with_capacity(4096));
        heads.push_str("Accept-Language: en-US,en;q=0.9\r\n");
        if ask.form.is_some() {
            heads.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
        }
        if let Some(cookie) = &ask.cookie {
            // Nothing in it may start another line.
            if cookie.show().bytes().any(|b| b.is_ascii_control()) {
                return Err(Silence);
            }
            for part in ["Cookie: ", cookie.show(), "\r\n"] {
                heads.push_str(part);
            }
        }
        let heads = wide(&heads);
        let form = ask.form.as_deref().map_or(&[][..], |form| form.as_bytes());
        unsafe {
            let there = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
            let request = Handle::new(WinHttpOpenRequest(there.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), if secure { WINHTTP_FLAG_SECURE } else { 0 }))?;
            // Who's asking mustn't be passed on to wherever an answer points, nor kept.
            request.set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?;
            request.set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION)?;
            let _ = request.set(WINHTTP_OPTION_DECOMPRESSION, WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE);
            let body = if form.is_empty() { null() } else { form.as_ptr().cast() };
            if WinHttpSendRequest(request.0, heads.as_ptr(), heads.len() as u32 - 1, body, form.len() as u32, form.len() as u32, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
                return Err(Silence);
            }
            let (mut status, mut size) = (0u32, 4u32);
            if WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, null_mut()) == 0 {
                return Err(Silence);
            }
            let mut part = Zeroizing::new(vec![0u8; 16 * 1024]);
            // Whatever has a key in it fits in here without growing.
            let mut body = Zeroizing::new(Vec::with_capacity(part.len()));
            loop {
                let mut got = 0;
                if WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut got) == 0 || body.len() + got as usize > MOST {
                    return Err(Silence);
                }
                if got == 0 {
                    break;
                }
                body.extend_from_slice(&part[..got as usize]);
            }
            let number = |name| heading(&request, name).and_then(|text| text.parse::<i64>().ok());
            Ok(Answer {
                status: status as u16,
                result: number("x-eresult").map(|n| n as i32),
                wait: number("retry-after").and_then(|n| u64::try_from(n).ok()),
                at: sent(&request),
                body,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    /// Something on this PC that hears one question and gives this answer.
    fn heard(answer: &'static str, ask: impl FnOnce(u16) -> Result<Answer, Silence>) -> (String, Result<Answer, Silence>) {
        let there = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = there.local_addr().unwrap().port();
        let hears = std::thread::spawn(move || {
            let (mut line, _) = there.accept().unwrap();
            let mut all = Vec::new();
            let mut part = [0; 4096];
            loop {
                let got = line.read(&mut part).unwrap();
                all.extend_from_slice(&part[..got]);
                let text = String::from_utf8_lossy(&all).into_owned();
                let long = text.to_lowercase().split("content-length: ").nth(1).and_then(|rest| rest.split("\r\n").next()?.parse().ok()).unwrap_or(0);
                if got == 0 || text.split_once("\r\n\r\n").is_some_and(|(_, body)| body.len() >= long) {
                    line.write_all(answer.as_bytes()).unwrap();
                    return text;
                }
            }
        });
        let answer = ask(port);
        (hears.join().unwrap(), answer)
    }

    fn here(ask: Ask) -> Ask {
        Ask { host: "127.0.0.1".into(), ..ask }
    }

    #[test]
    fn what_goes_out_is_what_was_asked() {
        let ask = here(Ask::post(API, "/a?b=1", &[("cid[]", "7"), ("k", "a+b/c=")]).as_who(Secret::new("steamLoginSecure=1%7C%7Cmade-up")));
        let (heard, answer) = heard("HTTP/1.1 200 OK\r\nx-eresult: 15\r\nRetry-After: 90\r\nDate: Wed, 30 Dec 2026 07:15:00 GMT\r\nContent-Length: 2\r\n\r\nok", |port| windows::Session::new()?.ask(&ask, port, false));
        assert!(heard.starts_with("POST /a?b=1 HTTP/1.1\r\n"), "{heard}");
        // The names of these may be written either way.
        let heard = heard.replace("user-agent:", "User-Agent:").replace("cookie:", "Cookie:");
        assert!(heard.contains("User-Agent: okhttp/4.9.2\r\n") && heard.contains("Cookie: steamLoginSecure=1%7C%7Cmade-up\r\n"), "{heard}");
        assert!(heard.ends_with("\r\n\r\ncid%5B%5D=7&k=a%2Bb%2Fc%3D"), "{heard}");
        let answer = answer.unwrap();
        assert_eq!((answer.status, answer.result, answer.wait, answer.at, &answer.body[..]), (200, Some(15), Some(90), Some(1_798_614_900), &b"ok"[..]));
    }

    #[test]
    fn it_never_follows_where_it_is_sent() {
        let ask = here(Ask::get(API, "/").as_who(Secret::new("a=b")));
        let (_, answer) = heard("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\n\r\n", |port| windows::Session::new()?.ask(&ask, port, false));
        assert_eq!(answer.unwrap().status, 302);
    }

    #[test]
    fn a_line_is_used_again() {
        let there = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = there.local_addr().unwrap().port();
        // It only ever picks up once, and answers three questions there.
        let hears = std::thread::spawn(move || {
            let (mut line, _) = there.accept().unwrap();
            for _ in 0..3 {
                let (mut all, mut part) = (Vec::new(), [0; 4096]);
                while !all.ends_with(b"\r\n\r\n") {
                    let got = line.read(&mut part).unwrap();
                    assert_ne!(got, 0);
                    all.extend_from_slice(&part[..got]);
                }
                line.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
            }
        });
        let session = windows::Session::new().unwrap();
        for at in ["/a", "/b", "/c"] {
            assert_eq!(&session.ask(&here(Ask::get(COMMUNITY, at)), port, false).unwrap().body[..], b"ok", "{at}");
        }
        hears.join().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn what_goes_to_windows_never_grows() {
        for text in ["", "a", &"a=b".repeat(500), &"✓é😀".repeat(50)] {
            let wide = windows::wide(text);
            assert_eq!((wide.capacity(), String::from_utf16(&wide[..wide.len() - 1]).unwrap().as_str()), (text.len() + 1, text));
        }
    }

    #[test]
    fn a_cookie_cannot_start_another_line() {
        let ask = here(Ask::get(API, "/").as_who(Secret::new("a=b\r\nHost: elsewhere")));
        assert!(windows::Session::new().unwrap().ask(&ask, 1, false).is_err());
    }
}
