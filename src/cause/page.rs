//! The server answers fast. Is the page itself the problem?

use super::{Kind, Look, PAINT_LIMIT, Sure, Verdict, again, plain};
use crate::checks::{self, Group, capital, fix, number_word};
use crate::facts::*;
use crate::text::{bytes, seconds_long};

/// Videos below this aren't worth a sentence in the summary. Our own limit.
const HEAVY_VIDEO: u64 = 2 * 1024 * 1024;

impl Look<'_> {
    /// Browsers wait for one slow script or style before they show anything.
    pub(super) fn held_up(&self) -> Option<Verdict> {
        let slow = checks::held_up(self.f)?;
        let sure = Sure::Likely;
        Some(Verdict {
            kind: Kind::HeldUp,
            sure: Some(sure),
            headline: format!("One slow file keeps your {} blank", self.name),
            summary: format!(
                "The page itself arrives in {}, which is good, but browsers show nothing until {} has arrived. {}. Something should be on screen within {} seconds.",
                seconds_long(self.own),
                slow.label(),
                if slow.arrived {
                    format!("That takes {}", seconds_long(slow.ms))
                } else {
                    format!("It hadn't arrived after {}", seconds_long(slow.ms))
                },
                PAINT_LIMIT / 1000.0
            ),
            reasons: vec![],
            fixes: vec![checks::slow_file_fix(&slow, sure.group())],
        })
    }

    pub(super) fn page_itself(&self) -> Verdict {
        let mut v = self.page_contents();
        if v.kind == Kind::NoSpeedProblem && super::slow_first_visit(self.f).is_some() {
            v.headline = "The first visit was slow, and the ones after it were fast".into();
        }
        if let Some((what, size)) = checks::own_start_videos(self.f).filter(|v| v.1 > HEAVY_VIDEO) {
            v.summary.push_str(&format!(
                " {} on this page, up to {} to download. People on slow connections or limited data feel that, and only a browser can tell how much of it a phone loads.",
                capital(&what),
                bytes(size)
            ));
        }
        if self.f.uncached().is_none() {
            v.summary.push(' ');
            v.summary.push_str(self.why_not_without_cache());
            if v.kind == Kind::NoSpeedProblem {
                v.headline = "Normal visits are fast, but the test without a cache failed".into();
            }
        }
        v
    }

    fn page_contents(&self) -> Verdict {
        let (f, own) = (self.f, self.own);
        let fast = format!("The first response arrives in {}, which is good.", seconds_long(own));
        if let Some(v) = heavy(f, &fast, &self.name, self.facts.wordpress()) {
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
}

/// Which of the four parts of the main content's time is the largest.
fn biggest(p: &MainContentParts) -> &'static str {
    let parts = [("server", p.server), ("delay", p.load_delay), ("load", p.load), ("render", p.render_delay)];
    parts.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or("server", |x| x.0)
}

const LARGEST: &str = "The largest part of that is";
const LOST: &str = "Google estimates that the most time is lost to";

/// Google says the main content shows late. Real visitors count for more than one lab test.
fn heavy(f: &FactSet, fast: &str, name: &str, wordpress: bool) -> Option<Verdict> {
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
            ("Stop scripts and styles from holding the page up", checks::unblock_how(wordpress)),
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
