//! Everything Steam wants a yes for from the phone app: trades, sales, a new phone number, an API key and so on. It looks, shows
//! what's in one, and passes on what someone here has pressed. Nothing is ever answered on its own.

use crate::{
    guard,
    session::{self, Session, Trouble, usual},
    steam,
    vault::{Account, Secret},
    web::{Ask, COMMUNITY, Web, base64, escape, form, picture_at},
};
use hmac::{Hmac, KeyInit, Mac};
use image::RgbaImage;
use serde_json::Value;
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Trade,
    Sale,
    Phone,
    Recovery,
    ApiKey,
    Family,
    /// Whatever else Steam comes up with. Its own words say what it is.
    Other,
}

impl Kind {
    fn of(number: i64) -> Self {
        match number {
            2 => Self::Trade,
            3 => Self::Sale,
            5 => Self::Phone,
            6 => Self::Recovery,
            9 => Self::ApiKey,
            11 => Self::Family,
            _ => Self::Other,
        }
    }

    /// Whether a yes changes the account itself, so that whoever didn't start it should say no.
    pub fn is_about_account(self) -> bool {
        !matches!(self, Self::Trade | Self::Sale)
    }
}

/// One thing that's waiting.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    /// Goes with the id to say that it's this one.
    nonce: Secret,
    pub kind: Kind,
    /// What Steam calls this kind.
    pub called: String,
    pub title: String,
    pub lines: Vec<String>,
    /// Something Steam itself warns about.
    pub warning: Option<String>,
    pub picture: Option<String>,
    pub time: u64,
}

/// An item in a trade or a sale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    pub picture: String,
    pub name: Option<String>,
    /// The numbers of the game and of what it is, to look up its name with.
    pub which: Option<(u64, u64, u64)>,
}

/// The number of Steam itself, which its cards, backgrounds and emoticons go by.
pub const STEAM: u64 = 753;

/// What an item is, in Steam's words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub name: String,
    /// Red, green and blue, for the games that have a colour for how rare something is.
    pub colour: Option<[u8; 3]>,
    /// The number of its game, or the name if that's all there is.
    pub game: Option<u64>,
    pub game_name: Option<String>,
    /// Such as "Rifle".
    pub kind: Option<String>,
    /// How worn it is.
    pub wear: Option<String>,
    /// Whatever else Steam says about it, a few lines at most.
    pub more: Vec<String>,
}

impl About {
    /// Its name without what's said beside it anyway, such as how worn it is or that it's a card.
    pub fn short(&self) -> &str {
        let said = [&self.wear, &self.kind].into_iter().flatten();
        said.fold(&*self.name, |name, word| name.strip_suffix(')').and_then(|name| name.strip_suffix(&**word)).and_then(|name| name.strip_suffix(" (")).filter(|name| !name.is_empty()).unwrap_or(name))
    }
}

/// What's in one, as far as Steam's page about it can be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inside {
    pub partner: Option<String>,
    /// Their number, if the page says so. A name or a picture can be anyone's.
    pub partner_id: Option<u64>,
    pub face: Option<String>,
    pub give: Vec<Thing>,
    pub get: Vec<Thing>,
    pub sale: Option<Thing>,
    /// What's for sale, if the page says more than its name.
    pub about: Option<About>,
    /// Whether both sides of a trade were found with everything on them. If not, nothing may be said about what's missing.
    pub whole: bool,
}

/// Signs what's asked, for a moment and one purpose.
pub fn sign(identity: &Secret, time: u64, tag: &str) -> Option<Zeroizing<String>> {
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&guard::key(identity.show())?).ok()?;
    mac.update(&time.to_be_bytes());
    mac.update(tag.as_bytes());
    Some(base64(&mac.finalize().into_bytes()))
}

/// The phone this says it is, always the same one for an account.
pub fn device(account: &Account, steam: u64) -> String {
    if !account.device.is_empty() {
        return account.device.clone();
    }
    let hex: String = Sha1::digest(steam.to_string().as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("android:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// One account's confirmations. Used on a thread of its own, as everything here waits for Steam.
pub struct Desk<'w> {
    web: &'w dyn Web,
    account: Account,
    session: Option<Session>,
}

impl<'w> Desk<'w> {
    pub fn new(web: &'w dyn Web, account: Account, session: Option<Session>) -> Self {
        Self { web, account, session }
    }

    /// To go on with the next time.
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// Does it signed in. If Steam says it doesn't know who's asking, then once more after signing in again: it did nothing yet.
    fn signed_in<T>(&mut self, act: impl Fn(&Self, &Session) -> Result<T, Trouble>) -> Result<T, Trouble> {
        self.try_signed_in(act).map_err(|why| match why {
            // Every key and code is made from the time, so a wrong clock has them all turned away.
            Trouble::WrongCode | Trouble::Refused(_) => self.web.ahead().and_then(wrong_clock).unwrap_or(why),
            _ => why,
        })
    }

    fn try_signed_in<T>(&mut self, act: impl Fn(&Self, &Session) -> Result<T, Trouble>) -> Result<T, Trouble> {
        if !guard::is_secret(self.account.identity.show()) {
            return Err(Trouble::NoKey);
        }
        let now = self.web.clock();
        if let Some(session) = self.session.clone().filter(|s| now.saturating_sub(s.since) < session::FRESH) {
            match act(self, &session) {
                Err(Trouble::Out) => {}
                done => return done,
            }
        }
        let kept = self.session.take();
        if let Some(kept) = kept {
            (self.account.steam, self.account.session) = (Some(kept.steam), kept.long);
        }
        let session = session::enter(self.web, &self.account)?;
        self.session = Some(session.clone());
        match act(self, &session) {
            Err(Trouble::Out) => {
                // What was kept may still get a new day, and yet not be let in here.
                let session = session::sign_in(self.web, &self.account)?;
                self.session = Some(session.clone());
                act(self, &session).map_err(|why| if why == Trouble::Out { Trouble::Refused("Steam didn’t let this account in".into()) } else { why })
            }
            done => done,
        }
    }

    fn fields(&self, session: &Session, tag: &str) -> Result<Vec<(&'static str, Zeroizing<String>)>, Trouble> {
        let time = self.web.clock();
        let key = sign(&self.account.identity, time, tag).ok_or(Trouble::NoKey)?;
        let plain = |text: String| Zeroizing::new(text);
        Ok(vec![
            ("p", plain(device(&self.account, session.steam))),
            ("a", plain(session.steam.to_string())),
            ("k", key),
            ("t", plain(time.to_string())),
            ("m", plain("react".into())),
            ("tag", plain(tag.into())),
        ])
    }

    fn cookie(session: &Session) -> Secret {
        Secret::new(format!("steamLoginSecure={}%7C%7C{}", session.steam, session.short.show()))
    }

    fn page(&self, session: &Session, page: &str, tag: &str) -> Result<Value, Trouble> {
        let fields = self.fields(session, tag)?;
        let fields: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let ask = Ask::get(COMMUNITY, format!("/mobileconf/{page}?{}", *form(&fields))).as_who(Self::cookie(session));
        let answer = self.web.ask(&ask).map_err(|_| Trouble::Offline)?;
        usual(&answer)?;
        read(&answer.body)
    }

    fn look(&self, session: &Session) -> Result<Vec<Item>, Trouble> {
        let all = self.page(session, "getlist", "conf")?;
        Ok(all["conf"].as_array().into_iter().flatten().filter_map(item).collect())
    }

    /// Everything that's waiting, newest first.
    pub fn list(&mut self) -> Result<Vec<Item>, Trouble> {
        let mut all = self.signed_in(Self::look)?;
        all.sort_by_key(|item| std::cmp::Reverse(item.time));
        Ok(all)
    }

    pub fn inside(&mut self, item: &Item) -> Result<Inside, Trouble> {
        let all = self.signed_in(|desk, session| desk.page(session, &format!("details/{}", *escape(&item.id)), "details"))?;
        Ok(inside(all["html"].as_str().unwrap_or("")))
    }

    /// Says yes or no to exactly these, and gives back what's waiting after that. It's sent once: if no answer comes back it may have
    /// counted or not, and that's what is said.
    pub fn answer(&mut self, items: &[Item], yes: bool) -> Result<Vec<Item>, Trouble> {
        if items.is_empty() {
            return self.list();
        }
        self.signed_in(|desk, session| {
            let op = if yes { "allow" } else { "cancel" };
            let mut fields = desk.fields(session, op)?;
            fields.push(("op", Zeroizing::new(op.into())));
            for item in items {
                fields.push(("cid[]", Zeroizing::new(item.id.clone())));
                fields.push(("ck[]", Zeroizing::new(item.nonce.show().into())));
            }
            let fields: Vec<(&str, &str)> = fields.iter().map(|(name, value)| (*name, value.as_str())).collect();
            let ask = Ask::post(COMMUNITY, "/mobileconf/multiajaxop", &fields).as_who(Self::cookie(session));
            let answer = desk.web.ask(&ask).map_err(|_| Trouble::Unsure)?;
            if answer.status >= 500 {
                return Err(Trouble::Unsure);
            }
            usual(&answer)?;
            if serde_json::from_slice::<Value>(&answer.body).is_err() {
                return Err(Trouble::Unsure);
            }
            read(&answer.body)
        })?;
        // It was sent, so whatever goes wrong from here on doesn't undo it.
        let left = self.list().map_err(|_| Trouble::Unsure)?;
        if left.iter().any(|there| items.iter().any(|item| item.id == there.id)) { Err(Trouble::NotTaken) } else { Ok(left) }
    }
}

/// Steam also takes the code before and the one after, so a little doesn't matter.
fn wrong_clock(ahead: i64) -> Option<Trouble> {
    let off = ahead.unsigned_abs();
    let long = match off {
        0..45 => return None,
        45..5400 => format!("{} min", (off + 30) / 60),
        5400..172_800 => format!("{} hours", (off + 1800) / 3600),
        _ => format!("{} days", (off + 43_200) / 86_400),
    };
    Some(Trouble::Refused(format!("This PC’s clock is {long} {}", if ahead > 0 { "fast" } else { "slow" })))
}

fn read(body: &[u8]) -> Result<Value, Trouble> {
    let all: Value = serde_json::from_slice(body).map_err(|_| Trouble::Refused("Steam’s answer made no sense".into()))?;
    // It's spelt both ways.
    if all["needauth"] == true || all["needsauth"] == true {
        return Err(Trouble::Out);
    }
    if all["success"] == true {
        return Ok(all);
    }
    let words = [&all["message"], &all["detail"]].into_iter().find_map(|v| v.as_str().map(clean).filter(|s| !s.is_empty()));
    Err(Trouble::Refused(words.unwrap_or_else(|| "Steam said no".into())))
}

fn item(value: &Value) -> Option<Item> {
    let words = |name: &str| match &value[name] {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let (id, nonce) = (words("id"), words("nonce"));
    let called = clean(&words("type_name"));
    let title = Some(clean(&words("headline"))).filter(|t| !t.is_empty()).unwrap_or_else(|| called.clone());
    (!id.is_empty() && !nonce.is_empty()).then(|| Item {
        id,
        nonce: Secret::new(nonce),
        kind: Kind::of(value["type"].as_i64().unwrap_or(0)),
        called,
        title,
        lines: value["summary"].as_array().into_iter().flatten().filter_map(Value::as_str).map(clean).filter(|line| !line.is_empty()).collect(),
        warning: Some(clean(&words("warn"))).filter(|warning| !warning.is_empty()),
        picture: Some(words("icon")).filter(|at| picture_at(at).is_some()),
        time: value["creation_time"].as_u64().unwrap_or(0),
    })
}

// ---------------------------------------------------------------- Steam's page about one

/// The text without its tags, on one line, and without the letters that turn others around to look like something else.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    let last = text.rfind('>').unwrap_or(0);
    for (at, c) in text.char_indices() {
        match c {
            // Only what looks like one and ends somewhere, as people have a <3 in their name.
            '<' if !tag && at < last && text[at + 1..].starts_with(|next: char| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?')) => tag = true,
            '>' if tag => {
                tag = false;
                out.push(' ');
            }
            _ if tag => {}
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => {}
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    let out = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#039;", "'"), ("&nbsp;", " "), ("&amp;", "&")].iter().fold(out, |text, (from, to)| text.replace(from, to));
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn after<'a>(text: &'a str, mark: &str) -> Option<&'a str> {
    text.find(mark).map(|at| &text[at + mark.len()..])
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = after(text, start)?;
    rest.find(end).map(|at| &rest[..at])
}

fn is_item_picture(address: &str) -> bool {
    address.contains("/economy/image/") && picture_at(address).is_some()
}

/// Whose profile a link leads to: the long number in it, or the short one Steam keeps beside it. An address someone chose says
/// nothing, and neither do two that differ.
fn number_in(link: &str) -> Option<u64> {
    let whole = |text: &str| text.split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<u64>().ok());
    let long = between(link, "href=\"", "\"").and_then(|at| at.strip_prefix("https://steamcommunity.com/profiles/")).and_then(whole).filter(|id| steam::short(*id).is_some());
    let short = after(link, "data-miniprofile=\"").and_then(whole).and_then(|n| u32::try_from(n).ok()).filter(|n| *n != 0).map(steam::long);
    match (long, short) {
        (Some(long), Some(short)) if long != short => None,
        (long, short) => long.or(short),
    }
}

/// Everything on one side of a trade, and whether that's as much as there is.
fn side(html: &str) -> (Vec<Thing>, bool) {
    let mut all = Vec::new();
    let mut whole = true;
    for part in html.split("data-economy-item=\"").skip(1) {
        let numbers: Option<Vec<u64>> = part.split('"').next().and_then(|which| which.strip_prefix("classinfo/")).map(|which| which.split('/').map_while(|n| n.parse().ok()).collect());
        let which = numbers.filter(|n| n.len() >= 2).map(|n| (n[0], n[1], n.get(2).copied().unwrap_or(0)));
        let picture = between(part, "src=\"", "\"").filter(|at| is_item_picture(at)).unwrap_or("").to_owned();
        whole &= which.is_some();
        all.push(Thing { picture, name: None, which });
    }
    let shown = html.split("class=\"").skip(1).filter(|part| part.split('"').next().is_some_and(|names| names.split_whitespace().any(|name| name == "trade_item"))).count();
    whole &= shown == all.len();
    // A side isn't empty if there's a picture of an item on it.
    whole &= !all.is_empty() || !html.contains("/economy/image/");
    (all, whole)
}

/// What was given and what was got, or the item for sale. The page is made for eyes, so it's read with care: anything that isn't
/// where it always is leaves `whole` false.
pub fn inside(html: &str) -> Inside {
    const GIVE: &str = "tradeoffer_items primary";
    const GET: &str = "tradeoffer_items secondary";
    let mut found = Inside::default();
    if html.contains("tradeoffer_item") {
        found.partner_id = after(html, "trade_partner_headline_sub").and_then(|rest| after(rest, "<a")).and_then(|rest| rest.split('>').next()).and_then(number_in);
        found.partner = after(html, "trade_partner_headline_sub").and_then(|rest| after(rest, "<a")).and_then(|rest| between(rest, ">", "</a>")).map(clean).filter(|name| !name.is_empty());
        if let (Some(give), Some(get)) = (html.find(GIVE), html.find(GET))
            && give < get
            && html.matches(GIVE).count() == 1
            && html.matches(GET).count() == 1
        {
            let ((ours, all_ours), (theirs, all_theirs)) = (side(&html[give..get]), side(&html[get..]));
            // Everything there is has to be on one of the two, and no trade is about nothing.
            found.whole = all_ours && all_theirs && !(ours.is_empty() && theirs.is_empty()) && !html[..give].contains("data-economy-item");
            (found.give, found.get) = (ours, theirs);
            found.face = html[get..].split("src=\"").skip(1).filter_map(|rest| rest.split('"').next()).find(|at| at.contains("avatars.") && picture_at(at).is_some()).map(str::to_owned);
        }
    } else if let Some(picture) = after(html, "confiteminfo_item_icon_img").and_then(|rest| between(rest, "src=\"", "\"")).filter(|at| is_item_picture(at)) {
        let name = after(html, "confiteminfo_item_name").and_then(|rest| between(rest, ">", "<")).map(clean).filter(|name| !name.is_empty());
        let words = |mark: &str| after(html, mark).and_then(|rest| between(rest, ">", "<")).map(clean).filter(|words| !words.is_empty());
        found.about = about_in(html).or_else(|| Some(About { name: name.clone()?, game_name: words("confiteminfo_item_game_name"), kind: words("confiteminfo_item_type"), ..Default::default() }));
        found.sale = Some(Thing { picture: picture.into(), name, which: None });
    }
    found
}

/// What an item is, which Steam's page about a trade leaves out. Asked without saying who's asking.
pub fn about(web: &dyn Web, (game, class, instance): (u64, u64, u64)) -> Option<About> {
    let answer = web.ask(&Ask::get(COMMUNITY, format!("/economy/itemclasshover/{game}/{class}/{instance}?content_only=1&l=english"))).ok().filter(|a| a.status == 200)?;
    let found = about_in(&String::from_utf8_lossy(&answer.body))?;
    Some(About { game: found.game.or(Some(game)), ..found })
}

fn about_in(page: &str) -> Option<About> {
    const LINES: usize = 3;
    let rest = after(page, "BuildHover(")?;
    let all: Value = serde_json::Deserializer::from_str(&rest[rest.find('{')?..]).into_iter().next()?.ok()?;
    let words = |value: &Value| value.as_str().map(clean).filter(|words| !words.is_empty());
    let tag = |category: &str| all["tags"].as_array().into_iter().flatten().find(|tag| tag["category"] == category).and_then(|tag| words(&tag["name"]));
    let colour = all["name_color"].as_str().filter(|text| text.len() == 6).and_then(|text| u32::from_str_radix(text, 16).ok()).map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8]);
    let wear = tag("Exterior");
    let lines = all["descriptions"].as_array().into_iter().flatten().filter_map(|line| line["value"].as_str());
    // One of them may well be several.
    let more = lines.flat_map(|text| ["<br/>", "<br />", "<br>", "</li>", "</p>"].iter().fold(text.to_owned(), |text, end| text.replace(end, "\n")).split('\n').map(clean).collect::<Vec<_>>());
    // Nothing is said by a line that's only a drawing, and the font may not have it.
    let more = more.filter(|line| line.chars().any(char::is_alphanumeric) && !line.starts_with("Exterior:"));
    let game = match &all["appid"] {
        Value::String(text) => text.parse().ok(),
        other => other.as_u64(),
    };
    // Cards and the like belong to Steam, which says what game they're from beside them.
    let from = tag("Game").filter(|_| game == Some(STEAM));
    let class = tag("item_class").filter(|_| game == Some(STEAM));
    // Some games leave the type out and have it here, under any name of their own.
    let called = || all["tags"].as_array().into_iter().flatten().find(|tag| tag["category_name"] == "Type").and_then(|tag| words(&tag["name"]));
    Some(About {
        name: ["market_name", "name"].iter().find_map(|name| words(&all[*name]))?,
        colour,
        game,
        game_name: from,
        kind: class.or_else(|| words(&all["type"])).or_else(called),
        wear,
        more: more.take(LINES).collect(),
    })
}

pub fn picture(web: &dyn Web, address: &str) -> Option<RgbaImage> {
    let (host, path) = picture_at(address)?;
    let answer = web.ask(&Ask::get(host, path)).ok().filter(|a| a.status == 200)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&answer.body[..])).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(1024), Some(1024));
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}
