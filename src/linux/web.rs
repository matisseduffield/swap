//! Asking something over the internet. Everything that's let go of is wiped, see `careful::Wiping`.

use super::*;
use std::io::Read;
use ureq::http::{HeaderValue, Request};

pub struct Session(ureq::Agent);

impl Session {
    pub fn new() -> Result<Self, Silence> {
        let seconds = |n| Some(Duration::from_secs(n));
        Ok(Self(ureq::Agent::config_builder()
            // Who's asking mustn't be passed on to wherever an answer points, nor kept.
            .max_redirects(0)
            .http_status_as_error(false)
            // What Steam's own phone app says it is. Its confirmations turn away anything they don't know.
            .user_agent("okhttp/4.9.2")
            .timeout_resolve(seconds(10))
            .timeout_connect(seconds(10))
            .timeout_send_body(seconds(15))
            .timeout_recv_response(seconds(20))
            .timeout_recv_body(seconds(60))
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build().into()))
    }

    pub fn ask(&self, ask: &Ask, port: u16, secure: bool) -> Result<Answer, Silence> {
        let mut address = Zeroizing::new(String::with_capacity(ask.host.len() + ask.path.len() + 16));
        for part in [if secure { "https://" } else { "http://" }, &ask.host, &if port == 443 { String::new() } else { format!(":{port}") }, &ask.path] {
            address.push_str(part);
        }
        let mut request = Request::builder().method(if ask.form.is_some() { "POST" } else { "GET" }).uri(address.as_str()).header("Accept-Language", "en-US,en;q=0.9");
        if let Some(cookie) = &ask.cookie {
            // Nothing in it may start another line.
            let mut cookie = HeaderValue::from_str(cookie.show()).map_err(|_| Silence)?;
            cookie.set_sensitive(true);
            request = request.header("Cookie", cookie);
        }
        let answer = match &ask.form {
            Some(form) => self.0.run(request.header("Content-Type", "application/x-www-form-urlencoded").body(form.as_bytes()).map_err(|_| Silence)?),
            None => self.0.run(request.body(()).map_err(|_| Silence)?),
        };
        let mut answer = answer.map_err(|_| Silence)?;
        let words = |name: &str| answer.headers().get(name).and_then(|value| value.to_str().ok()).map(|text| text.trim().to_owned());
        let number = |name: &str| words(name).and_then(|text| text.parse::<i64>().ok());
        let (status, result) = (answer.status().as_u16(), number("x-eresult").map(|n| n as i32));
        let (wait, at) = (number("retry-after").and_then(|n| u64::try_from(n).ok()), words("date").and_then(|text| seconds(&text)));
        // Whatever has a key in it fits in here without growing.
        let mut body = Zeroizing::new(Vec::with_capacity(16 * 1024));
        answer.body_mut().as_reader().take(MOST as u64 + 1).read_to_end(&mut body).map_err(|_| Silence)?;
        if body.len() > MOST { Err(Silence) } else { Ok(Answer { status, result, wait, at, body }) }
    }
}

/// "Wed, 30 Dec 2026 07:15:00 GMT" in seconds since 1970.
fn seconds(date: &str) -> Option<u64> {
    let parts: Vec<&str> = date.split([' ', ':']).collect();
    let [_, day, month, year, hour, minute, second, "GMT"] = parts[..] else { return None };
    let month = 1 + ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|name| *name == month)? as u64;
    let number = |text: &str| text.parse::<u64>().ok();
    let (year, day) = (number(year).filter(|year| (1970..10_000).contains(year))?, number(day).filter(|day| (1..=31).contains(day))?);
    // Counted in years that begin in March, so that a day too many is at their end.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 719_469;
    Some(days * 86_400 + number(hour)? * 3600 + number(minute)? * 60 + number(second)?)
}

#[test]
fn a_date_is_read_right() {
    for (text, at) in [("Wed, 30 Dec 2026 07:15:00 GMT", 1_798_614_900), ("Thu, 01 Jan 1970 00:00:09 GMT", 9), ("Thu, 29 Feb 2024 23:59:59 GMT", 1_709_251_199), ("Fri, 01 Mar 2024 00:00:00 GMT", 1_709_251_200)] {
        assert_eq!(seconds(text), Some(at), "{text}");
    }
    assert!(["", "yesterday", "Wed, 30 Dec 2026 07:15:00", "Wed, 30 Dez 2026 07:15:00 GMT", "Wed, 99 Dec 2026 07:15:00 GMT"].iter().all(|text| seconds(text).is_none()));
}
