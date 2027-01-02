//! Signing in the way Steam's phone app does, which is who Steam shows confirmations to. What comes of it stays in the encrypted
//! store, so the password is only used again once Steam has forgotten the last time.

use crate::{
    guard,
    vault::{Account, Secret},
    web::{API, Answer, Ask, Web, base64},
};
use serde_json::Value;
use std::time::Duration;
use zeroize::Zeroizing;

/// Why it didn't work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There's no way to approve anything for this account from here.
    NoKey,
    NoPassword,
    WrongPassword,
    WrongCode,
    /// Steam sends the code by email.
    Email,
    /// Steam only wants to hear it from the phone.
    Phone,
    /// Too often. The seconds to wait, if Steam said.
    Wait(Option<u64>),
    Offline,
    /// It knows who's asking no longer.
    Out,
    /// It was sent, but no answer came back.
    Unsure,
    /// It's still there after it was answered.
    NotTaken,
    Refused(String),
}

/// Being signed in.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub steam: u64,
    /// Lasts for months, and gets the other one.
    pub long: Secret,
    /// Lasts for a day.
    pub short: Secret,
    pub since: u64,
}

/// As long as one is used before asking for another, in seconds.
pub const FRESH: u64 = 6 * 3600;

const DUPLICATE: i32 = 29;

/// With what's kept from the last time, or with the password if that no longer counts.
pub fn enter(web: &dyn Web, account: &Account) -> Result<Session, Trouble> {
    if let Some(steam) = account.steam.filter(|_| !account.session.is_empty()) {
        match renew(web, steam, &account.session) {
            // Only Steam saying no is a reason to use the password.
            Err(Trouble::Out) => {}
            done => return done,
        }
    }
    sign_in(web, account)
}

/// Any answer that's the same whatever was asked.
pub(crate) fn usual(answer: &Answer) -> Result<(), Trouble> {
    match answer.status {
        200 => Ok(()),
        // Being sent on is how the site says that it doesn't know who's asking.
        301 | 302 | 303 | 401 | 403 => Err(Trouble::Out),
        429 => Err(Trouble::Wait(answer.wait.map(|wait| wait.clamp(30, 86_400)))),
        500.. => Err(Trouble::Refused("Steam isn’t answering right now".into())),
        other => Err(Trouble::Refused(format!("Steam said no ({other})"))),
    }
}

fn came_of(result: Option<i32>) -> Result<(), Trouble> {
    match result {
        None | Some(1) => Ok(()),
        Some(5) => Err(Trouble::WrongPassword),
        Some(65 | 88 | DUPLICATE) => Err(Trouble::WrongCode),
        Some(84 | 87) => Err(Trouble::Wait(None)),
        Some(15) => Err(Trouble::Out),
        Some(2 | 3 | 10 | 16 | 20) => Err(Trouble::Refused("Steam isn’t answering right now".into())),
        Some(other) => Err(Trouble::Refused(format!("Steam said no ({other})"))),
    }
}

/// No password goes along here, so its being wrong (5) is about what was kept, as are not signed in, taken back and too old (21, 26, 27).
fn renew(web: &dyn Web, steam: u64, long: &Secret) -> Result<Session, Trouble> {
    let ask = Ask::post(API, "/IAuthenticationService/GenerateAccessTokenForApp/v1/", &[("refresh_token", long.show()), ("steamid", &steam.to_string()), ("renewal_type", "0")]);
    let answer = web.ask(&ask).map_err(|_| Trouble::Offline)?;
    usual(&answer)?;
    came_of(answer.result).map_err(|why| if matches!(answer.result, Some(5 | 21 | 26 | 27)) { Trouble::Out } else { why })?;
    let mut all: Value = serde_json::from_slice(&answer.body).map_err(|_| odd())?;
    // Taken out rather than copied, so that it's wiped with the rest.
    let Some(Value::String(short)) = all.pointer_mut("/response/access_token").map(Value::take) else { return Err(Trouble::Out) };
    let short = Secret::new(short);
    if short.is_empty() { Err(Trouble::Out) } else { Ok(Session { steam, long: long.clone(), short, since: web.clock() }) }
}

fn odd() -> Trouble {
    Trouble::Refused("Steam’s answer made no sense".into())
}

fn call(web: &dyn Web, method: &str, message: &Message, post: bool) -> Result<Answer, Trouble> {
    let path = format!("/IAuthenticationService/{method}/v1/");
    let body = base64(&message.0);
    let fields = [("input_protobuf_encoded", &**body)];
    let ask = if post { Ask::post(API, path, &fields) } else { Ask::get(API, format!("{path}?{}", *crate::web::form(&fields))) };
    let answer = web.ask(&ask).map_err(|_| Trouble::Offline)?;
    usual(&answer)?;
    came_of(answer.result)?;
    Ok(answer)
}

pub fn sign_in(web: &dyn Web, account: &Account) -> Result<Session, Trouble> {
    if account.password.is_empty() || account.login.is_empty() {
        return Err(Trouble::NoPassword);
    }
    // The key to lock the password with, which is another one every time.
    let mut message = Message::default();
    message.text(1, &account.login);
    let answer = call(web, "GetPasswordRSAPublicKey", &message, false)?;
    let fields = read(&answer.body);
    let number = |field| text(&fields, field).and_then(|hex| from_hex(&hex)).ok_or_else(odd);
    let sealed = seal(&number(1)?, &number(2)?, account.password.show().as_bytes()).ok_or_else(odd)?;

    let mut message = Message::default();
    message.text(1, crate::NAME);
    message.text(2, &account.login);
    message.text(3, &base64(&sealed));
    message.number(4, whole(&fields, 3).ok_or_else(odd)?);
    message.number(6, 3); // The phone app,
    message.number(7, 1); // which stays signed in.
    message.text(8, "Mobile");
    let answer = call(web, "BeginAuthSessionViaCredentials", &message, true)?;
    let fields = read(&answer.body);
    let (Some(mut client), Some(request), Some(steam)) = (whole(&fields, 1), bytes(&fields, 2), whole(&fields, 5)) else { return Err(Trouble::WrongPassword) };

    // What it wants besides: 2 is a code by email, 3 the code from here, 4 and 5 a yes on the phone or by email.
    let wants: Vec<u64> = fields.iter().filter_map(|(field, value)| if let (4, Part::Bytes(inside)) = (field, value) { whole(&read(inside), 1) } else { None }).collect();
    if wants.contains(&3) {
        enter_code(web, account, client, steam)?;
    } else if wants.iter().any(|want| matches!(want, 2 | 5)) {
        return Err(Trouble::Email);
    } else if wants.contains(&4) {
        return Err(Trouble::Phone);
    }

    for _ in 0..12 {
        let mut message = Message::default();
        message.number(1, client);
        message.bytes(2, &request);
        let answer = call(web, "PollAuthSessionStatus", &message, true)?;
        let fields = read(&answer.body);
        if let Some(long) = text(&fields, 3).filter(|long| !long.is_empty()) {
            let long = Secret::new(&**long);
            let short = Secret::new(text(&fields, 4).as_deref().map_or("", |short| short));
            return if short.is_empty() { renew(web, steam, &long) } else { Ok(Session { steam, long, short, since: web.clock() }) };
        }
        client = whole(&fields, 1).filter(|new| *new != 0).unwrap_or(client);
        web.rest(Duration::from_secs(2));
    }
    Err(Trouble::Refused("Steam took too long".into()))
}

/// Steam takes each code once, so if this one was just used the next will do.
fn enter_code(web: &dyn Web, account: &Account, client: u64, steam: u64) -> Result<(), Trouble> {
    for again in [false, true] {
        let Some(code) = guard::code(&account.secret, web.clock()) else { return Err(Trouble::NoKey) };
        let mut message = Message::default();
        message.number(1, client);
        message.fixed(2, steam);
        message.text(3, &code);
        message.number(4, 3);
        match call(web, "UpdateAuthSessionWithSteamGuardCode", &message, true) {
            Err(Trouble::WrongCode) if !again => web.rest(Duration::from_secs(guard::left(web.clock()) + 1)),
            Err(why) => return Err(why),
            Ok(_) => return Ok(()),
        }
    }
    Err(Trouble::WrongCode)
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let bytes: Option<Vec<u8>> = text.as_bytes().chunks(2).map(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok().filter(|_| two.len() == 2)).collect();
    // A nought in front would make the key look longer than it is.
    bytes.map(|bytes| bytes.into_iter().skip_while(|b| *b == 0).collect()).filter(|bytes: &Vec<u8>| !bytes.is_empty())
}

/// RSA with PKCS #1 v1.5 padding.
#[cfg(not(windows))]
fn seal(modulus: &[u8], exponent: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    use rsa::BigUint;
    if !(128..=1024).contains(&modulus.len()) || exponent.len() > 8 || plain.len() + 11 > modulus.len() {
        return None;
    }
    let key = rsa::RsaPublicKey::new_with_max_size(BigUint::from_bytes_be(modulus), BigUint::from_bytes_be(exponent), 8192).ok()?;
    key.encrypt(&mut rsa::rand_core::OsRng, rsa::Pkcs1v15Encrypt, plain).ok().filter(|sealed| sealed.len() == modulus.len())
}

/// RSA with PKCS #1 v1.5 padding, done by Windows.
#[cfg(windows)]
fn seal(modulus: &[u8], exponent: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::*;
    if !(128..=1024).contains(&modulus.len()) || exponent.len() > 8 || plain.len() + 11 > modulus.len() {
        return None;
    }
    let mut blob = Vec::new();
    for n in [BCRYPT_RSAPUBLIC_MAGIC, modulus.len() as u32 * 8, exponent.len() as u32, modulus.len() as u32, 0, 0] {
        blob.extend_from_slice(&n.to_le_bytes());
    }
    blob.extend_from_slice(exponent);
    blob.extend_from_slice(modulus);
    let mut out = vec![0; modulus.len()];
    let mut size = 0;
    unsafe {
        let mut key = null_mut();
        if BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, null_mut(), BCRYPT_RSAPUBLIC_BLOB, &mut key, blob.as_ptr(), blob.len() as u32, 0) != 0 {
            return None;
        }
        let done = BCryptEncrypt(key, plain.as_ptr(), plain.len() as u32, null(), null_mut(), 0, out.as_mut_ptr(), out.len() as u32, &mut size, BCRYPT_PAD_PKCS1);
        BCryptDestroyKey(key);
        (done == 0 && size as usize == out.len()).then_some(out)
    }
}

// ---------------------------------------------------------------- how Steam writes these messages (protobuf)

#[derive(Default)]
pub struct Message(pub Zeroizing<Vec<u8>>);

impl Message {
    fn varint(&mut self, mut n: u64) {
        while n > 127 {
            self.0.push(n as u8 | 128);
            n >>= 7;
        }
        self.0.push(n as u8);
    }

    pub fn number(&mut self, field: u32, n: u64) {
        self.varint(u64::from(field) << 3);
        self.varint(n);
    }

    pub fn fixed(&mut self, field: u32, n: u64) {
        self.varint(u64::from(field) << 3 | 1);
        self.0.extend_from_slice(&n.to_le_bytes());
    }

    pub fn bytes(&mut self, field: u32, bytes: &[u8]) {
        self.varint(u64::from(field) << 3 | 2);
        self.varint(bytes.len() as u64);
        self.0.extend_from_slice(bytes);
    }

    pub fn text(&mut self, field: u32, text: &str) {
        self.bytes(field, text.as_bytes());
    }
}

pub enum Part<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Whatever can be read, up to where it stops making sense.
pub fn read(mut rest: &[u8]) -> Vec<(u32, Part<'_>)> {
    fn varint(rest: &mut &[u8]) -> Option<u64> {
        let mut n = 0;
        for at in 0..10 {
            let (first, others) = rest.split_first()?;
            *rest = others;
            n |= u64::from(first & 127) << (7 * at);
            if first & 128 == 0 {
                return Some(n);
            }
        }
        None
    }
    fn take<'a>(rest: &mut &'a [u8], many: u64) -> Option<&'a [u8]> {
        let (part, others) = rest.split_at_checked(usize::try_from(many).ok()?)?;
        *rest = others;
        Some(part)
    }
    fn one<'a>(rest: &mut &'a [u8]) -> Option<(u32, Part<'a>)> {
        let tag = varint(rest)?;
        let value = match tag & 7 {
            0 => Part::Number(varint(rest)?),
            1 => Part::Number(u64::from_le_bytes(take(rest, 8)?.try_into().ok()?)),
            2 => {
                let many = varint(rest)?;
                Part::Bytes(take(rest, many)?)
            }
            5 => Part::Number(u32::from_le_bytes(take(rest, 4)?.try_into().ok()?).into()),
            _ => return None,
        };
        Some((u32::try_from(tag >> 3).ok()?, value))
    }
    std::iter::from_fn(|| one(&mut rest)).collect()
}

pub fn whole(fields: &[(u32, Part<'_>)], field: u32) -> Option<u64> {
    fields.iter().find_map(|(f, value)| if let Part::Number(n) = value { (*f == field).then_some(*n) } else { None })
}

pub fn bytes(fields: &[(u32, Part<'_>)], field: u32) -> Option<Zeroizing<Vec<u8>>> {
    fields.iter().find_map(|(f, value)| if let Part::Bytes(b) = value { (*f == field).then(|| Zeroizing::new(b.to_vec())) } else { None })
}

pub fn text(fields: &[(u32, Part<'_>)], field: u32) -> Option<Zeroizing<String>> {
    let bytes = bytes(fields, field)?;
    Some(Zeroizing::new(std::str::from_utf8(&bytes).ok()?.to_owned()))
}
