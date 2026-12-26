//! Works out where the time goes, then looks for a setting that explains it.
//!
//! The order is an assumption drawn from Google's and WordPress's guides. A bad setting
//! alone never becomes the cause of a site that measures fast.

use crate::checks::{self, AUTOLOAD_HOW, CheckResult, Fix, Group, Status, capital, fix, number_word};
use crate::facts::*;
use crate::text::{bytes, list, seconds, seconds_long};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use url::Url;

pub const WAIT_LIMIT: f64 = 800.0;
pub const SERVER_LIMIT: f64 = 600.0;
pub const MOST_FIXES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Slow with and without the cache, and no stored copy was sent.
    NoPageCache,
    /// Slow although the hosting sent a stored copy.
    HostingOverloaded,
    /// The time goes on connecting.
    FarAway,
    Redirects,
    /// Fast for most visitors, slow whenever WordPress builds the page.
    SlowUncached,
    /// A cart or account page, which can't be cached, is slow.
    SlowPrivatePage,
    /// The server is fine but the page itself shows late.
    HeavyPage,
    /// Large files on a fast server, with nothing measured on screen.
    LargeFiles,
    /// Measurements vary or disagree.
    Unclear,
    NoSpeedProblem,
    Blocked,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sure {
    /// A measurement and a matching setting agree.
    Likely,
    /// Only one of them points there.
    Possible,
    /// The measurements vary too much or disagree.
    NotClear,
}

impl Sure {
    pub fn label(self) -> &'static str {
        match self {
            Sure::Likely => "Likely",
            Sure::Possible => "Possible",
            Sure::NotClear => "Not clear",
        }
    }
    fn group(self) -> Group {
        match self {
            Sure::Likely => Group::LikelyCause,
            Sure::Possible => Group::PossibleCause,
            Sure::NotClear => Group::Unclear,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Diagnosis {
    pub kind: Kind,
    pub sure: Option<Sure>,
    /// The page this is about, counting from 0.
    pub page: usize,
    pub headline: String,
    /// Two or three plain sentences.
    pub summary: String,
    /// Possible reasons for a slow WordPress, in no particular order.
    pub reasons: Vec<String>,
    /// Up to five, with the first thing to fix on top.
    pub fixes: Vec<Fix>,
    /// Problems beyond those five.
    pub more: usize,
}

struct Verdict {
    kind: Kind,
    sure: Option<Sure>,
    headline: String,
    summary: String,
    reasons: Vec<String>,
    fixes: Vec<Fix>,
}

pub fn slow(whole: f64, server: f64) -> bool {
    whole > WAIT_LIMIT || server > SERVER_LIMIT
}

/// How far past a limit the visits that skip the cache must be. Most visitors never see these
/// times, and they move by a tenth or so from one audit to the next.
const CLEARLY: f64 = 1.25;

fn times(t: &Timing) -> (f64, f64) {
    (t.middle(Sample::page_ms), t.middle(|s| s.server_ms))
}

pub fn is_slow(t: &Timing) -> bool {
    let (own, server) = times(t);
    slow(own, server)
}

/// Clearly past a limit in the middle, with at least three visits in four past it too.
fn clearly_slow(t: &Timing) -> bool {
    let (own, server) = times(t);
    let past = t.samples.iter().filter(|s| slow(s.page_ms(), s.server_ms)).count();
    slow(own / CLEARLY, server / CLEARLY) && past * 4 >= t.samples.len() * 3
}

/// Whether a few more visits could change the answer.
pub fn near_a_limit(t: &Timing) -> bool {
    let (own, server) = times(t);
    let share = (own / WAIT_LIMIT).max(server / SERVER_LIMIT);
    (0.9..1.6).contains(&share)
}

pub fn diagnose(facts: &Facts, results: &[CheckResult], today: Date) -> Diagnosis {
    let verdicts: Vec<Verdict> = facts.pages.iter().map(|p| judge(p, facts, today)).collect();
    let mut page = 0;
    for (i, v) in verdicts.iter().enumerate() {
        if rank(v.kind) > verdicts.get(page).map_or(0, |b| rank(b.kind)) {
            page = i;
        }
    }
    let mut fixes: Vec<Fix> = vec![];
    let mut push = |f: &Fix| {
        if !fixes.iter().any(|x| x.title == f.title) {
            fixes.push(f.clone());
        }
    };
    let main = verdicts.get(page);
    for v in main.into_iter().chain(verdicts.iter()) {
        v.fixes.iter().for_each(&mut push);
    }
    // These are already named as reasons inside the "find out why" fix.
    let covered = main.is_some_and(|v| !v.reasons.is_empty());
    let mut rest: Vec<&Fix> = results
        .iter()
        .filter(|r| r.status == Status::Problem)
        .filter(|r| !(covered && matches!(r.id.as_str(), "autoloaded-options" | "php-code-cache")))
        // Shrinking the large images is the job when that alone would bring the page under the limit.
        .filter(|r| {
            let page = r.page.and_then(|p| facts.pages.get(p));
            !(r.id == "page-size" && page.is_some_and(|p| images_are_the_weight(&p.facts)))
        })
        .filter_map(|r| r.fix.as_ref())
        .collect();
    // The fixes above it may already make the page lighter, and a longer time for files that
    // browsers already keep helps the least.
    rest.sort_by_key(|f| (f.group, f.title == checks::KEEP_LONGER, f.title == "Make the page lighter"));
    rest.into_iter().for_each(&mut push);
    let more = fixes.len().saturating_sub(MOST_FIXES);
    fixes.truncate(MOST_FIXES);

    match verdicts.into_iter().nth(page) {
        Some(v) => Diagnosis {
            kind: v.kind,
            sure: v.sure,
            page,
            headline: v.headline,
            summary: v.summary,
            reasons: v.reasons,
            fixes,
            more,
        },
        None => Diagnosis {
            kind: Kind::Failed,
            sure: None,
            page: 0,
            headline: "No page was tested".into(),
            summary: String::new(),
            reasons: vec![],
            fixes,
            more,
        },
    }
}

fn images_are_the_weight(f: &FactSet) -> bool {
    let images = checks::large_images(f).map_or(0, |l| l.1);
    let total = f.get(&PAGE_BYTES).unwrap_or(0);
    f.get(&PAGE_CUT) != Some(true) && images > 0 && total.saturating_sub(images) <= 5000 * 1024
}

/// A time next to its limit. Two decimals when one would make them look the same.
pub fn against(ms: f64, limit: f64) -> String {
    if seconds(ms) == seconds(limit) { format!("{:.2} seconds", (ms / 10.0).ceil() / 100.0) } else { seconds_long(ms) }
}

/// The work of building a page, named after WordPress only when we know it's there.
fn builder(f: &FactSet, facts: &Facts) -> &'static str {
    let inside = facts.site.source(&PHP_VERSION).is_some_and(|s| s >= Source::Dashboard);
    if inside || f.get(&WORDPRESS_SEEN) != Some(false) { "WordPress" } else { "the website" }
}

fn rank(k: Kind) -> u8 {
    match k {
        Kind::NoPageCache | Kind::HostingOverloaded | Kind::FarAway | Kind::Redirects => 8,
        Kind::SlowPrivatePage => 7,
        Kind::Unclear => 6,
        Kind::SlowUncached => 5,
        Kind::HeavyPage => 4,
        Kind::LargeFiles => 3,
        Kind::NoSpeedProblem => 2,
        Kind::Blocked | Kind::Failed => 1,
    }
}

/// "its home page", or "its cart page" and so on.
fn page_name(url: &str) -> String {
    let path = Url::parse(url).map(|u| u.path().trim_matches('/').to_string()).unwrap_or_default();
    match path.as_str() {
        "" => "home page".into(),
        p if p.split('/').any(|s| s == "cart" || s == "basket") => "cart page".into(),
        p if p.split('/').any(|s| s == "checkout") => "checkout page".into(),
        p if p.split('/').any(|s| s == "my-account") => "account page".into(),
        _ => "page".into(),
    }
}

fn plain(kind: Kind, headline: &str, summary: String) -> Verdict {
    Verdict { kind, sure: None, headline: headline.into(), summary, reasons: vec![], fixes: vec![] }
}

fn judge(page: &PageFacts, facts: &Facts, today: Date) -> Verdict {
    let mut v = weigh(page, facts, today);
    // The other verdicts already talk about visits that differ, or have no times at all.
    if !matches!(v.kind, Kind::Unclear | Kind::Blocked | Kind::Failed) {
        v.summary.extend(first_build(&page.facts));
        v.summary.extend(rare_slow_visits(&page.facts));
    }
    v
}

/// Longer than this is far from the middle.
fn far(middle: f64) -> f64 {
    (middle * 2.0).max(1000.0)
}

/// Times of the visits that skipped the cache, in order. The slow ones at the start come first.
fn slow_start(f: &FactSet) -> Option<(Vec<f64>, Vec<f64>, f64)> {
    let u = f.uncached()?;
    let middle = u.middle(Sample::page_ms);
    let mut start: Vec<f64> = f.get(&FIRST_BUILD).iter().chain(&u.samples).map(Sample::page_ms).collect();
    let later = start.split_off(start.iter().take_while(|ms| **ms > far(middle)).count());
    Some((start, later, middle))
}

/// The first visits that skipped the cache, when they were far slower than the ones after them.
fn first_build(f: &FactSet) -> Option<String> {
    let (start, _, middle) = slow_start(f)?;
    let times: Vec<String> = start.iter().map(|ms| seconds(*ms).trim_end_matches(" s").to_string()).collect();
    let (who, it) = match start.len() {
        0 => return None,
        1 => ("visit".to_string(), "it happens"),
        n => (format!("{} visits", number_word(n)), "they happen"),
    };
    Some(format!(
        " The first {who} that skipped the cache took {} seconds, and most later ones about {}. We measured that but can't tell why, so see if {it} again in the next audit.",
        list(&times),
        seconds_long(middle)
    ))
}

/// Middle times hide a visit that was slow by chance, so it gets a sentence of its own.
fn rare_slow_visits(f: &FactSet) -> Option<String> {
    let about = |times: Vec<f64>, middle: f64, kind: &str| {
        let slow = times.iter().filter(|ms| **ms > far(middle)).count();
        let longest = times.iter().copied().fold(0.0, f64::max);
        (slow > 0).then(|| {
            format!(
                " {} of {} {kind} took {}{}, much longer than the rest. A busy moment on the server can cause that, so test again at another time.",
                capital(&number_word(slow)),
                times.len(),
                if slow > 1 { "up to " } else { "" },
                seconds_long(longest)
            )
        })
    };
    f.get(&TIMING)
        .and_then(|t| {
            about(t.samples.iter().map(Sample::whole_ms).collect(), t.middle(Sample::whole_ms), "normal visits")
        })
        .or_else(|| {
            let (start, later, middle) = slow_start(f)?;
            let kind = if start.is_empty() { "visits that skip the cache" } else { "later visits that skip the cache" };
            about(later, middle, kind)
        })
}

fn weigh(page: &PageFacts, facts: &Facts, today: Date) -> Verdict {
    match &page.visit {
        Visit::Blocked(why) => {
            return plain(
                Kind::Blocked,
                "The site turned the test away, so its speed wasn't measured",
                format!(
                    "{why} This says nothing about how fast the site is for visitors. Ask whoever runs the firewall to let the test through, or run it from another connection."
                ),
            );
        }
        Visit::Failed(why) => {
            return plain(
                Kind::Failed,
                "The page didn't load, so its speed wasn't measured",
                format!("{why} Check the address in a browser, then run the audit again."),
            );
        }
        Visit::Loaded => {}
    }
    let f = &page.facts;
    let Some(t) = f.get(&TIMING) else {
        return plain(Kind::Failed, "The page couldn't be timed", "Run the audit again.".into());
    };
    let name = page_name(&page.url);
    let whole = t.middle(Sample::whole_ms);
    let server = t.middle(|s| s.server_ms);
    let redirect = t.middle(|s| s.redirect_ms);
    let own = t.middle(Sample::page_ms);
    let wait = if whole > WAIT_LIMIT || server <= SERVER_LIMIT {
        format!(
            "Visitors wait {} before anything can appear, and 0.8 seconds or less is good.",
            against(whole, WAIT_LIMIT)
        )
    } else {
        format!(
            "The server takes {} to answer, and 0.6 seconds or less is good. The whole wait, {}, is still within its own limit of 0.8 seconds.",
            against(server, SERVER_LIMIT),
            seconds_long(whole)
        )
    };

    if varies(&t) {
        let (low, high) = t.range(Sample::whole_ms);
        return Verdict {
            kind: Kind::Unclear,
            sure: Some(Sure::NotClear),
            headline: "The site's speed changed too much between visits to name a cause".into(),
            summary: format!(
                "The first response took between {} and {}. Run the audit again at another time, because a busy moment can cause this.",
                seconds_long(low),
                seconds_long(high)
            ),
            reasons: vec![],
            fixes: vec![again("The visits varied too much to compare.")],
        };
    }
    if slow(whole, server) {
        let n = f.get(&REDIRECTS).unwrap_or(1).max(1) as usize;
        let named = if n == 1 { "a redirect".to_string() } else { format!("{} redirects", number_word(n)) };
        let straight = |group: Group| {
            fix(
                group,
                "Send visitors straight to the page",
                format!(
                    "{} before the page {} {}. The page itself takes {}.",
                    capital(&named),
                    if n == 1 { "adds" } else { "add" },
                    seconds_long(redirect),
                    seconds_long(own)
                ),
                "Point menus, adverts and old addresses straight at the final one. In the hosting panel or redirect plugin, replace each chain with a single redirect.",
                "Under an hour",
            )
        };
        let page_slow = slow(own, server);
        // Without the redirect the page would be fast, or the redirect takes the larger half.
        if redirect > own || (!page_slow && redirect > 0.0) {
            let mut v = Verdict {
                kind: Kind::Redirects,
                sure: Some(Sure::Likely),
                headline: format!("Visitors are redirected before your {name} loads"),
                summary: format!(
                    "{wait} {} of that is spent on {named} before the page itself is even asked for. The page alone takes {}, {}",
                    capital(&seconds_long(redirect)),
                    seconds_long(own),
                    if page_slow { "which is slow as well." } else { "which is good." }
                ),
                reasons: vec![],
                fixes: vec![straight(Group::LikelyCause)],
            };
            if page_slow {
                let under = slow_server(f, facts, &t, &name, &wait, today);
                v.reasons = under.reasons;
                v.fixes.extend(under.fixes);
            }
            return v;
        }
        if page_slow {
            let mut v = slow_server(f, facts, &t, &name, &wait, today);
            // Naming the redirect matters once removing it would save a noticeable part.
            if redirect > whole * 0.15 {
                v.summary.push_str(&format!(" {} takes {} of the wait.", capital(&named), seconds_long(redirect)));
                let group = v.fixes.first().map_or(Group::PossibleCause, |x| x.group);
                v.fixes.insert(v.fixes.len().min(1), straight(group));
            }
            return v;
        }
    }
    // The normal visit is fast. Is WordPress slow whenever the cache doesn't help?
    let seen = f.get(&CACHE).unwrap_or_default();
    if let Some(u) = f.uncached() {
        let (u_own, u_server) = times(&u);
        let clearly = clearly_slow(&u);
        if !clearly && slow(u_own, u_server) && u_own > own * 1.5 && !varies(&u) {
            let mut v = page_itself(f, own, &name);
            let (what, ms, limit) = if u_server > SERVER_LIMIT {
                ("the server takes", u_server, SERVER_LIMIT)
            } else {
                ("the wait is", u_own, WAIT_LIMIT)
            };
            v.summary.push_str(&format!(
                " When no stored copy is used, {what} {}, and {} seconds or less is good. {}",
                against(ms, limit),
                limit / 1000.0,
                if ms > limit * CLEARLY {
                    "Too many of the visits were faster than that to call it a problem."
                } else {
                    "That's too close to call it a problem."
                }
            ));
            return v;
        }
        if clearly && u_own > own * 1.5 && !varies(&u) {
            let (reasons, underneath) = find_out_why(f, facts, today, u_own, true);
            let sure = if seen.hit().is_some() { Sure::Likely } else { Sure::Possible };
            let limit = if u_own > WAIT_LIMIT {
                "0.8 seconds or less is good.".to_string()
            } else {
                format!("The server's part of that is {}, and 0.6 seconds or less is good.", seconds_long(u_server))
            };
            return Verdict {
                kind: Kind::SlowUncached,
                sure: Some(sure),
                headline: if seen.hit().is_some() {
                    "Most visitors get a fast page, but building it is slow".into()
                } else {
                    "Most visitors seem to get a fast page, but building it looks slow".into()
                },
                summary: if seen.hit().is_some() {
                    format!(
                        "A stored copy of the {name} arrives in {}. When {} has to build it, visitors wait {}. {limit} That can affect shopping carts, logged-in people and the first visit after a change.",
                        seconds_long(own),
                        builder(f, facts),
                        seconds_long(u_own)
                    )
                } else {
                    format!(
                        "The {name} normally arrives in {}. With an extra tag that makes most caches step aside, it takes {}. {limit} The site doesn't say it uses a cache, so the difference in time is our only evidence. If we're right, shopping carts, logged-in people and the first visit after a change can get the slow page.",
                        seconds_long(own),
                        seconds_long(u_own)
                    )
                },
                reasons,
                fixes: vec![underneath],
            };
        }
    }
    page_itself(f, own, &name)
}

/// Visits that disagree so much that the middle one means little. One odd visit out of
/// four or more is forgiven.
fn varies(t: &Timing) -> bool {
    let mut v: Vec<f64> = t.samples.iter().map(Sample::whole_ms).collect();
    v.sort_by(f64::total_cmp);
    if v.len() >= 4 {
        let middle = t.middle(Sample::whole_ms);
        if v[v.len() - 1] - middle > middle - v[0] {
            v.pop()
        } else {
            Some(v.remove(0))
        };
    }
    let (Some(low), Some(high)) = (v.first(), v.last()) else { return false };
    let middle = v[v.len() / 2];
    let spread = high - low;
    let crosses = *low <= WAIT_LIMIT && *high > WAIT_LIMIT;
    spread > 300.0 && (spread > middle || (crosses && spread > middle / 2.0))
}

fn again(why: &str) -> Fix {
    fix(
        Group::Unclear,
        "Run the audit again",
        why,
        "Try once at a quiet time and once at a busy time. If the results still disagree, ask the host whether the server was busy.",
        "A few minutes",
    )
}

fn slow_server(f: &FactSet, facts: &Facts, t: &Timing, name: &str, wait: &str, today: Date) -> Verdict {
    let seen = f.get(&CACHE).unwrap_or_default();
    let own = t.middle(Sample::page_ms);
    // One trip there and back is part of the server's answer too, so count it as distance.
    let trip = t.middle(|s| s.trip_ms);
    let travel = t.middle(|s| s.connect_ms) + trip;
    let work = own - travel;
    if travel > work {
        let has_cdn = seen.cdn.is_some();
        return Verdict {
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
        };
    }
    let who = builder(f, facts);
    // Just over the server's limit alone is weaker evidence than a wait people notice.
    let sure = if t.middle(Sample::whole_ms) > WAIT_LIMIT { Sure::Likely } else { Sure::Possible };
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
        return unclear(wait, &why);
    }
    if !u_slow {
        return unclear(wait, "Visits that skip the cache were fast, so the cache may have been refreshing.");
    }
    let shown = u_own.unwrap_or(own);
    let (reasons, underneath) = find_out_why(f, facts, today, shown, false);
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
    let present = seen.labels.iter().find(|l| l.answer != Answer::Hit);
    let mut how = "Use the host's built-in cache if there is one, otherwise a caching plugin. Keep the cart, checkout and account pages out of the cache.".to_string();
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
    let headline = if name == "page" {
        "Your website rebuilds this page for every visitor".into()
    } else {
        format!("Your website rebuilds its {name} for every visitor")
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

/// Reasons WordPress may be slow underneath, unranked. The plan leaves ranking to real sites.
fn find_out_why(f: &FactSet, facts: &Facts, today: Date, takes: f64, cached: bool) -> (Vec<String>, Fix) {
    let s = &facts.site;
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
    if let Some(v) = s.get(&PHP_VERSION).filter(|v| checks::php_supported(v, today) == Some(false)) {
        let short: Vec<String> = crate::text::version_parts(&v).iter().take(2).map(u32::to_string).collect();
        reasons.push(format!("PHP {} is old, and newer versions usually run faster", short.join(".")));
        how.push("Move to PHP 8.4 or newer after testing on a staging copy.");
    }
    if s.get(&LOAD_PER_CORE).is_some_and(|l| l >= 1.0) || s.get(&MEMORY_FREE_PERCENT).is_some_and(|m| m < 10.0) {
        reasons.push("the server was busy when we looked".into());
        how.push("Ask the host what is using the server.");
    }
    if let Some(ms) = f.get(&SMALL_FILE_MS).filter(|ms| *ms > SERVER_LIMIT) {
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
        (false, false) => "Run the audit again with the two Site Health pages from the WordPress dashboard, which show the usual reasons.",
    });
    let group = if measured { Sure::Possible } else { Sure::NotClear }.group();
    let effort = if measured || looked_inside { "Two to three hours" } else { "About ten minutes to find out more" };
    (reasons, fix(group, "Find out why building a page is slow", why, &how.join(" "), effort))
}

/// The server is fine. Is the page itself the problem?
fn page_itself(f: &FactSet, own: f64, name: &str) -> Verdict {
    let fast = format!("The first response arrives in {}, which is good.", seconds_long(own));
    if let Some(v) = heavy(f, &fast, name) {
        return v;
    }
    let (large, size) = checks::large_images(f).unwrap_or((0, 0));
    let total = checks::certain_bytes(f).unwrap_or(0);
    if total > 5000 * 1024 || (large > 0 && total > 1600 * 1024) {
        let what = match large {
            0 => format!("The page and its files add up to {}", bytes(total)),
            1 => format!("One large image takes {} on a phone", bytes(size)),
            n => format!("{} large images add up to {} on a phone", capital(&number_word(n)), bytes(size)),
        };
        return plain(
            Kind::LargeFiles,
            "Visitors get a fast first response, but the page carries large files",
            format!(
                "{fast} {what}, which is worth fixing for people on slow connections. File size alone doesn't prove the page feels slow, so we don't call it the cause."
            ),
        );
    }
    plain(
        Kind::NoSpeedProblem,
        "No clear speed problem was found",
        format!("{fast} If the site still feels slow, test another page or a busier time of day."),
    )
}

/// Which of the four parts of the main content's time is the largest.
fn biggest(p: &MainContentParts) -> &'static str {
    let parts = [("server", p.server), ("delay", p.load_delay), ("load", p.load), ("render", p.render_delay)];
    parts.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or("server", |x| x.0)
}

const LARGEST: &str = "The largest part of that is";
const LOST: &str = "Google estimates that the most time is lost to";

/// Google says the main content shows late. Real visitors count for more than one lab test.
fn heavy(f: &FactSet, fast: &str, name: &str) -> Option<Verdict> {
    let late = |ms: &f64| *ms > 2500.0;
    let visitors = f.get(&VISITORS).and_then(|v| Some((v.main_content_ms.filter(late)?, v.parts)));
    let g = f.get(&GOOGLE).filter(|g| g.main_content_ms.as_ref().is_some_and(late));
    // How the time splits, and whether that split can be trusted.
    let (from, takes, split) = match (&visitors, &g) {
        (Some((ms, parts)), _) if parts.is_some() || g.is_none() => {
            ("for a quarter of real visits on phones".to_string(), *ms, parts.map(|p| (biggest(&p), false)))
        }
        (_, Some(g)) => {
            let ms = g.main_content_ms?;
            let device = if g.mobile { "mobile" } else { "desktop" };
            // Google estimates the total for a slow phone, but often splits the time it saw on
            // its own fast connection. The split is only used when the two agree.
            let same = g.parts.filter(|p| (p.total() - ms).abs() < ms * 0.3);
            let split = if let Some(p) = same {
                Some((biggest(&p), false))
            } else if g.savings.total() >= 200.0 {
                Some((biggest(&g.savings), true))
            } else {
                None
            };
            (format!("in Google's {device} test"), ms, split)
        }
        _ => return None,
    };
    let takes = seconds_long(takes);
    let start = if visitors.is_some() && from.contains("visits") {
        format!(
            "{fast} Even so, {from}, the main content takes {takes} or longer to show, and 2.5 seconds or less is good."
        )
    } else {
        format!("{fast} Even so, {from}, the main content takes {takes} to show, and 2.5 seconds or less is good.")
    };
    let Some((biggest, by_savings)) = split else {
        return Some(Verdict {
            kind: Kind::HeavyPage,
            sure: Some(Sure::NotClear),
            headline: format!("Your {name} shows its main content late"),
            summary: format!("{start} Google didn't say which part takes longest, so the first step is to find out."),
            reasons: vec![],
            fixes: vec![fix(
                Group::Unclear,
                "Find out what delays the main content",
                format!("The main content takes {takes} {from}, but nothing we measured says why."),
                "Test the page at pagespeed.web.dev and open “LCP breakdown” under the mobile result. It names the main content and splits its time into parts. Start with the longest part.",
                "Under half an hour",
            )],
        });
    };
    let late = f.get(&MAIN_IMAGE_LATE) == Some(true);
    let large = checks::large_images(f).is_some_and(|l| l.0 > 0)
        || g.as_ref().and_then(|g| g.image_savings).is_some_and(|b| b > 100_000);
    let blocking = f.get(&BLOCKING_SCRIPTS).unwrap_or(0) > 0 || f.get(&BLOCKING_STYLES).unwrap_or(0) > 5;
    let (headline, what, agrees, repair) = match biggest {
        "delay" => (
            "The browser finds your main image too late",
            "The largest part of that is the wait before the browser starts loading the main image.",
            late,
            (
                "Load the main image right away",
                "Turn off lazy loading for the main image, and use a normal image rather than one added by a script or a background style.",
            ),
        ),
        "load" => (
            "Your page's images take too long to download",
            "The largest part of that is downloading images.",
            large,
            (
                "Make the images smaller, starting with the main one",
                "Save them as WebP or AVIF at the size the page needs, then check them on a phone.",
            ),
        ),
        "render" => (
            "Scripts and styles hold your page up",
            "The largest part of that is the browser waiting for scripts and styles before it draws the page.",
            blocking,
            (
                "Stop scripts and styles from holding the page up",
                "Caching plugins such as WP Rocket, LiteSpeed Cache or Autoptimize can delay scripts and join styles. Turn on one setting at a time and check menus, forms and sliders after each.",
            ),
        ),
        _ => {
            return Some(Verdict {
                kind: Kind::Unclear,
                sure: Some(Sure::NotClear),
                headline: "Google saw a slower server than we did".into(),
                summary: format!(
                    "{start} {} waiting for the server, but our own visits were quick. Those visits may come from further away, or the server may have been busy.",
                    if by_savings { LOST } else { LARGEST }
                ),
                reasons: vec![],
                fixes: vec![again("Google's results and our own visits disagree about the server.")],
            });
        }
    };
    // Savings are Google's estimate of what a repair gains, not a measured part of the time.
    let what = if by_savings { what.replace(LARGEST, LOST) } else { what.to_string() };
    let sure = if agrees { Sure::Likely } else { Sure::Possible };
    Some(Verdict {
        kind: Kind::HeavyPage,
        sure: Some(sure),
        headline: headline.into(),
        summary: format!("{start} {what}"),
        reasons: vec![],
        fixes: vec![fix(
            sure.group(),
            repair.0,
            format!("The main content takes {takes} {from}. {what}"),
            repair.1,
            "One to three hours",
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const A: Source = Source::Address;

    fn timing(connect: f64, trip: f64, server: &[f64]) -> Timing {
        Timing {
            samples: server
                .iter()
                .map(|s| Sample { redirect_ms: 0.0, connect_ms: connect, trip_ms: trip, server_ms: *s })
                .collect(),
        }
    }
    fn label(layer: Layer, answer: Answer) -> CacheLabel {
        CacheLabel { layer, name: if layer == Layer::Cdn { "Cloudflare" } else { "the hosting" }.into(), answer }
    }
    /// A page from a normal time, a time that skips the cache, and what the cache said.
    fn page(url: &str, normal: f64, skip: f64, labels: Vec<CacheLabel>) -> PageFacts {
        let mut f = FactSet::default();
        f.put(&TIMING, timing(50.0, 15.0, &[normal; 3]), A);
        f.put(&TIMING_UNCACHED, timing(50.0, 15.0, &[skip; 3]), A);
        f.put(&CACHE, CacheSeen { labels, faster: skip > normal * 2.0, ..Default::default() }, A);
        f.put(&FILES, Vec::<PageFile>::new(), A);
        f.put(&PRIVATE_PAGE, url.contains("cart"), A);
        PageFacts { url: url.into(), visit: Visit::Loaded, facts: f }
    }
    fn run(pages: Vec<PageFacts>, site: FactSet) -> Diagnosis {
        let facts = Facts { site, pages };
        let day = date(2026, 12, 25);
        diagnose(&facts, &checks::run(&facts, day), day)
    }
    fn one(p: PageFacts) -> Diagnosis {
        run(vec![p], FactSet::default())
    }
    const HOME: &str = "https://x.test/";

    #[test]
    fn slow_without_a_cache_gives_two_findings_and_caching_comes_first() {
        let mut site = FactSet::default();
        site.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
        site.put(&AUTOLOAD_BYTES, 2 << 20, Source::Dashboard);
        let d = run(vec![page(HOME, 2400.0, 2600.0, vec![])], site);
        assert_eq!((d.kind, d.sure), (Kind::NoPageCache, Some(Sure::Likely)));
        assert_eq!(d.fixes[0].title, "Turn on page caching");
        assert_eq!(d.fixes[1].title, "Find out why building a page is slow");
        assert_eq!(d.fixes[1].group, Group::PossibleCause);
        assert_eq!(d.fixes.len(), 2, "the settings are named inside the second fix, not twice");
    }

    #[test]
    fn one_very_slow_visit_is_mentioned_but_names_no_cause() {
        let mut p = page(HOME, 80.0, 500.0, vec![]);
        p.facts.put(&TIMING_UNCACHED, timing(50.0, 15.0, &[400.0, 420.0, 4235.0, 410.0, 430.0]), A);
        let d = one(p);
        assert_eq!(d.kind, Kind::NoSpeedProblem);
        assert!(d.summary.contains("One of 5 visits that skip the cache took 4.3 seconds"), "{}", d.summary);
        assert!(!one(page(HOME, 80.0, 500.0, vec![])).summary.contains("longer than the rest"));
    }

    #[test]
    fn building_a_page_right_at_the_limit_is_not_called_slow() {
        // Four audits of one real site, without the first visit of each.
        let audit = |first: f64, server: &[f64]| {
            let mut p = page(HOME, 80.0, 600.0, vec![label(Layer::Hosting, Answer::Hit)]);
            p.facts.put(&FIRST_BUILD, timing(80.0, 30.0, &[first]).samples[0], A);
            p.facts.put(&TIMING_UNCACHED, timing(80.0, 30.0, server), A);
            one(p)
        };
        let d = audit(4667.8, &[588.3, 598.6, 656.1, 610.5]);
        assert_eq!((d.kind, d.fixes.len()), (Kind::NoSpeedProblem, 0));
        assert!(d.summary.contains("and 0.6 seconds or less is good. That's too close"), "{}", d.summary);
        assert!(
            d.summary.contains("The first visit that skipped the cache took 4.7 seconds, and most later ones"),
            "{}",
            d.summary
        );
        assert_eq!(audit(4954.0, &[766.0, 771.0, 597.0, 578.0]).kind, Kind::NoSpeedProblem);
        assert_eq!(audit(600.0, &[766.0, 771.0, 760.0, 590.0, 580.0]).kind, Kind::NoSpeedProblem, "only three of five");
        let d = audit(910.0, &[900.0; 5]);
        assert_eq!(d.kind, Kind::SlowUncached);
        assert!(!d.summary.contains("The first visit that"));
    }

    #[test]
    fn slow_visits_at_the_start_are_told_together() {
        let mut p = page(HOME, 80.0, 600.0, vec![label(Layer::Hosting, Answer::Hit)]);
        let later = [2505.0, 956.0, 721.0, 741.0, 689.0, 721.0, 704.0, 652.0, 663.0, 734.0, 615.0];
        p.facts.put(&FIRST_BUILD, timing(80.0, 30.0, &[2054.0]).samples[0], A);
        p.facts.put(&TIMING_UNCACHED, timing(80.0, 30.0, &later), A);
        let s = one(p).summary;
        assert!(s.contains("The first two visits that skipped the cache took 2.1 and 2.6 seconds, and most"), "{s}");
        assert!(!s.contains("busy moment on the server"), "{s}");
    }

    #[test]
    fn more_visits_are_worth_it_only_near_a_limit() {
        let near = |ms: f64| near_a_limit(&timing(10.0, 5.0, &[ms; 5]));
        assert!(near(560.0) && near(766.0) && near(900.0));
        assert!(!near(300.0) && !near(1500.0));
    }

    #[test]
    fn who_sent_the_stored_copy_decides_who_is_blamed() {
        assert_eq!(
            one(page(HOME, 1500.0, 1700.0, vec![label(Layer::Hosting, Answer::Hit)])).kind,
            Kind::HostingOverloaded
        );
        assert_eq!(one(page(HOME, 1500.0, 1700.0, vec![label(Layer::Cdn, Answer::Hit)])).kind, Kind::Unclear);
        let bypassed = vec![label(Layer::Cdn, Answer::Skipped), label(Layer::Hosting, Answer::Hit)];
        assert_eq!(one(page(HOME, 1500.0, 1700.0, bypassed)).kind, Kind::HostingOverloaded);
    }

    #[test]
    fn slow_then_fast_is_not_clear() {
        assert_eq!(one(page(HOME, 1500.0, 200.0, vec![])).sure, Some(Sure::NotClear));
    }

    #[test]
    fn distance_is_not_blamed_on_wordpress() {
        let mut p = page(HOME, 0.0, 0.0, vec![]);
        p.facts.put(&TIMING, timing(700.0, 230.0, &[380.0; 3]), A);
        p.facts.put(&TIMING_UNCACHED, timing(700.0, 230.0, &[390.0; 3]), A);
        let d = one(p);
        assert_eq!((d.kind, d.sure), (Kind::FarAway, Some(Sure::Likely)));
    }

    #[test]
    fn a_fast_stored_copy_can_hide_a_slow_wordpress() {
        let d = one(page(HOME, 80.0, 1600.0, vec![label(Layer::Hosting, Answer::Hit)]));
        assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Likely)));
    }

    #[test]
    fn a_fast_site_with_old_software_has_no_speed_cause() {
        let mut site = FactSet::default();
        site.put(&PHP_VERSION, "7.4.3".into(), Source::Dashboard);
        site.put(&PLUGINS_ACTIVE, 40, Source::Dashboard);
        site.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
        let d = run(vec![page(HOME, 80.0, 120.0, vec![])], site);
        assert_eq!((d.kind, d.sure), (Kind::NoSpeedProblem, None));
        assert!(d.fixes.iter().all(|f| f.group >= Group::WorthFixing));
        assert!(d.fixes.iter().any(|f| f.title.contains("PHP") && f.group == Group::Upkeep));
    }

    #[test]
    fn large_photos_on_a_fast_server_are_worth_fixing_not_the_cause() {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let photo = PageFile {
            name: "a.jpg".into(),
            kind: FileKind::Image,
            bytes: 6 << 20,
            own: true,
            keep_seconds: Some(31_536_000),
            could_save: None,
            unsure: false,
        };
        p.facts.put(&FILES, vec![photo], A);
        p.facts.put(&PAGE_BYTES, 6 << 20, A);
        let d = one(p);
        assert_eq!((d.kind, d.sure), (Kind::LargeFiles, None));
        assert!(d.fixes.iter().all(|f| f.group == Group::WorthFixing));
    }

    #[test]
    fn redirects_are_the_cause_when_they_outlast_the_page_or_tip_it_over() {
        let with = |redirect_ms: f64, server_ms: f64| {
            let mut p = page(HOME, 0.0, 200.0, vec![]);
            let s = Sample { redirect_ms, connect_ms: 50.0, trip_ms: 15.0, server_ms };
            p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
            p.facts.put(&REDIRECTS, 3, A);
            one(p).kind
        };
        assert_eq!(with(900.0, 200.0), Kind::Redirects);
        assert_ne!(with(300.0, 200.0), Kind::Redirects);
        // Neither is over its limit alone, but together they are.
        assert_eq!(with(500.0, 450.0), Kind::Redirects);
        assert_eq!(with(350.0, 480.0), Kind::Redirects);
        assert_ne!(with(500.0, 1900.0), Kind::Redirects);
    }

    #[test]
    fn wild_timings_are_not_clear_but_one_odd_visit_is_forgiven() {
        let with = |v: &[f64]| {
            let mut p = page(HOME, 100.0, 150.0, vec![]);
            p.facts.put(&TIMING, timing(50.0, 15.0, v), A);
            one(p).kind
        };
        assert_eq!(with(&[200.0, 1500.0, 3000.0]), Kind::Unclear);
        assert_eq!(with(&[100.0, 110.0, 105.0, 98.0, 2500.0]), Kind::NoSpeedProblem);
    }

    #[test]
    fn a_slow_cart_beside_a_fast_home_page_is_noticed_without_advising_a_cache() {
        let d = run(
            vec![page(HOME, 80.0, 90.0, vec![]), page("https://x.test/cart/", 1900.0, 1950.0, vec![])],
            FactSet::default(),
        );
        assert_eq!((d.kind, d.page), (Kind::SlowPrivatePage, 1));
        assert!(d.fixes.iter().all(|f| f.title != "Turn on page caching"));
    }

    #[test]
    fn a_blocked_page_gets_no_guess() {
        let p = PageFacts { url: HOME.into(), visit: Visit::Blocked("Code 403.".into()), facts: FactSet::default() };
        let d = one(p);
        assert_eq!((d.kind, d.sure, d.fixes.len()), (Kind::Blocked, None, 0));
    }

    #[test]
    fn google_names_the_part_that_takes_longest() {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let g = GoogleTest {
            mobile: true,
            score: Some(40),
            main_content_ms: Some(5200.0),
            parts: Some(MainContentParts { server: 200.0, load_delay: 3500.0, load: 1000.0, render_delay: 500.0 }),
            ..Default::default()
        };
        p.facts.put(&GOOGLE, g, Source::Google);
        assert_eq!(one(p.clone()).sure, Some(Sure::Possible));
        p.facts.put(&MAIN_IMAGE_LATE, true, A);
        let d = one(p);
        assert_eq!((d.kind, d.sure), (Kind::HeavyPage, Some(Sure::Likely)));
    }

    #[test]
    fn slow_for_visitors_without_a_reason_still_gives_a_first_step() {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let v = VisitorData { page_level: true, main_content_ms: Some(4200.0), ..Default::default() };
        p.facts.put(&VISITORS, v, Source::Google);
        let d = one(p);
        assert_eq!(d.sure, Some(Sure::NotClear));
        assert_eq!(d.fixes[0].title, "Find out what delays the main content");
    }

    #[test]
    fn a_split_that_does_not_add_up_is_not_trusted() {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        p.facts.put(&BLOCKING_SCRIPTS, 4, A);
        let mut g = GoogleTest { mobile: true, main_content_ms: Some(7000.0), ..Default::default() };
        // The split Google saw on its fast connection adds up to 0.2 s, not 7.
        g.parts = Some(MainContentParts { server: 50.0, load_delay: 20.0, load: 10.0, render_delay: 90.0 });
        p.facts.put(&GOOGLE, g.clone(), Source::Google);
        let d = one(p.clone());
        assert_eq!((d.kind, d.sure), (Kind::HeavyPage, Some(Sure::NotClear)));
        assert!(d.summary.contains("Google didn't say which part"));
        // Even when the server is the largest of parts that don't add up, it isn't named.
        g.parts = Some(MainContentParts { server: 500.0, load_delay: 60.0, load: 70.0, render_delay: 70.0 });
        p.facts.put(&GOOGLE, g.clone(), Source::Google);
        assert!(!one(p.clone()).headline.contains("server"));
        g.savings.load = 2250.0;
        g.image_savings = Some(1_500_000);
        p.facts.put(&GOOGLE, g, Source::Google);
        let d = one(p);
        assert_eq!(d.sure, Some(Sure::Likely));
        assert!(d.headline.contains("images"));
        assert!(d.summary.contains("Google estimates") && !d.summary.contains("largest part"));
    }
    #[test]
    fn a_redirect_is_named_even_when_distance_is_the_larger_part() {
        let mut p = page(HOME, 0.0, 0.0, vec![]);
        let s = Sample { redirect_ms: 1250.0, connect_ms: 900.0, trip_ms: 220.0, server_ms: 450.0 };
        p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
        p.facts.put(&REDIRECTS, 1, A);
        let facts = Facts { site: FactSet::default(), pages: vec![p.clone()] };
        let named = |f: &Facts| {
            let all = checks::run(f, date(2026, 12, 25));
            all.iter().find(|r| r.id == "redirects").unwrap().status
        };
        assert_eq!(named(&facts), Status::Good, "the page is slow by itself here");
        let mut quick = facts.clone();
        let s = Sample { redirect_ms: 900.0, connect_ms: 50.0, trip_ms: 15.0, server_ms: 100.0 };
        quick.pages[0].facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
        assert_eq!(named(&quick), Status::Problem);
        let d = one(p);
        assert_eq!(d.kind, Kind::FarAway);
        assert!(d.summary.contains("A redirect takes 1.2 seconds"), "{}", d.summary);
        assert!(d.fixes.iter().any(|f| f.title == "Send visitors straight to the page"));
    }

    #[test]
    fn passing_only_the_servers_own_limit_is_said_with_that_number() {
        let d = one(page(HOME, 660.0, 680.0, vec![]));
        assert_eq!((d.kind, d.sure), (Kind::NoPageCache, Some(Sure::Possible)));
        assert!(d.summary.contains("The server takes 0.7 seconds to answer, and 0.6 seconds or less is good"));
        assert!(!d.summary.contains("most likely"));
        assert!(d.fixes.iter().all(|f| f.group != Group::LikelyCause));
        assert_eq!(against(612.0, 600.0), "0.62 seconds");
    }

    #[test]
    fn wordpress_is_not_blamed_when_it_was_not_seen() {
        let mut p = page(HOME, 1500.0, 1600.0, vec![]);
        p.facts.put(&WORDPRESS_SEEN, false, A);
        let d = one(p);
        assert!(d.fixes[0].why.starts_with("The website builds"), "{}", d.fixes[0].why);
    }

    #[test]
    fn timing_alone_is_not_called_a_stored_copy() {
        let d = one(page(HOME, 80.0, 1600.0, vec![]));
        assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Possible)));
        assert!(!d.summary.contains("stored copy") && d.summary.contains("only evidence"));
    }

    #[test]
    fn a_week_of_browser_cache_ranks_below_large_images() {
        let titles = |keep: Option<u64>| {
            let photo = PageFile {
                name: "a.jpg".into(),
                kind: FileKind::Image,
                bytes: 1 << 20,
                own: true,
                keep_seconds: keep,
                could_save: None,
                unsure: false,
            };
            let mut p = page(HOME, 80.0, 90.0, vec![]);
            p.facts.put(&FILES, vec![photo], A);
            p.facts.put(&PAGE_BYTES, 1 << 20, A);
            one(p).fixes.into_iter().map(|f| f.title).collect::<Vec<_>>()
        };
        assert_eq!(titles(Some(7 * 86_400)), ["Shrink one large image", checks::KEEP_LONGER]);
        assert_eq!(titles(None), ["Let browsers keep images, styles and scripts", "Shrink one large image"]);
    }

    #[test]
    fn large_images_are_the_job_when_they_are_the_weight() {
        let photo = |n: u64| PageFile {
            name: "a.jpg".into(),
            kind: FileKind::Image,
            bytes: n,
            own: true,
            keep_seconds: Some(31_536_000),
            could_save: None,
            unsure: false,
        };
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        p.facts.put(&FILES, vec![photo(6 << 20)], A);
        p.facts.put(&PAGE_BYTES, 7 << 20, A);
        assert!(one(p).fixes.iter().all(|f| f.title != "Make the page lighter"));
    }
}
