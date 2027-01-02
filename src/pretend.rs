//! A made-up Steam for the tests and for trying things out: it knows one account, checks everything it's sent the way the real one
//! does, and has a few things waiting for a yes. Nothing in here reaches the internet.

use crate::{
    confirm,
    guard,
    session::{Message, bytes, read, text, whole},
    vault::{Account, Secret},
    web::{API, Answer, Ask, COMMUNITY, Silence, Web, base64, is_steams},
};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::Mutex, time::Duration};
use zeroize::Zeroizing;

/// What goes wrong the next time something with this in its path is asked.
pub struct Upset {
    pub at: &'static str,
    /// Whether it's done all the same, and only the answer is another.
    pub done: bool,
    pub instead: Result<Answer, Silence>,
}

#[derive(Default)]
struct State {
    clock: u64,
    waiting: Vec<Value>,
    pages: HashMap<String, String>,
    names: HashMap<String, Value>,
    pictures: HashMap<String, Vec<u8>>,
    used: HashSet<String>,
    long: Option<String>,
    short: Option<String>,
    begun: bool,
    let_in: bool,
    made: u32,
    upsets: Vec<Upset>,
    /// How much longer a yes or no takes to get there.
    stall: Duration,
    log: Vec<String>,
    answered: Vec<(String, bool)>,
}

pub struct Pretend {
    account: Account,
    steam: u64,
    key: key::Key,
    /// What signing in asks for besides the password.
    pub wants: Vec<u64>,
    slow: Duration,
    /// How many seconds the PC is ahead of Steam.
    pub ahead: i64,
    state: Mutex<State>,
}

impl Pretend {
    pub fn new(account: Account, steam: u64, clock: u64) -> Self {
        Self { account, steam, key: key::Key::new().expect("Windows makes keys"), wants: vec![3, 4], slow: Duration::ZERO, ahead: 0, state: Mutex::new(State { clock, ..Default::default() }) }
    }

    /// Takes as long to answer as the real one, by the real clock.
    pub fn taking(mut self, slow: Duration) -> Self {
        self.slow = slow;
        self
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub fn put(&self, waiting: Value, page: &str) {
        let mut state = self.state();
        state.pages.insert(waiting["id"].as_str().unwrap_or("").into(), page.into());
        state.waiting.push(waiting);
    }

    /// Answered somewhere else.
    pub fn take(&self, ids: &[&str]) {
        self.state().waiting.retain(|one| !ids.iter().any(|id| one["id"] == **id));
    }

    pub fn call_it(&self, which: &str, name: &str) {
        self.describe(which, json!({ "name": name, "market_name": name }));
    }

    /// The same with everything Steam says about an item.
    pub fn describe(&self, which: &str, about: Value) {
        self.state().names.insert(which.into(), about);
    }

    pub fn show(&self, address: &str, picture: Vec<u8>) {
        self.state().pictures.insert(address.into(), picture);
    }

    pub fn upset(&self, upset: Upset) {
        self.state().upsets.push(upset);
    }

    pub fn stall(&self, long: Duration) {
        self.state().stall = long;
    }

    /// Nobody's signed in any more.
    pub fn forget(&self, long_too: bool) {
        let mut state = self.state();
        state.short = None;
        if long_too {
            state.long = None;
        }
    }

    pub fn later(&self, seconds: u64) {
        self.state().clock += seconds;
    }

    /// What has been asked since the last time, by path.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.state().log)
    }

    pub fn answered(&self) -> Vec<(String, bool)> {
        self.state().answered.clone()
    }

    fn think(&self, ask: &Ask) -> Answer {
        let (path, query) = ask.path.split_once('?').unwrap_or((&ask.path, ""));
        let fields = fields(ask.form.as_deref().map_or(query, |form| form));
        if ask.host == API {
            return self.api(path.trim_start_matches("/IAuthenticationService/").trim_end_matches("/v1/"), &fields);
        }
        if ask.host != COMMUNITY {
            return match self.state().pictures.get(&format!("https://{}{}", ask.host, *ask.path)) {
                Some(picture) => Answer { status: 200, body: Zeroizing::new(picture.clone()), ..Default::default() },
                None => status(404),
            };
        }
        if let Some(which) = path.strip_prefix("/economy/itemclasshover/") {
            assert!(ask.cookie.is_none(), "names are asked without saying who's asking");
            return match self.state().names.get(which) {
                Some(about) => page(hover(about)),
                None => status(429),
            };
        }
        self.mobile(ask, path, &fields)
    }

    fn api(&self, method: &str, fields: &[(String, String)]) -> Answer {
        let get = |name: &str| field(fields, name);
        let mut state = self.state();
        if method == "GenerateAccessTokenForApp" {
            if state.long.as_deref() != Some(get("refresh_token")) || get("steamid") != self.steam.to_string() {
                return Answer { result: Some(15), ..page("{\"response\":{}}") };
            }
            let short = state.new_token("short");
            state.short = Some(short.clone());
            return Answer { result: Some(1), ..page(json!({ "response": { "access_token": short } }).to_string()) };
        }
        let sent = from_base64(get("input_protobuf_encoded"));
        let sent = read(&sent);
        let mut out = Message::default();
        let no = |result| Answer { status: 200, result: Some(result), ..Default::default() };
        match method {
            "GetPasswordRSAPublicKey" => {
                out.text(1, &self.key.modulus);
                out.text(2, &self.key.exponent);
                out.number(3, 1234);
            }
            "BeginAuthSessionViaCredentials" => {
                let sealed = from_base64(&text(&sent, 3).unwrap_or_default());
                let right = self.key.open(&sealed).is_some_and(|plain| plain == self.account.password.show().as_bytes());
                if !right || text(&sent, 2).as_deref().map(String::as_str) != Some(&self.account.login) || whole(&sent, 4) != Some(1234) {
                    return no(5);
                }
                (state.begun, state.let_in) = (true, self.wants.is_empty());
                out.number(1, 77);
                out.bytes(2, b"request");
                out.fixed(5, self.steam);
                for want in &self.wants {
                    let mut inside = Message::default();
                    inside.number(1, *want);
                    out.bytes(4, &inside.0);
                }
            }
            "UpdateAuthSessionWithSteamGuardCode" => {
                let code = text(&sent, 3).map(|code| code.to_string()).unwrap_or_default();
                if !state.begun || whole(&sent, 1) != Some(77) || whole(&sent, 2) != Some(self.steam) || guard::code(&self.account.secret, state.clock).as_ref() != Some(&code) {
                    return no(88);
                }
                if !state.used.insert(code) {
                    return no(29);
                }
                state.let_in = true;
            }
            "PollAuthSessionStatus" => {
                if whole(&sent, 1) != Some(77) || bytes(&sent, 2).as_deref().map(Vec::as_slice) != Some(b"request") {
                    return no(9);
                }
                if state.let_in {
                    let (long, short) = (state.new_token("long"), state.new_token("short"));
                    out.text(3, &long);
                    out.text(4, &short);
                    (state.long, state.short, state.begun) = (Some(long), Some(short), false);
                }
            }
            other => panic!("nobody asks for {other}"),
        }
        Answer { status: 200, result: Some(1), body: out.0, ..Default::default() }
    }

    fn mobile(&self, ask: &Ask, path: &str, fields: &[(String, String)]) -> Answer {
        let get = |name: &str| field(fields, name);
        let mut state = self.state();
        let cookie = state.short.as_ref().map(|short| format!("steamLoginSecure={}%7C%7C{short}", self.steam));
        if cookie.is_none() || ask.cookie.as_ref().map(Secret::show) != cookie.as_deref() {
            return page("{\"success\":false,\"needauth\":true}");
        }
        let time: u64 = get("t").parse().unwrap_or(0);
        let right = time.abs_diff(state.clock) < 60
            && confirm::sign(&self.account.identity, time, get("tag")).is_some_and(|key| *key == get("k"))
            && get("a") == self.steam.to_string()
            && get("p") == confirm::device(&self.account, self.steam);
        if !right {
            return page("{\"success\":false,\"message\":\"Invalid authenticator\"}");
        }
        if path == "/mobileconf/getlist" && get("tag") == "conf" {
            return page(json!({ "success": true, "conf": state.waiting }).to_string());
        }
        if let Some(id) = path.strip_prefix("/mobileconf/details/").filter(|_| get("tag") == "details") {
            return match state.pages.get(id) {
                Some(html) => page(json!({ "success": true, "html": html }).to_string()),
                None => page("{\"success\":false}"),
            };
        }
        if path == "/mobileconf/multiajaxop" && ask.form.is_some() && get("tag") == get("op") {
            let yes = match get("op") {
                "allow" => true,
                "cancel" => false,
                _ => return page("{\"success\":false}"),
            };
            let all = |name: &str| fields.iter().filter(|(n, _)| n == name).map(|(_, v)| v.clone()).collect::<Vec<_>>();
            let (ids, nonces) = (all("cid[]"), all("ck[]"));
            let known = |(id, nonce): (&String, &String)| state.waiting.iter().any(|w| w["id"] == **id && w["nonce"] == **nonce);
            if ids.is_empty() || ids.len() != nonces.len() || !ids.iter().zip(&nonces).all(known) {
                return page("{\"success\":false,\"message\":\"Not found\"}");
            }
            state.waiting.retain(|w| !ids.iter().any(|id| w["id"] == **id));
            state.answered.extend(ids.into_iter().map(|id| (id, yes)));
            return page("{\"success\":true}");
        }
        status(404)
    }
}

impl State {
    fn new_token(&mut self, kind: &str) -> String {
        self.made += 1;
        format!("made-up.{kind}.{}", self.made)
    }
}

impl Web for Pretend {
    fn ask(&self, ask: &Ask) -> Result<Answer, Silence> {
        assert!(is_steams(&ask.host), "{} isn't Steam's", ask.host);
        std::thread::sleep(self.slow);
        if ask.path.contains("multiajaxop") {
            let stall = self.state().stall;
            std::thread::sleep(stall);
        }
        let upset = {
            let mut state = self.state();
            state.log.push(ask.path.split('?').next().unwrap_or("").to_owned());
            let at = state.upsets.iter().position(|upset| ask.path.contains(upset.at));
            at.map(|at| state.upsets.remove(at))
        };
        match upset {
            Some(upset) => {
                if upset.done {
                    self.think(ask);
                }
                upset.instead
            }
            None => Ok(self.think(ask)),
        }
    }

    fn clock(&self) -> u64 {
        self.state().clock.saturating_add_signed(self.ahead)
    }

    fn ahead(&self) -> Option<i64> {
        Some(self.ahead)
    }

    fn rest(&self, long: Duration) {
        self.state().clock += long.as_secs();
        std::thread::sleep(self.slow);
    }
}

pub fn page(body: impl Into<String>) -> Answer {
    Answer { status: 200, body: Zeroizing::new(body.into().into_bytes()), ..Default::default() }
}

pub fn status(status: u16) -> Answer {
    Answer { status, ..Default::default() }
}

fn field<'a>(fields: &'a [(String, String)], name: &str) -> &'a str {
    fields.iter().find(|(n, _)| n == name).map_or("", |(_, value)| value)
}

fn fields(text: &str) -> Vec<(String, String)> {
    let plain = |text: &str| {
        let mut out = Vec::new();
        let mut rest = text.bytes();
        while let Some(b) = rest.next() {
            if b == b'%' {
                let two: String = rest.by_ref().take(2).map(char::from).collect();
                out.push(u8::from_str_radix(&two, 16).expect("two figures after a %"));
            } else {
                out.push(b);
            }
        }
        String::from_utf8(out).expect("text")
    };
    text.split('&').filter_map(|one| one.split_once('=')).map(|(name, value)| (plain(name), plain(value))).collect()
}

fn from_base64(text: &str) -> Vec<u8> {
    let (mut held, mut count, mut out) = (0u32, 0, Vec::new());
    for b in text.bytes().filter(|b| *b != b'=') {
        let part = (0..64u8).find(|n| base64(&[n << 2]).as_bytes()[0] == b).expect("base64");
        held = held << 6 | u32::from(part);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((held >> count) as u8);
        }
    }
    out
}

/// What Steam's page about a trade looks like, as far as it's read here. Items are a game, a class, and a picture.
pub fn trade_page(partner: &str, face: &str, give: &[(u64, u64, &str)], get: &[(u64, u64, &str)]) -> String {
    let side = |which: &str, face: &str, items: &[(u64, u64, &str)]| {
        let items: String = items.iter().map(|(game, class, picture)| format!("<div class=\"trade_item \" data-economy-item=\"classinfo/{game}/{class}/0\"><img src=\"{picture}\" srcset=\"{picture} 1x, {picture}dpx2x 2x\"></div>")).collect();
        format!("<div class=\"tradeoffer_items {which}\"><div class=\"tradeoffer_avatar\"><img src=\"{face}\"></div><div class=\"tradeoffer_items_header\">Items</div><div class=\"tradeoffer_item_list\">{items}</div></div>")
    };
    format!(
        "<div class=\"mobileconf_trade_area\"><span class=\"trade_partner_headline_sub\"><a href=\"https://steamcommunity.com/profiles/1\">{partner}</a></span><div class=\"tradeoffer\"><div class=\"tradeoffer_items_ctn  active\">{}<div class=\"tradeoffer_items_rule\"></div>{}</div></div></div>",
        side("primary", "https://avatars.fastly.steamstatic.com/own.jpg", give),
        side("secondary", face, get)
    )
}

/// How Steam's pages say what an item is.
pub fn hover(about: &Value) -> String {
    format!("<script>BuildHover( 'economy_item_1',  {about}, UserYou );</script>")
}

pub fn sale_page(name: &str, picture: &str) -> String {
    format!("<div class=\"mobileconf_listing_prices\">You will receive <span>$1.00</span></div><div id=\"confiteminfo\"><img id=\"confiteminfo_item_icon_img\" src=\"{picture}\"><div id=\"confiteminfo_item_name\" class=\"hover_item_name\">{name}</div></div>")
}

/// A key pair, so that it's certain the password arrives as it was typed.
#[cfg(not(windows))]
mod key {
    use rsa::{RsaPrivateKey, traits::PublicKeyParts};

    pub struct Key {
        pair: RsaPrivateKey,
        pub modulus: String,
        pub exponent: String,
    }

    impl Key {
        pub fn new() -> Option<Self> {
            let pair = RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048).ok()?;
            let hex = |bytes: Vec<u8>| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            // Steam writes it as 010001.
            let (modulus, exponent) = (hex(pair.n().to_bytes_be()), format!("{:0>6}", hex(pair.e().to_bytes_be())));
            Some(Self { pair, modulus, exponent })
        }

        pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
            self.pair.decrypt(rsa::Pkcs1v15Encrypt, sealed).ok()
        }
    }
}

/// A key pair, so that it's certain the password arrives as it was typed.
#[cfg(windows)]
mod key {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::*;

    pub struct Key {
        handle: BCRYPT_KEY_HANDLE,
        pub modulus: String,
        pub exponent: String,
    }

    // Windows lets any thread use one.
    unsafe impl Send for Key {}
    unsafe impl Sync for Key {}

    impl Key {
        pub fn new() -> Option<Self> {
            unsafe {
                let mut handle = null_mut();
                if BCryptGenerateKeyPair(BCRYPT_RSA_ALG_HANDLE, &mut handle, 2048, 0) != 0 || BCryptFinalizeKeyPair(handle, 0) != 0 {
                    return None;
                }
                let mut blob = vec![0u8; 1024];
                let mut size = 0;
                if BCryptExportKey(handle, null_mut(), BCRYPT_RSAPUBLIC_BLOB, blob.as_mut_ptr(), blob.len() as u32, &mut size, 0) != 0 {
                    return None;
                }
                let number = |at: usize| u32::from_le_bytes(blob[at..at + 4].try_into().expect("four")) as usize;
                let (exponent, modulus) = (number(8), number(12));
                let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                // Steam writes it as 010001.
                Some(Self { handle, exponent: format!("{:0>6}", hex(&blob[24..24 + exponent])), modulus: hex(&blob[24 + exponent..24 + exponent + modulus]) })
            }
        }

        pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
            let mut out = vec![0u8; 256];
            let mut size = 0;
            let done = unsafe { BCryptDecrypt(self.handle, sealed.as_ptr(), sealed.len() as u32, null(), null_mut(), 0, out.as_mut_ptr(), out.len() as u32, &mut size, BCRYPT_PAD_PKCS1) };
            out.truncate(size as usize);
            (done == 0).then_some(out)
        }
    }

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { BCryptDestroyKey(self.handle) };
        }
    }
}
