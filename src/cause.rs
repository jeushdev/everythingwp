//! Works out where the time goes, then looks for a setting that explains it.
//!
//! The order is an assumption drawn from Google's and WordPress's guides. A bad setting
//! alone never becomes the cause of a site that measures fast.

mod page;
mod server;
mod steady;
#[cfg(test)]
mod tests;
mod uncached;
mod visits;

use crate::checks::{self, CheckResult, Fix, Group, Status, fix};
use crate::facts::*;
use crate::text::{seconds, seconds_long};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use steady::varies;
pub use steady::{ARRIVAL_LIMIT, PAINT_LIMIT, SERVER_LIMIT, WAIT_LIMIT, arrives_slowly, is_slow, near_a_limit};
use url::Url;
pub use visits::slow_first_visit;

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
    /// The first part comes quickly, but the rest of the page trickles in.
    SlowToArrive,
    /// The page comes quickly, but one script or style file keeps it blank.
    HeldUp,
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
    let mut rest: Vec<&CheckResult> = results
        .iter()
        .filter(|r| r.status == Status::Problem)
        .filter(|r| !(covered && matches!(r.id.as_str(), "autoloaded-options" | "php-code-cache")))
        .filter(|r| !(r.id == "page-size" && facts_of(r, facts).is_some_and(images_are_the_weight)))
        .collect();
    rest.sort_by_key(|r| (r.fix.as_ref().map(|f| f.group), helps_least(r, facts)));
    let rest: Vec<&Fix> = rest.into_iter().filter_map(|r| r.fix.as_ref()).collect();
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

fn facts_of<'a>(r: &CheckResult, facts: &'a Facts) -> Option<&'a FactSet> {
    facts.pages.get(r.page?).map(|p| &p.facts)
}

/// Goes last within its group. The other repairs may already make the page lighter, and a longer
/// time for files that browsers already keep helps the least.
fn helps_least(r: &CheckResult, facts: &Facts) -> u8 {
    let kept = |f: &FactSet| f.get(&FILES).is_some_and(|files| checks::poorly_kept(&files).0.is_empty());
    match r.id.as_str() {
        "page-size" => 1,
        "browser-cache" if facts_of(r, facts).is_some_and(kept) => 2,
        _ => 0,
    }
}

/// Shrinking the large images would by itself bring the page under the limit.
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
fn builder(facts: &Facts) -> &'static str {
    if facts.wordpress() { "WordPress" } else { "the website" }
}

fn rank(k: Kind) -> u8 {
    match k {
        Kind::NoPageCache | Kind::HostingOverloaded | Kind::FarAway | Kind::Redirects => 8,
        Kind::SlowPrivatePage | Kind::SlowToArrive | Kind::HeldUp => 7,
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
        v.summary.extend(visits::first_visit(&page.facts));
        v.summary.extend(visits::first_build(&page.facts));
        v.summary.extend(visits::rare_slow_visits(&page.facts));
    }
    v
}

/// The questions, in order. The first one with an answer names the cause.
fn weigh(page: &PageFacts, facts: &Facts, today: Date) -> Verdict {
    let look = match Look::at(page, facts, today) {
        Ok(look) => look,
        Err(not_timed) => return not_timed,
    };
    look.too_uneven()
        .or_else(|| look.slow_visit())
        .or_else(|| look.slow_to_arrive())
        .or_else(|| look.held_up())
        .or_else(|| look.slow_without_cache())
        .unwrap_or_else(|| look.page_itself())
}

/// A page that loaded, with the middle times that every question needs.
struct Look<'a> {
    f: &'a FactSet,
    facts: &'a Facts,
    today: Date,
    /// "home page", "cart page" and so on.
    name: String,
    visits: Timing,
    /// The whole wait, and the part of it that goes on redirects.
    whole: f64,
    redirect: f64,
    /// The wait for the page itself, and the part of it that is the server's own answer.
    own: f64,
    server: f64,
}

impl<'a> Look<'a> {
    fn at(page: &'a PageFacts, facts: &'a Facts, today: Date) -> Result<Self, Verdict> {
        match &page.visit {
            Visit::Blocked(why) => {
                return Err(plain(
                    Kind::Blocked,
                    "The site turned the test away, so its speed wasn't measured",
                    format!(
                        "{why} This says nothing about how fast the site is for visitors. Ask whoever runs the firewall to let the test through, or run it from another connection."
                    ),
                ));
            }
            Visit::Failed(why) => {
                return Err(plain(
                    Kind::Failed,
                    "The page didn't load, so its speed wasn't measured",
                    format!("{why} Check the address in a browser, then run the audit again."),
                ));
            }
            Visit::Loaded => {}
        }
        let f = &page.facts;
        let Some(visits) = f.get(&TIMING) else {
            return Err(plain(Kind::Failed, "The page couldn't be timed", "Run the audit again.".into()));
        };
        let (own, server) = steady::times(&visits);
        Ok(Look {
            f,
            facts,
            today,
            name: page_name(&page.url),
            whole: visits.middle(Sample::whole_ms),
            redirect: visits.middle(|s| s.redirect_ms),
            own,
            server,
            visits,
        })
    }

    /// The wait next to the limit it passes.
    fn wait(&self) -> String {
        if self.whole > WAIT_LIMIT || self.server <= SERVER_LIMIT {
            format!(
                "Visitors wait {} before anything can appear, and 0.8 seconds or less is good.",
                against(self.whole, WAIT_LIMIT)
            )
        } else {
            format!(
                "The server takes {} to answer, and 0.6 seconds or less is good. The whole wait, {}, is still within its own limit of 0.8 seconds.",
                against(self.server, SERVER_LIMIT),
                seconds_long(self.whole)
            )
        }
    }

    fn too_uneven(&self) -> Option<Verdict> {
        if !varies(&self.visits) {
            return None;
        }
        let (low, high) = self.visits.range(Sample::whole_ms);
        Some(Verdict {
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
        })
    }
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
