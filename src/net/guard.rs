//! Which addresses the program may open. A hostile page must not be able to point it at
//! machines inside a home or office network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

/// True for addresses on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => public_v4(ip),
        IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !matches!(
        (a, b, c),
        (0 | 10 | 127, _, _)
            | (100, 64..=127, _)
            | (169, 254, _)
            | (172, 16..=31, _)
            | (192, 0, 0 | 2)
            | (192, 88, 99)
            | (192, 168, _)
            | (198, 18 | 19, _)
            | (198, 51, 100)
            | (203, 0, 113)
            | (224.., _, _)
    )
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let tail = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
    match s {
        // An old-style address inside a new-style one: judge the inner one.
        [0, 0, 0, 0, 0, 0xffff, hi, lo] => public_v4(tail(hi, lo)),
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => public_v4(tail(hi, lo)),
        [0x2002, hi, lo, ..] => public_v4(tail(hi, lo)),
        // Special ranges inside the public block: tunnels, documentation, testing.
        [0x2001, 0..=0x01ff, ..] | [0x2001, 0x0db8, ..] | [0x3fff, 0..=0x0fff, ..] => false,
        _ => (0x2000..=0x3fff).contains(&s[0]),
    }
}

/// Link-local addresses include the cloud "metadata" address. They stay closed even when
/// someone names one.
fn never(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast(),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(v4) => never(IpAddr::V4(v4)),
            None => ip.is_unspecified() || ip.is_multicast() || (ip.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// The private addresses a person named themselves: exactly that host and port.
#[derive(Clone, Debug, Default)]
pub struct Named(Vec<(String, u16)>);

impl Named {
    pub fn add(&mut self, url: &Url) {
        if let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) {
            self.0.push((host.to_ascii_lowercase(), port));
        }
    }

    pub fn allows(&self, host: &str, port: u16, ip: IpAddr) -> bool {
        is_public(ip) || (!never(ip) && self.0.iter().any(|(h, p)| h == &host.to_ascii_lowercase() && *p == port))
    }
}

/// Refuses anything that isn't a plain web address. Runs before every request.
pub fn check_url(url: &Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https addresses can be opened.".into());
    }
    match url.host() {
        None => Err("The address has no website name.".into()),
        Some(Host::Domain("")) => Err("The address has no website name.".into()),
        _ => Ok(()),
    }
}

/// Reads an address the way people type it. Adds https:// when nothing was given.
/// The second value is true when we added it, so a plain http site can still be tried.
pub fn parse_typed(typed: &str) -> Result<(Url, bool), String> {
    let typed = typed.trim();
    let shown = crate::text::clean(typed, 80);
    let bad = || format!("“{shown}” isn't a website address. Try something like example.com.");
    if typed.is_empty() {
        return Err("No website address was given. Try something like example.com.".into());
    }
    let has_scheme = typed.contains("://");
    let first = typed.split(['/', '?', '#']).next().unwrap_or("");
    if !has_scheme {
        if let Some((before, after)) = first.split_once(':') {
            // "example.com:8080" is a port. "javascript:..." isn't an address.
            if after.is_empty() || !after.chars().all(|c| c.is_ascii_digit()) || before.is_empty() {
                if !first.starts_with('[') {
                    return Err(bad());
                }
            }
        }
    }
    let mut url =
        Url::parse(&if has_scheme { typed.to_string() } else { format!("https://{typed}") }).map_err(|_| bad())?;
    check_url(&url)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Leave the username and password out of the address.".into());
    }
    let host = url.host_str().unwrap_or_default();
    if matches!(url.host(), Some(Host::Domain(_))) && !host.contains('.') && host != "localhost" {
        return Err(bad());
    }
    url.set_fragment(None);
    Ok((url, !has_scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_addresses_are_refused_in_every_form() {
        for s in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "198.18.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
            "2001:db8::1",
            "2001::1",
            "::7f00:1",
        ] {
            assert!(!is_public(ip(s)), "{s} must be refused");
        }
        for s in ["1.1.1.1", "172.32.0.1", "2606:4700::1111", "2a00:1450::1", "64:ff9b::101:101", "::ffff:1.1.1.1"] {
            assert!(is_public(ip(s)), "{s} is public");
        }
    }

    #[test]
    fn odd_number_forms_become_plain_ones() {
        for s in ["http://2130706433/", "http://0x7f.1/", "http://0177.0.0.1/", "http://127.1/"] {
            assert_eq!(Url::parse(s).unwrap().host_str(), Some("127.0.0.1"), "{s}");
        }
    }

    #[test]
    fn naming_one_private_address_opens_only_that_one() {
        let mut named = Named::default();
        named.add(&Url::parse("http://127.0.0.1:8082/").unwrap());
        named.add(&Url::parse("http://169.254.169.254/").unwrap());
        assert!(named.allows("127.0.0.1", 8082, ip("127.0.0.1")));
        assert!(!named.allows("127.0.0.1", 8081, ip("127.0.0.1")));
        assert!(!named.allows("evil.test", 8082, ip("127.0.0.1")));
        assert!(!named.allows("169.254.169.254", 80, ip("169.254.169.254")));
        assert!(named.allows("example.com", 443, ip("1.1.1.1")));
    }

    #[test]
    fn some_addresses_stay_closed_even_when_named() {
        for s in [
            "169.254.169.254",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "ff02::1",
            "fe80::1",
            "febf::1",
            "::ffff:169.254.169.254",
        ] {
            assert!(never(ip(s)), "{s}");
        }
        for s in ["127.0.0.1", "192.168.0.1", "::1", "fc00::1", "fec0::1", "::ffff:127.0.0.1"] {
            assert!(!never(ip(s)), "{s}");
        }
    }

    #[test]
    fn typed_addresses() {
        for good in ["127.0.0.1:80", "[::1]:80", "[::1]", "example.com?a:b", "http://127.0.0.1"] {
            assert!(parse_typed(good).is_ok(), "{good}");
        }
        assert_eq!(parse_typed("Example.com/shop#x").unwrap().0.as_str(), "https://example.com/shop");
        assert_eq!(parse_typed("localhost:8080").unwrap().0.as_str(), "https://localhost:8080/");
        assert!(!parse_typed("http://example.com").unwrap().1);
        for bad in [
            "",
            "hello",
            "file:///etc/passwd",
            "ftp://a.com",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://u:p@a.com",
            "https://u@a.com",
            "https://:p@a.com",
            "example.com:",
            ":80",
            "example.com:80a",
        ] {
            assert!(parse_typed(bad).is_err(), "{bad}");
        }
    }
}
