//! Confirmations against a made-up Steam.

use serde_json::json;
use swap::{
    bring,
    confirm::{Desk, Item, Kind, Thing, about, clean, device, inside, picture, sign},
    pretend::{Pretend, Upset, page, sale_page, status, trade_page},
    session::Trouble,
    vault::{Account, Contents, Secret},
    web::{Answer, Silence, base64, is_steams, picture_at},
};

const SECRET: &str = "cnOgv/KdpLoP6Nbh0GMkXkPXALQ=";
const IDENTITY: &str = "CwsLCwsLCwsLCwsLCwsLCwsLCws=";
const STEAM: u64 = 76_561_198_000_000_123;
const NOW: u64 = 1_798_300_000;
const ART: &str = "https://community.fastly.steamstatic.com/economy/image/";

fn account() -> Account {
    Account {
        id: "one".into(),
        login: "northwind_demo".into(),
        password: Secret::new("made up ✓ & odd"),
        secret: Secret::new(SECRET),
        identity: Secret::new(IDENTITY),
        ..Default::default()
    }
}

fn waiting(id: &str, kind: i64, title: &str, time: u64) -> serde_json::Value {
    json!({ "id": id, "nonce": format!("n{id}"), "type": kind, "type_name": "Made up", "headline": title, "summary": ["A line"], "creation_time": time, "icon": null, "multi": false, "warn": null })
}

fn steam() -> Pretend {
    let steam = Pretend::new(account(), STEAM, NOW);
    steam.put(waiting("1", 2, "Mossbear", NOW - 50), &trade_page("Mossbear", "https://avatars.fastly.steamstatic.com/a.jpg", &[(730, 11, &format!("{ART}A/96fx96f")), (730, 12, &format!("{ART}B/96fx96f"))], &[(440, 13, &format!("{ART}C/96fx96f"))]));
    steam.put(waiting("2", 3, "Harbour crate", NOW - 40), &sale_page("Harbour crate", &format!("{ART}D/96fx96f")));
    steam.put(waiting("3", 9, "API key", NOW - 30), "<p>Words</p>");
    steam
}

fn pick(all: &[Item], id: &str) -> Item {
    all.iter().find(|item| item.id == id).unwrap().clone()
}

fn count(log: &[String], what: &str) -> usize {
    log.iter().filter(|path| path.contains(what)).count()
}

fn instead(at: &'static str, done: bool, instead: Result<Answer, Silence>) -> Upset {
    Upset { at, done, instead }
}

#[test]
fn a_wrong_clock_is_said_to_be_one() {
    let says = |ahead: i64, account: Account| {
        let mut steam = Pretend::new(account.clone(), STEAM, NOW);
        steam.ahead = ahead;
        Desk::new(&steam, account, None).list()
    };
    let clock = |words: &str| Err(Trouble::Refused(format!("This PC’s clock is {words}")));
    for (ahead, words) in [(180, "3 min fast"), (-61, "1 min slow"), (3600, "60 min fast"), (-7200, "2 hours slow"), (400 * 86_400, "400 days fast")] {
        assert_eq!(says(ahead, account()), clock(words), "{ahead}");
    }
    // What has nothing to do with it stays what it is, and a clock that's a little off isn't blamed.
    assert_eq!(says(600, Account { password: Secret::default(), ..account() }), Err(Trouble::NoPassword));
    let mut steam = steam();
    // Still in the same half minute, as this Steam only takes the code of right now.
    steam.ahead = 15;
    let wrong = Account { identity: Secret::new(SECRET), ..account() };
    assert_eq!(Desk::new(&steam, wrong, None).list(), Err(Trouble::Refused("Invalid authenticator".into())));
    assert!(steam.answered().is_empty());
}

#[test]
fn signatures_are_as_the_standard_has_them() {
    // RFC 2202, the first case: twenty times 0b, and "Hi There" as the time.
    assert_eq!(*sign(&Secret::new(IDENTITY), u64::from_be_bytes(*b"Hi There"), "").unwrap(), "thcxhlUFcmTii8C2+zeMjvFGvgA=");
    assert!(sign(&Secret::new("not a key"), 1, "conf").is_none());
    assert_eq!([&b""[..], b"f", b"fo", b"foo", b"foob"].map(|b| base64(b).to_string()), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
}

#[test]
fn it_signs_in_and_lists_what_waits() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    let all = desk.list().unwrap();
    assert_eq!(all.iter().map(|i| (i.id.as_str(), i.kind)).collect::<Vec<_>>(), [("3", Kind::ApiKey), ("2", Kind::Sale), ("1", Kind::Trade)]);
    assert_eq!((all[2].title.as_str(), &all[2].lines[..]), ("Mossbear", &["A line".to_owned()][..]));
    assert_eq!(desk.session().unwrap().steam, STEAM);
    // It doesn't sign in again for the next thing, nor when it's opened again.
    steam.log();
    desk.list().unwrap();
    let kept = desk.session().cloned();
    Desk::new(&steam, account(), kept).list().unwrap();
    assert_eq!(steam.log(), ["/mobileconf/getlist"; 2]);
}

#[test]
fn what_was_kept_spares_the_password() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    desk.list().unwrap();
    let kept = desk.session().unwrap().long.clone();
    steam.log();
    let later = Account { session: kept, steam: Some(STEAM), password: Secret::default(), ..account() };
    Desk::new(&steam, later, None).list().unwrap();
    let log = steam.log();
    assert_eq!((count(&log, "GenerateAccessToken"), count(&log, "BeginAuth")), (1, 0));
}

#[test]
fn a_forgotten_session_is_made_again() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    desk.list().unwrap();
    steam.forget(false);
    desk.list().unwrap();
    steam.forget(true);
    // The code it used the first time doesn't count twice, so it waits for the next one.
    desk.list().unwrap();
    let log = steam.log();
    assert_eq!((count(&log, "BeginAuth"), count(&log, "SteamGuardCode")), (2, 3));
}

#[test]
fn a_day_later_it_asks_for_another_day_first() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    desk.list().unwrap();
    steam.log();
    steam.later(86_400);
    desk.list().unwrap();
    assert_eq!(steam.log(), ["/IAuthenticationService/GenerateAccessTokenForApp/v1/", "/mobileconf/getlist"]);
}

#[test]
fn being_offline_is_no_reason_to_use_the_password() {
    let steam = steam();
    let kept = Account { session: Secret::new("made-up"), steam: Some(STEAM), ..account() };
    for (answer, trouble) in [(Err(Silence), Trouble::Offline), (Ok(Answer { wait: Some(90), ..status(429) }), Trouble::Wait(Some(90))), (Ok(status(503)), Trouble::Refused("Steam isn’t answering right now".into()))] {
        steam.upset(instead("GenerateAccessToken", false, answer));
        assert_eq!(Desk::new(&steam, kept.clone(), None).list().unwrap_err(), trouble);
        assert_eq!(count(&steam.log(), "BeginAuth"), 0);
    }
}

#[test]
fn a_session_that_ran_out_is_made_again_with_the_password() {
    // Not the right one, not signed in, taken back, and too old.
    for result in [5, 15, 21, 26, 27] {
        let steam = steam();
        let kept = Account { session: Secret::new("made-up"), steam: Some(STEAM), ..account() };
        steam.upset(instead("GenerateAccessToken", false, Ok(Answer { result: Some(result), ..page("{\"response\":{}}") })));
        assert_eq!(Desk::new(&steam, kept, None).list().map(|all| all.len()), Ok(3), "{result}");
    }
}

#[test]
fn it_says_what_is_wrong_with_the_account() {
    let steam = steam();
    let list = |account: Account| Desk::new(&steam, account, None).list().unwrap_err();
    assert_eq!(list(Account { identity: Secret::default(), ..account() }), Trouble::NoKey);
    assert!(steam.log().is_empty());
    assert_eq!(list(Account { password: Secret::default(), ..account() }), Trouble::NoPassword);
    assert_eq!(list(Account { password: Secret::new("another"), ..account() }), Trouble::WrongPassword);
    assert_eq!(list(Account { secret: Secret::default(), ..account() }), Trouble::NoKey);
    assert_eq!(list(Account { secret: Secret::new(IDENTITY), ..account() }), Trouble::WrongCode);
    assert_eq!(list(Account { identity: Secret::new(SECRET), ..account() }), Trouble::Refused("Invalid authenticator".into()));
    for (wants, trouble) in [(vec![2], Trouble::Email), (vec![4], Trouble::Phone)] {
        let mut steam = self::steam();
        steam.wants = wants;
        assert_eq!(Desk::new(&steam, account(), None).list().unwrap_err(), trouble);
    }
}

#[test]
fn only_what_was_pressed_is_answered() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    let all = desk.list().unwrap();
    let left = desk.answer(&[pick(&all, "2")], true).unwrap();
    assert_eq!(left.len(), 2);
    let left = desk.answer(&[pick(&all, "1"), pick(&all, "3")], false).unwrap();
    assert!(left.is_empty());
    assert_eq!(steam.answered(), [("2".to_owned(), true), ("1".to_owned(), false), ("3".to_owned(), false)]);
    // One that's gone is refused, and nothing else is touched.
    assert_eq!(desk.answer(&[pick(&all, "2")], true).unwrap_err(), Trouble::Refused("Not found".into()));
    desk.answer(&[], true).unwrap();
    assert_eq!(steam.answered().len(), 3);
}

#[test]
fn an_answer_is_never_sent_twice_when_nobody_knows() {
    for (done, answer) in [(true, Err(Silence)), (false, Err(Silence)), (true, Ok(status(502))), (true, Ok(page("<html>")))] {
        let steam = steam();
        let mut desk = Desk::new(&steam, account(), None);
        let all = desk.list().unwrap();
        steam.log();
        steam.upset(instead("multiajaxop", done, answer));
        assert_eq!(desk.answer(&[pick(&all, "1")], true).unwrap_err(), Trouble::Unsure);
        assert_eq!(count(&steam.log(), "multiajaxop"), 1);
        assert_eq!(steam.answered().len(), usize::from(done));
    }
}

#[test]
fn one_that_was_turned_away_at_the_door_is_sent_again() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    let all = desk.list().unwrap();
    steam.forget(false);
    desk.answer(&[pick(&all, "1")], true).unwrap();
    assert_eq!(steam.answered(), [("1".to_owned(), true)]);
}

#[test]
fn a_yes_that_did_nothing_is_noticed() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    let all = desk.list().unwrap();
    steam.upset(instead("multiajaxop", false, Ok(page("{\"success\":true}"))));
    assert_eq!(desk.answer(&[pick(&all, "1")], true).unwrap_err(), Trouble::NotTaken);
}

#[test]
fn both_sides_of_a_trade_are_told_apart() {
    let steam = steam();
    let mut desk = Desk::new(&steam, account(), None);
    let all = desk.list().unwrap();
    let trade = desk.inside(&pick(&all, "1")).unwrap();
    assert_eq!((trade.partner.as_deref(), trade.whole), (Some("Mossbear"), true));
    assert_eq!(trade.give.iter().chain(&trade.get).map(|t| t.which.unwrap()).collect::<Vec<_>>(), [(730, 11, 0), (730, 12, 0), (440, 13, 0)]);
    assert_eq!(trade.give.len(), 2);
    assert_eq!(trade.face.as_deref(), Some("https://avatars.fastly.steamstatic.com/a.jpg"));
    let sale = desk.inside(&pick(&all, "2")).unwrap();
    assert_eq!(sale.sale, Some(Thing { picture: format!("{ART}D/96fx96f"), name: Some("Harbour crate".into()), which: None }));
    assert_eq!(desk.inside(&pick(&all, "3")).unwrap(), Default::default());
}

#[test]
fn a_trade_that_cannot_be_read_is_never_called_empty() {
    let face = "https://avatars.fastly.steamstatic.com/a.jpg";
    let art = format!("{ART}A/96fx96f");
    let good = trade_page("Mossbear", face, &[(730, 11, &art)], &[]);
    let read = inside(&good);
    assert!(read.whole && read.get.is_empty() && read.give.len() == 1);
    let odd = [
        good.replace("tradeoffer_items secondary", "tradeoffer_items other"),
        good.replace("tradeoffer_items primary", "tradeoffer_items other"),
        // An item of a kind that isn't known, with and without its numbers.
        good.replace("classinfo/", "currencyinfo/"),
        good.replace(" data-economy-item=\"classinfo/730/11/0\"", ""),
        // One that's on neither side.
        format!("<div class=\"trade_item\" data-economy-item=\"classinfo/1/2/3\"></div>{good}"),
        // Nothing on either side, which no trade has.
        good.replace("trade_item ", "item ").replace("data-economy-item", "data-item"),
        trade_page("Mossbear", face, &[], &[]),
        // What's given is written another way, and what's got isn't.
        trade_page("Mossbear", face, &[(730, 11, &art)], &[(730, 12, &art)]).replacen("trade_item ", "item ", 1).replacen("data-economy-item", "data-item", 1),
        // A partner whose name tries to be part of the page.
        good.replace("Mossbear", "tradeoffer_items secondary"),
    ];
    for page in odd {
        assert!(!inside(&page).whole, "{page}");
    }
}

#[test]
fn names_and_pictures_only_come_from_steam() {
    let steam = steam();
    steam.call_it("730/11/0", "Red cap");
    assert_eq!(about(&steam, (730, 11, 0)).map(|about| about.name).as_deref(), Some("Red cap"));
    assert_eq!(about(&steam, (730, 12, 0)), None);
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(3, 2, image::Rgba([9, 8, 7, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let at = format!("{ART}A/96fx96f");
    steam.show(&at, png);
    assert_eq!(picture(&steam, &at).unwrap().dimensions(), (3, 2));
    steam.log();
    for bad in ["http://community.fastly.steamstatic.com/a", "https://steamstatic.com.example.com/a", "https://examplesteamstatic.com/a", "https://a@b.steamstatic.com/a", "https://x.steamstatic.com/a b", "https://x.steamstatic.com:81/a", "https://x.steamstatic.com"] {
        assert!(picture_at(bad).is_none() && picture(&steam, bad).is_none(), "{bad}");
    }
    assert!(steam.log().is_empty());
    assert!(is_steams("steamcommunity.com") && !is_steams("steamcommunity.com.example.com") && !is_steams("example.com") && !is_steams(""));
}

#[test]
fn what_an_item_is() {
    let steam = steam();
    steam.describe(
        "730/11/0",
        json!({ "appid": "730", "name": "Red cap", "market_name": "Red cap (Worn)", "name_color": "FF8000", "type": "Rare Hat",
            "descriptions": [{ "value": "Exterior: Worn" }, { "value": " " }, { "value": "<i>Warm</i> &amp; red" }], "tags": [{ "category": "Exterior", "name": "Worn" }, { "category": "Type", "name": "Hat" }] }),
    );
    let known = about(&steam, (730, 11, 0)).unwrap();
    assert_eq!((known.name.as_str(), known.game, known.colour), ("Red cap (Worn)", Some(730), Some([255, 128, 0])));
    assert_eq!((known.kind.as_deref(), known.wear.as_deref(), known.more), (Some("Rare Hat"), Some("Worn"), vec!["Warm & red".to_owned()]));
    // Nothing it doesn't say is made up.
    steam.describe("440/1/0", json!({ "name": "Key", "name_color": "", "descriptions": [{ "value": "" }] }));
    let known = about(&steam, (440, 1, 0)).unwrap();
    assert!(known.name == "Key" && known.game == Some(440) && known.colour.is_none() && known.kind.is_none() && known.more.is_empty());
    for odd in [json!({}), json!([]), json!("x"), json!({ "name": 3 })] {
        steam.describe("730/12/0", odd);
        assert!(about(&steam, (730, 12, 0)).is_none());
    }
    // For a sale it's on the page itself, or at least its name is.
    let sale = sale_page("Harbour crate", &format!("{ART}D/96fx96f"));
    assert_eq!(inside(&sale).about.unwrap().name, "Harbour crate");
    let sale = sale + &swap::pretend::hover(&json!({ "appid": 730, "name": "Harbour crate", "type": "Crate" }));
    assert_eq!(inside(&sale).about.unwrap().kind.as_deref(), Some("Crate"));
}

#[test]
fn whose_trade_it_is_goes_by_the_number_and_never_the_name() {
    let page = |link: &str| trade_page("Mossbear", "", &[], &[]).replace("href=\"https://steamcommunity.com/profiles/1\"", link);
    let id = 76_561_197_960_265_728 + 77;
    let long = format!("href=\"https://steamcommunity.com/profiles/{id}\"");
    let trade = |link: &str| inside(&(page(link) + "<div class=\"tradeoffer_item_list\">")).partner_id;
    assert_eq!(trade(&long), Some(id));
    assert_eq!(trade("class=\"x\" href=\"https://steamcommunity.com/id/mossbear\" data-miniprofile=\"77\""), Some(id));
    assert_eq!(trade(&format!("{long} data-miniprofile=\"77\"")), Some(id));
    for odd in [
        format!("{long} data-miniprofile=\"78\""),
        format!("href=\"https://steamcommunity.com/id/{id}\""),
        format!("href=\"https://example.com/profiles/{id}\""),
        format!("href=\"https://steamcommunity.com/profiles/1\" title=\"{id}\""),
        "href=\"https://steamcommunity.com/id/x\" data-miniprofile=\"0\"".into(),
        "href=\"https://steamcommunity.com/id/x\" data-miniprofile=\"99999999999\"".into(),
        String::new(),
    ] {
        assert_eq!(trade(&odd), None, "{odd}");
    }
    // Nor does a name that looks like one.
    let named = trade_page(&format!("&lt;a data-miniprofile=\"77\" {long}&gt;"), "", &[], &[]);
    assert_eq!(inside(&named).partner_id, None);
}

#[test]
fn cards_and_things_of_small_games_say_what_they_are() {
    let steam = steam();
    let tag = |category: &str, called: &str, name: &str| json!({ "category": category, "category_name": called, "name": name });
    steam.describe(
        "753/1/0",
        json!({ "appid": "753", "name": "Keeper (Trading Card)", "market_name": "Keeper (Trading Card)", "type": "Harbour Lights Trading Card", "descriptions": [{ "value": "" }],
            "tags": [tag("droprate", "Rarity", "Common"), tag("Game", "Game", "Harbour Lights"), tag("item_class", "Item Type", "Trading Card")] }),
    );
    let card = about(&steam, (753, 1, 0)).unwrap();
    assert_eq!((card.short(), card.game_name.as_deref(), card.kind.as_deref()), ("Keeper", Some("Harbour Lights"), Some("Trading Card")));
    let more = "<ul class=\"bb_ul\"><li><span style=\"color: #01cdfe\">Tastes of summer</span><br> <br> </li><li>\u{1F5FF}<br></li><li>Does not drop anymore. <br> </li></ul>";
    steam.describe("9/1/0", json!({ "appid": "9", "name": "Moonfruit", "type": "", "descriptions": [{ "type": "html", "value": more }], "tags": [tag("rarity", "Type", "Fruit"), tag("type", "Rarity", "Rare")] }));
    let fruit = about(&steam, (9, 1, 0)).unwrap();
    assert_eq!((fruit.short(), fruit.game_name.as_deref(), fruit.kind.as_deref()), ("Moonfruit", None, Some("Fruit")));
    assert_eq!(fruit.more, ["Tastes of summer", "Does not drop anymore."]);
    // Only what's said beside it is left out.
    let named = |name: &str, wear: Option<&str>| swap::confirm::About { name: name.into(), wear: wear.map(Into::into), kind: Some("Hat".into()), ..Default::default() }.short().to_owned();
    assert_eq!(named("Red cap (Worn)", Some("Worn")), "Red cap");
    assert_eq!(named("Red cap (Holo)", Some("Worn")), "Red cap (Holo)");
    assert_eq!(named(" (Hat)", None), " (Hat)");
}

#[test]
fn words_from_others_are_shown_plainly() {
    assert_eq!(clean(" <b>Pedro</b> &amp;\u{202e} Co\n&lt;3 "), "Pedro & Co <3");
    assert_eq!(clean("&amp;lt;"), "&lt;");
    assert_eq!(clean("<3 Pedro < Co <br/>x<!-- y -->"), "<3 Pedro < Co x");
    assert_eq!(clean("Pedro<Co for a cap"), "Pedro<Co for a cap");
}

#[test]
fn the_phone_is_always_the_same_one() {
    let made = device(&account(), STEAM);
    assert_eq!(made, device(&account(), STEAM));
    assert_eq!(made.strip_prefix("android:").unwrap().split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
    assert_eq!(device(&Account { device: "android:own".into(), ..account() }, STEAM), "android:own");
}

#[test]
fn accounts_bring_what_confirmations_need() {
    let file = json!({ "shared_secret": SECRET, "identity_secret": IDENTITY, "device_id": "android:own", "revocation_code": "R00000", "account_name": "northwind_demo" }).to_string();
    let found = bring::guard_file(&file).unwrap();
    assert_eq!((found.identity.show(), found.device.as_str(), found.recovery.show()), (IDENTITY, "android:own", "R00000"));
    let all = vec![found, Account { login: "kestrel_demo".into(), ..Default::default() }];
    // One that was brought before this gets what it lacked, and keeps the rest.
    let mut contents = Contents { accounts: vec![Account { identity: Secret::default(), ..account() }], saved: 0 };
    assert_eq!(bring::merge(&mut contents, all), (1, 1));
    let there = &contents.accounts[0];
    assert_eq!((there.identity.show(), there.device.as_str(), there.password.show()), (IDENTITY, "android:own", "made up ✓ & odd"));
}

#[test]
fn a_store_from_before_this_still_opens() {
    let old: Account = serde_json::from_str("{\"id\":\"a\",\"login\":\"b\",\"secret\":\"c\"}").unwrap();
    assert!(old.identity.is_empty() && old.session.is_empty() && old.device.is_empty());
    assert!(!format!("{:?}", account()).contains(IDENTITY));
}

/// Asks the real Steam for two public things, with no account: `cargo test --test confirm -- --ignored`.
#[test]
#[ignore = "reaches the internet"]
fn the_real_site_still_answers_the_same_way() {
    use swap::web::{API, Ask, Net, Web};
    let net = Net::default();
    let key = net.ask(&Ask::get(API, "/ISteamWebAPIUtil/GetServerInfo/v1/")).unwrap();
    assert_eq!(key.status, 200);
    let time: serde_json::Value = serde_json::from_slice(&key.body).unwrap();
    assert!(time["servertime"].as_u64().unwrap().abs_diff(net.clock()) < 60);
    let known = about(&net, (730, 310776840, 302028390)).unwrap();
    assert!(known.name.contains(" | ") && known.wear.is_some() && known.kind.is_some() && known.colour.is_some() && known.game == Some(730) && !known.more.is_empty(), "{known:?}");
    // Nobody's signed in, and that's what it has to say.
    let turned = net.ask(&Ask::get(swap::web::COMMUNITY, "/mobileconf/getlist?m=react&tag=conf")).unwrap();
    println!("{} {}", turned.status, String::from_utf8_lossy(&turned.body[..turned.body.len().min(200)]));
    assert!(picture(&net, "https://avatars.fastly.steamstatic.com/fef49e7fa7e1997310d705b2a6158ff8dc1cdfeb.jpg").is_some());
    // Greeting Steam once is quicker than each time.
    let time = |all: &dyn Fn()| { let from = std::time::Instant::now(); all(); from.elapsed() };
    let face = "https://avatars.fastly.steamstatic.com/fef49e7fa7e1997310d705b2a6158ff8dc1cdfeb.jpg";
    let each = time(&|| (0..12).for_each(|_| assert!(picture(&Net::default(), face).is_some())));
    let once = time(&|| (0..12).for_each(|_| assert!(picture(&net, face).is_some())));
    println!("twelve pictures: {each:?} with a line each, {once:?} over one");
    assert!(once < each);
}
