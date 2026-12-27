//! The first response is slow. Is it a redirect, the distance, the cache or the server?

use super::{Kind, Look, SERVER_LIMIT, Sure, Verdict, WAIT_LIMIT, builder, steady::slow};
use crate::checks::{self, AUTOLOAD_HOW, Fix, Group, capital, fix, number_word};
use crate::facts::*;
use crate::text::{bytes, list, seconds, seconds_long};

impl Look<'_> {
    /// Visitors wait too long before the first response.
    pub(super) fn slow_visit(&self) -> Option<Verdict> {
        if !slow(self.whole, self.server) {
            return None;
        }
        let n = self.f.get(&REDIRECTS).unwrap_or(1).max(1) as usize;
        let named = if n == 1 { "a redirect".to_string() } else { format!("{} redirects", number_word(n)) };
        let straight = |group: Group| {
            fix(
                group,
                "Send visitors straight to the page",
                format!(
                    "{} before the page {} {}. The page itself takes {}.",
                    capital(&named),
                    if n == 1 { "adds" } else { "add" },
                    seconds_long(self.redirect),
                    seconds_long(self.own)
                ),
                "Point menus, adverts and old addresses straight at the final one. Where the redirects are set up, such as the hosting panel, replace each chain with a single redirect.",
                "Under an hour",
            )
        };
        let page_slow = slow(self.own, self.server);
        // Without the redirect the page would be fast, or the redirect takes the larger half.
        if self.redirect > self.own || (!page_slow && self.redirect > 0.0) {
            let mut v = Verdict {
                kind: Kind::Redirects,
                sure: Some(Sure::Likely),
                headline: format!("Visitors are redirected before your {} loads", self.name),
                summary: format!(
                    "{} {} of that is spent on {named} before the page itself is even asked for. The page alone takes {}, {}",
                    self.wait(),
                    capital(&seconds_long(self.redirect)),
                    seconds_long(self.own),
                    if page_slow { "which is slow as well." } else { "which is good." }
                ),
                reasons: vec![],
                fixes: vec![straight(Group::LikelyCause)],
            };
            if page_slow {
                let under = self.slow_server();
                v.reasons = under.reasons;
                v.fixes.extend(under.fixes);
            }
            return Some(v);
        }
        if page_slow {
            let mut v = self.slow_server();
            // Naming the redirect matters once removing it would save a noticeable part.
            if self.redirect > self.whole * checks::REDIRECT_SHARE {
                v.summary.push_str(&format!(" {} takes {} of the wait.", capital(&named), seconds_long(self.redirect)));
                let group = v.fixes.first().map_or(Group::PossibleCause, |x| x.group);
                v.fixes.insert(v.fixes.len().min(1), straight(group));
            }
            return Some(v);
        }
        None
    }

    fn slow_server(&self) -> Verdict {
        let (f, own, name, wait) = (self.f, self.own, &self.name, self.wait());
        let seen = f.get(&CACHE).unwrap_or_default();
        if let Some(v) = self.far_away(&wait, seen.cdn.is_some()) {
            return v;
        }
        let who = builder(self.facts);
        // Just over the server's limit alone is weaker evidence than a wait people notice.
        let sure = if self.whole > WAIT_LIMIT { Sure::Likely } else { Sure::Possible };
        let u = f.uncached();
        let u_own = u.as_ref().map(|u| u.middle(Sample::page_ms));
        let u_slow = u.as_ref().is_none_or(|u| slow(u.middle(Sample::page_ms), u.middle(|s| s.server_ms)));

        if let Some(hit) = seen.hit() {
            if hit.layer == Layer::Hosting && u_slow {
                return Verdict {
                    kind: Kind::HostingOverloaded,
                    sure: Some(sure),
                    headline: "Your website's hosting is slow to answer".into(),
                    summary: format!(
                        "{wait} The page was already stored and ready to send, so {who} had little to do. That points to a busy or underpowered server."
                    ),
                    reasons: vec![],
                    fixes: vec![fix(
                        sure.group(),
                        "Ask the host why the server is slow",
                        format!(
                            "Even a ready-made copy of the page took {}. A stored copy should take a fraction of a second.",
                            seconds_long(own)
                        ),
                        "Send the host the times in this report. Ask whether the server is overloaded and whether a different plan or server would help.",
                        "Under an hour, then waiting for the host",
                    )],
                };
            }
            let why = if hit.layer == Layer::Cdn {
                format!(
                    "The copy came from {}, so its slowness could be the network, the CDN or the hosting behind it.",
                    hit.name
                )
            } else {
                "A stored copy was slow, yet building the page fresh was fast.".to_string()
            };
            return unclear(&wait, &why);
        }
        if !u_slow {
            return unclear(&wait, "Visits that skip the cache were fast, so the cache may have been refreshing.");
        }
        let shown = u_own.unwrap_or(own);
        let (reasons, underneath) = self.find_out_why(shown, false);
        if f.get(&PRIVATE_PAGE) == Some(true) {
            return Verdict {
                kind: Kind::SlowPrivatePage,
                sure: Some(sure),
                headline: format!("Your {name} is slow, and caching can't help it"),
                summary: format!(
                    "{wait} This page is different for every person, so {who} has to build it each time. Something in {who} or the hosting is slow."
                ),
                reasons,
                fixes: vec![underneath],
            };
        }
        self.no_page_cache(&seen, sure, &wait, reasons, underneath)
    }

    /// The time goes on reaching the server.
    fn far_away(&self, wait: &str, has_cdn: bool) -> Option<Verdict> {
        // One trip there and back is part of the server's answer too, so count it as distance.
        let trip = self.visits.middle(|s| s.trip_ms);
        let travel = self.visits.middle(|s| s.connect_ms) + trip;
        let work = self.own - travel;
        if travel > work {
            return Some(Verdict {
                kind: Kind::FarAway,
                sure: Some(if trip > 100.0 { Sure::Likely } else { Sure::Possible }),
                headline: "Your page spends more time travelling than being built".into(),
                summary: format!(
                    "{wait} About {} goes on reaching the server for the page itself. The server is far from where we tested, or the network between them is slow.",
                    seconds_long(travel)
                ),
                reasons: vec![],
                fixes: vec![fix(
                    Group::LikelyCause,
                    "Bring the page closer to visitors",
                    format!(
                        "A single trip to the server and back takes {}, and opening a page needs several.",
                        seconds(trip)
                    ),
                    if has_cdn {
                        "The site already uses a CDN, but the page itself still comes from the original server. Turn on full page caching in the CDN's settings, and leave out cart, checkout and account pages."
                    } else {
                        "Use a CDN that also stores the page itself, not only images and styles. If most visitors live in one region, moving to a server there helps too."
                    },
                    "One to three hours",
                )],
            });
        }
        None
    }

    /// The page is built again for each visit, and building it is slow.
    fn no_page_cache(
        &self,
        seen: &CacheSeen,
        sure: Sure,
        wait: &str,
        reasons: Vec<String>,
        underneath: Fix,
    ) -> Verdict {
        let who = builder(self.facts);
        let present = seen.labels.iter().find(|l| l.answer != Answer::Hit);
        let instead = if self.facts.wordpress() { "a caching plugin" } else { "a CDN that stores pages" };
        let mut how = format!(
            "Use the host's built-in cache if there is one, otherwise {instead}. Keep the cart, checkout and account pages out of the cache."
        );
        if let Some(cdn) = &seen.cdn {
            how.push_str(&format!(
                " The site uses {cdn}. A CDN often stores only images and styles unless it's told to store pages too."
            ));
        }
        let why = match present {
            Some(l) if l.layer == Layer::Hosting => format!(
                "{} has a cache, but it didn't send a stored copy of this page. {} built the page again for each visit.",
                capital(&l.name),
                capital(who)
            ),
            _ => format!(
                "{} builds the whole page again each time someone visits. A page cache saves a ready-made copy and sends that instead.",
                capital(who)
            ),
        };
        let title = if present.is_some_and(|l| l.layer == Layer::Hosting) {
            "Get the page cache working"
        } else {
            "Turn on page caching"
        };
        let headline = if self.name == "page" {
            "Your website rebuilds this page for every visitor".into()
        } else {
            format!("Your website rebuilds its {} for every visitor", self.name)
        };
        Verdict {
            kind: Kind::NoPageCache,
            sure: Some(sure),
            headline,
            summary: format!(
                "{lead} {wait} {title_ing} should help most visitors. Building the page is also slow in itself, so that cause still needs to be found.",
                lead = if sure == Sure::Likely {
                    "This is the most likely reason it feels slow."
                } else {
                    "This is one possible reason, and the page is only a little slow."
                },
                title_ing =
                    if title.starts_with("Get") { "Getting the page cache to work" } else { "Turning on page caching" }
            ),
            reasons,
            fixes: vec![fix(sure.group(), title, why, &how, "About an hour"), underneath],
        }
    }

    /// Reasons WordPress may be slow underneath, unranked. The plan leaves ranking to real sites.
    pub(super) fn find_out_why(&self, takes: f64, cached: bool) -> (Vec<String>, Fix) {
        let s = &self.facts.site;
        let mut reasons = vec![];
        let mut how = vec![];
        if s.get(&OPCACHE) == Some(false) {
            reasons.push("the PHP code cache is off".to_string());
            how.push("Turn on OPcache in the hosting panel's PHP settings.");
        }
        if checks::autoload_is_high(s) == Some(true) {
            reasons.push(match s.get(&AUTOLOAD_BYTES) {
                Some(b) => format!("about {} of settings load on every page, and WordPress warns at 0.8 MB", bytes(b)),
                None => "more settings load on every page than WordPress advises".into(),
            });
            how.push(AUTOLOAD_HOW);
        }
        if let Some(v) = s.get(&PHP_VERSION).filter(|v| checks::php_supported(v, self.today) == Some(false)) {
            let short: Vec<String> = crate::text::version_parts(&v).iter().take(2).map(u32::to_string).collect();
            reasons.push(format!("PHP {} is old, and newer versions usually run faster", short.join(".")));
            how.push("Move to PHP 8.4 or newer after testing on a staging copy.");
        }
        if s.get(&LOAD_PER_CORE).is_some_and(|l| l >= 1.0) || s.get(&MEMORY_FREE_PERCENT).is_some_and(|m| m < 10.0) {
            reasons.push("the server was busy when we looked".into());
            how.push("Ask the host what is using the server.");
        }
        if let Some(ms) = self.f.get(&SMALL_FILE_MS).filter(|ms| *ms > SERVER_LIMIT) {
            reasons.push(format!("even a small style or script file took {}, which points to the hosting or the distance rather than WordPress", seconds_long(ms)));
            how.push("Send the host the times in this report and ask whether the server is overloaded.");
        }
        let measured = !reasons.is_empty();
        let looked_inside = s.source(&PHP_VERSION).is_some_and(|x| x >= Source::Dashboard);
        let mut why = format!("When no cache helps, the page takes {}.", seconds_long(takes));
        why.push_str(if cached {
            " Most visitors don't notice, but carts and logged-in pages can be this slow."
        } else {
            " Caching hides this from most visitors, but carts and logged-in pages can stay slow."
        });
        if measured {
            why.push_str(&format!(" What we found that could explain it: {}.", list(&reasons)));
        }
        how.push(match (measured, looked_inside) {
        (true, _) => "If pages are still slow afterwards, switch plugins off one at a time on a staging copy, and ask the host to check the server.",
        (false, true) => "The dashboard can't tell a slow WordPress from weak hosting. Switch plugins off one at a time on a staging copy, and ask the host to check the server.",
        (false, false) if !self.facts.wordpress() => "Ask whoever built the site which part of making the page takes long, such as the database or another service it waits for. If it's none of those, send the host the times in this report.",
        (false, false) => "Run the audit again with the two Site Health pages from the WordPress dashboard, which show the usual reasons.",
    });
        let group = if measured { Sure::Possible } else { Sure::NotClear }.group();
        let effort = if !self.facts.wordpress() || measured || looked_inside {
            "Two to three hours"
        } else {
            "About ten minutes to find out more"
        };
        (reasons, fix(group, "Find out why building a page is slow", why, &how.join(" "), effort))
    }
}

fn unclear(wait: &str, why: &str) -> Verdict {
    Verdict {
        kind: Kind::Unclear,
        sure: Some(Sure::NotClear),
        headline: "The site is slow, but the cause isn't clear yet".into(),
        summary: format!("{wait} {why} Run the audit again before changing anything."),
        reasons: vec![],
        fixes: vec![fix(
            Group::Unclear,
            "Run the audit again, then check the cache settings",
            why,
            "If the second run looks the same, check in the cache or CDN settings how long pages are kept and whether they're being cleared too often.",
            "Under half an hour",
        )],
    }
}
