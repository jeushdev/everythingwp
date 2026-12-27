//! Cookies a site sets while it redirects. Some sites set one and then ask for the same page
//! again, which only ends when the cookie comes back. They live for one visit and go nowhere else.

use super::Response;
use jiff::Timestamp;
use jiff::fmt::strtime;
use url::Url;

const MOST: usize = 50;
const LONGEST: usize = 4096;

struct Cookie {
    name: String,
    value: String,
    /// The host that set it, or the wider name it asked for.
    domain: String,
    /// Names in front of the domain get it too.
    wide: bool,
    path: String,
    https_only: bool,
}

impl Cookie {
    fn fits(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        let path = url.path();
        let inside = path
            .strip_prefix(&self.path)
            .is_some_and(|rest| rest.is_empty() || self.path.ends_with('/') || rest.starts_with('/'));
        (host == self.domain || (self.wide && is_under(host, &self.domain)))
            && inside
            && (!self.https_only || url.scheme() == "https")
    }
}

#[derive(Default)]
pub struct Jar(Vec<Cookie>);

impl Jar {
    /// What to send to this address, if anything.
    pub fn header(&self, url: &Url) -> Option<String> {
        let all: Vec<String> =
            self.0.iter().filter(|c| c.fits(url)).map(|c| format!("{}={}", c.name, c.value)).collect();
        (!all.is_empty()).then(|| all.join("; "))
    }

    /// Keeps the cookies of an answer. True when that changed what will be sent.
    pub fn store(&mut self, r: &Response) -> bool {
        let mut changed = false;
        for line in r.headers.get_all("set-cookie") {
            if let Some((cookie, ended)) = line.to_str().ok().and_then(|l| read(l, &r.url)) {
                changed |= self.put(cookie, ended);
            }
        }
        changed
    }

    fn put(&mut self, new: Cookie, ended: bool) -> bool {
        let same = |c: &Cookie| c.name == new.name && c.domain == new.domain && c.path == new.path;
        match self.0.iter().position(same) {
            Some(i) if ended => drop(self.0.remove(i)),
            Some(i) if self.0[i].value == new.value => return false,
            Some(i) => self.0[i] = new,
            None if ended || self.0.len() >= MOST => return false,
            None => self.0.push(new),
        }
        true
    }
}

fn is_under(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|front| front.ends_with('.'))
}

/// Reads one Set-Cookie line. The second part is true when the site is deleting the cookie.
fn read(line: &str, from: &Url) -> Option<(Cookie, bool)> {
    let host = from.host_str()?;
    let mut parts = line.split(';').map(str::trim);
    let (name, value) = parts.next()?.split_once('=')?;
    if name.is_empty() || line.len() > LONGEST {
        return None;
    }
    let folder = from.path().rsplit_once('/').map_or("", |(front, _)| front);
    let mut cookie = Cookie {
        name: name.trim().into(),
        value: value.trim().into(),
        domain: host.into(),
        wide: false,
        path: if folder.is_empty() { "/".into() } else { folder.into() },
        https_only: false,
    };
    let (mut by_age, mut by_date) = (None, false);
    for part in parts {
        let (key, value) = part.split_once('=').map_or((part, ""), |(k, v)| (k.trim(), v.trim()));
        match key.to_ascii_lowercase().as_str() {
            "domain" if !value.is_empty() => {
                let domain = value.trim_start_matches('.').to_ascii_lowercase();
                // A site may widen a cookie to its own main name, never to a shared one such as co.uk.
                // A numeric address has no names in front of it.
                let named = from.domain().is_some();
                if domain != host && !(named && is_under(host, &domain) && psl::domain_str(&domain).is_some()) {
                    return None;
                }
                cookie.wide = named;
                cookie.domain = domain;
            }
            "path" if value.starts_with('/') => cookie.path = value.into(),
            "secure" => cookie.https_only = true,
            "max-age" => by_age = value.parse::<i64>().ok().map(|s| s <= 0),
            "expires" => by_date = is_past(value),
            _ => {}
        }
    }
    Some((cookie, by_age.unwrap_or(by_date)))
}

fn is_past(date: &str) -> bool {
    // "Thu, 01 Jan 1970 00:00:01 GMT", which older programs write with dashes.
    let date = date.replace('-', " ");
    let day = date.split_once(", ").map_or(date.as_str(), |(_, d)| d);
    strtime::parse("%d %b %Y %H:%M:%S GMT", day)
        .and_then(|t| t.to_datetime())
        .and_then(|d| d.to_zoned_datetime(jiff::tz::TimeZone::UTC))
        .is_ok_and(|z| z.timestamp() < Timestamp::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jar(from: &str, lines: &[&str]) -> Jar {
        let mut jar = Jar::default();
        for line in lines {
            if let Some((c, ended)) = read(line, &Url::parse(from).unwrap()) {
                jar.put(c, ended);
            }
        }
        jar
    }
    fn sent(jar: &Jar, to: &str) -> String {
        jar.header(&Url::parse(to).unwrap()).unwrap_or_default()
    }

    #[test]
    fn a_cookie_goes_back_to_its_own_site_only() {
        let j = jar("https://shop.x.test/en/start", &["a=1", "b=2; Path=/", "c=3; Domain=.x.test; Path=/"]);
        assert_eq!(sent(&j, "https://shop.x.test/en/page"), "a=1; b=2; c=3");
        assert_eq!(sent(&j, "https://shop.x.test/english"), "b=2; c=3");
        assert_eq!(sent(&j, "https://www.x.test/"), "c=3");
        assert_eq!(sent(&j, "https://notx.test/"), "");
        assert_eq!(sent(&j, "https://other.test/"), "");
    }

    #[test]
    fn a_cookie_cant_be_set_for_somebody_else() {
        let lines = ["a=1; Domain=other.test", "b=1; Domain=co.uk", "c=1; Domain=y.x.co.uk"];
        assert!(jar("https://x.co.uk/", &lines).0.is_empty());
        assert!(jar("http://10.0.0.1/", &["a=1; Domain=0.0.1"]).0.is_empty());
    }

    #[test]
    fn a_secure_cookie_stays_on_https() {
        let j = jar("https://x.test/", &["a=1; Secure"]);
        assert_eq!((sent(&j, "https://x.test/").as_str(), sent(&j, "http://x.test/").as_str()), ("a=1", ""));
    }

    #[test]
    fn a_deleted_cookie_is_gone() {
        for end in ["Max-Age=0", "Expires=Thu, 01 Jan 1970 00:00:01 GMT", "expires=Thu, 01-Jan-1970 00:00:01 GMT"] {
            let j = jar("https://x.test/", &["a=1", &format!("a=deleted; {end}")]);
            assert_eq!(sent(&j, "https://x.test/"), "", "{end}");
        }
        let kept =
            ["a=1; Expires=Fri, 01 Jan 2100 00:00:01 GMT", "b=1; Max-Age=60; Expires=Thu, 01 Jan 1970 00:00:01 GMT"];
        assert_eq!(sent(&jar("https://x.test/", &kept), "https://x.test/"), "a=1; b=1");
    }

    #[test]
    fn only_a_change_is_worth_asking_again_for() {
        let mut jar = Jar::default();
        let mut changes = |lines: &[&'static str]| {
            let mut r = Response::empty("https://x.test/");
            for line in lines {
                r.headers.append("set-cookie", hyper::header::HeaderValue::from_static(line));
            }
            jar.store(&r)
        };
        assert!(!changes(&[]) && !changes(&["a=1; Max-Age=0"]));
        assert!(changes(&["a=1"]) && !changes(&["a=1"]) && changes(&["a=2"]));
        assert!(changes(&["a=2", "b=1"]) && changes(&["b=2", "a=2"]), "one change is enough");
        assert!(changes(&["a=2; Max-Age=0"]) && !changes(&["a=2; Max-Age=0"]));
    }

    #[test]
    fn an_odd_path_or_domain_is_passed_over() {
        let j = jar("https://x.test/shop/", &["a=1; Path=shop", "b=1; Domain="]);
        assert_eq!((sent(&j, "https://x.test/shop/").as_str(), sent(&j, "https://x.test/").as_str()), ("a=1; b=1", ""));
    }

    #[test]
    fn a_site_cant_fill_the_memory() {
        let many: Vec<String> = (0..500).map(|i| format!("c{i}=1")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(jar("https://x.test/", &many).0.len(), MOST);
        assert!(jar("https://x.test/", &[&format!("a={}", "x".repeat(LONGEST))]).0.is_empty());
    }
}
