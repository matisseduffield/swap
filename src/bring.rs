//! Accounts from elsewhere: maFiles, and the ones Steam knows on this PC.

use crate::{
    guard,
    steam::{self, User},
    vault::{Account, Contents, Secret, new_id},
};
use serde_json::Value;

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("").trim()
}

fn identity(value: &Value) -> Secret {
    Secret::new(if guard::is_secret(text(value)) { text(value) } else { "" })
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| text(value).parse().ok()).filter(|id| steam::short(*id).is_some())
}

fn wipe(value: &mut Value) {
    use zeroize::Zeroize;
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(all) => all.iter_mut().for_each(wipe),
        Value::Object(all) => all.values_mut().for_each(wipe),
        _ => {}
    }
}

/// Whether it's a maFile that Steam Desktop Authenticator has locked with a password: nothing but base64, and a lot of it.
pub fn is_encrypted(content: &str) -> bool {
    let content = content.trim();
    content.len() > 200 && content.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// A maFile, or just the secret out of one. None if there's no secret in it that makes codes.
pub fn guard_file(content: &str) -> Option<Account> {
    let content = content.trim().trim_start_matches('\u{feff}');
    if guard::is_secret(content) {
        return Some(Account { secret: Secret::new(content), ..Default::default() });
    }
    let mut all: Value = serde_json::from_str(content).ok()?;
    let secret = text(&all["shared_secret"]);
    let found = guard::is_secret(secret).then(|| Account {
        login: text(&all["account_name"]).into(),
        secret: Secret::new(secret),
        identity: identity(&all["identity_secret"]),
        device: text(&all["device_id"]).into(),
        recovery: Secret::new(text(&all["revocation_code"])),
        steam: number(&all["Session"]["SteamID"]).or_else(|| number(&all["steamid"])),
        ..Default::default()
    });
    wipe(&mut all);
    found
}

/// Digits out of whatever was typed or pasted, as many as a recovery code has.
pub fn recovery_digits(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(char::is_ascii_digit).take(RECOVERY)
}

/// How many digits follow the R of a recovery code.
pub const RECOVERY: usize = 5;

/// A recovery code the way Steam writes it. None if it isn't a whole one.
pub fn recovery(digits: &str) -> Option<Secret> {
    let mut code = String::with_capacity(1 + RECOVERY);
    code.push('R');
    code.push_str(digits);
    let code = Secret::new(code);
    (digits.len() == RECOVERY && digits.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

pub fn known(user: &User) -> Account {
    Account { id: new_id(), login: user.login.clone(), steam: Some(user.id), persona: user.persona.clone(), ..Default::default() }
}

fn same(a: &Account, b: &Account) -> bool {
    a.login.eq_ignore_ascii_case(&b.login) && !a.login.is_empty() || a.steam.is_some() && a.steam == b.steam
}

/// The one that's there already, by its name or its number.
pub fn find<'a>(contents: &'a Contents, account: &Account) -> Option<&'a Account> {
    contents.accounts.iter().find(|a| same(a, account))
}

pub fn has(contents: &Contents, account: &Account) -> bool {
    find(contents, account).is_some()
}

/// Adds what isn't there yet, and fills in what was missing about what is. Nothing that's there is replaced. How many were added,
/// and how many got something they didn't have. What goes with another authenticator than the one that's there stays out.
pub fn merge(contents: &mut Contents, new: Vec<Account>) -> (usize, usize) {
    let (mut added, mut filled) = (0, 0);
    for mut account in new {
        let Some(there) = contents.accounts.iter_mut().find(|a| same(a, &account)) else {
            contents.accounts.push(Account { id: new_id(), ..account });
            added += 1;
            continue;
        };
        let before = there.clone();
        if !there.secret.is_empty() && !account.secret.is_empty() && !guard::same(&there.secret, &account.secret) {
            (account.identity, account.recovery, account.device) = Default::default();
        }
        for (to, from) in [(&mut there.password, account.password), (&mut there.secret, account.secret), (&mut there.identity, account.identity), (&mut there.recovery, account.recovery)] {
            if to.is_empty() {
                *to = from;
            }
        }
        for (to, from) in [(&mut there.name, account.name), (&mut there.persona, account.persona), (&mut there.login, account.login), (&mut there.device, account.device)] {
            if to.is_empty() {
                *to = from;
            }
        }
        there.steam = there.steam.or(account.steam);
        filled += usize::from(*there != before);
    }
    (added, filled)
}
