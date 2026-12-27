//! The normal visit starts fast. Does the rest of the page follow, and is WordPress still slow
//! whenever the cache doesn't help?

use super::steady::{self, CLEARLY};
use super::{ARRIVAL_LIMIT, Kind, Look, SERVER_LIMIT, Sure, Verdict, WAIT_LIMIT, again, against, builder};
use crate::checks::fix;
use crate::facts::*;
use crate::text::{bytes, seconds, seconds_long};

/// A page's own code is rarely larger than this, so a larger one can be slow to send by itself.
const LONG_PAGE: u64 = 500 * 1024;

impl Look<'_> {
    /// The page begins to arrive in time, but its last part comes late.
    pub(super) fn slow_to_arrive(&self) -> Option<Verdict> {
        if !steady::arrives_slowly(&self.visits) {
            return None;
        }
        let all = seconds_long(self.visits.middle(Sample::arrival_ms));
        let size =
            self.f.get(&FILES).and_then(|files| files.iter().find(|x| x.kind == FileKind::Page).map(|x| x.bytes));
        let long = size.filter(|b| *b > LONG_PAGE);
        let who = builder(self.facts);
        let (reason, title, how) = match long {
            Some(b) => (
                format!("The page's own code is {} to download, without images or other files.", bytes(b)),
                "Make the page's own code smaller",
                "View the page's source. Look for the same block repeated many times, very long lists, or images pasted into the page as text.",
            ),
            None => (
                format!("The page isn't large, so {who} or the hosting is probably still working while it sends it."),
                "Find out why the page arrives slowly",
                "A page cache sends a finished copy in one go, so check that one is on and covers this page. If it is, send the host the times in this report.",
            ),
        };
        let sure = Sure::Possible;
        Some(Verdict {
            kind: Kind::SlowToArrive,
            sure: Some(sure),
            headline: format!("Your {} starts fast but takes long to finish", self.name),
            summary: format!(
                "The first response arrives in {}, which is good, but the whole page has only arrived after {all}. We count {} seconds or less as good. {reason} A slow connection where we tested can cause this too.",
                seconds_long(self.own),
                ARRIVAL_LIMIT / 1000.0,
            ),
            reasons: vec![],
            fixes: vec![fix(
                sure.group(),
                title,
                format!("Visitors wait {all} for the end of the page. {reason}"),
                how,
                "One to two hours",
            )],
        })
    }

    /// Whether building the page is slow, which a stored copy hides from most visitors.
    pub(super) fn slow_without_cache(&self) -> Option<Verdict> {
        let u = self.f.uncached()?;
        let uneven = steady::varies(&u);
        if steady::clearly_slow(&u) || steady::arrives_slowly(&u) {
            Some(self.slow_to_build(&u, uneven))
        } else if uneven && steady::often_slow(&u) {
            Some(sometimes_slow_to_build(&u))
        } else if steady::is_slow(&u) {
            Some(self.nearly_slow_to_build(&u))
        } else {
            None
        }
    }

    fn slow_to_build(&self, u: &Timing, uneven: bool) -> Verdict {
        let (own, server) = steady::times(u);
        let first_part = steady::is_slow(u);
        let takes = if first_part { own } else { u.middle(Sample::arrival_ms) };
        let mut limit = if !first_part {
            format!(
                "The first part comes in time, but we count {} seconds or less for all of it as good.",
                ARRIVAL_LIMIT / 1000.0
            )
        } else if own > WAIT_LIMIT {
            "0.8 seconds or less is good.".to_string()
        } else {
            format!("The server's part of that is {}, and 0.6 seconds or less is good.", seconds_long(server))
        };
        if uneven {
            let (low, high) = u.range(if first_part { Sample::page_ms } else { Sample::arrival_ms });
            limit.push_str(&format!(
                " Those visits ranged from {} to {}, so the usual time is uncertain.",
                seconds(low).trim_end_matches(" s"),
                seconds_long(high)
            ));
        }
        let stored = self.f.get(&CACHE).unwrap_or_default().hit().is_some();
        let (normal, takes_long) = (seconds_long(self.own), seconds_long(takes));
        let (reasons, underneath) = self.find_out_why(takes, true);
        let (headline, summary) = if stored {
            (
                "Most visitors get a fast page, but building it is slow",
                format!(
                    "A stored copy of the {} arrives in {normal}. When {} has to build it, visitors wait {takes_long}. {limit} That can affect shopping carts, logged-in people and the first visit after a change.",
                    self.name,
                    builder(self.facts),
                ),
            )
        } else {
            (
                "Most visitors seem to get a fast page, but building it looks slow",
                format!(
                    "The {} normally arrives in {normal}. With an extra tag that makes most caches step aside, it takes {takes_long}. {limit} The site doesn't say it uses a cache, so the difference in time is our only evidence. If we're right, shopping carts, logged-in people and the first visit after a change can get the slow page.",
                    self.name,
                ),
            )
        };
        Verdict {
            kind: Kind::SlowUncached,
            sure: Some(if stored && !uneven { Sure::Likely } else { Sure::Possible }),
            headline: headline.into(),
            summary,
            reasons,
            fixes: vec![underneath],
        }
    }

    /// Past a limit, but by too little or on too few visits to call it a problem.
    fn nearly_slow_to_build(&self, u: &Timing) -> Verdict {
        let (own, server) = steady::times(u);
        let mut v = self.page_itself();
        let (what, ms, limit) = if server > SERVER_LIMIT {
            ("the server takes", server, SERVER_LIMIT)
        } else {
            ("the wait is", own, WAIT_LIMIT)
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
        v
    }

    /// Why there is no time without a cache, and what that leaves open.
    pub(super) fn why_not_without_cache(&self) -> &'static str {
        if self.f.get(&CACHE).is_some_and(|c| c.skip_failed) {
            "The cache also answered the visits meant to skip it, so we can't say how fast the page is for logged-in people, shopping carts or the first visit after a change."
        } else {
            "The site didn't answer the visits that skip its cache, so we can't say how fast the page is for logged-in people, shopping carts or the first visit after a change."
        }
    }
}

fn sometimes_slow_to_build(u: &Timing) -> Verdict {
    let (low, high) = u.range(Sample::page_ms);
    Verdict {
        kind: Kind::Unclear,
        sure: Some(Sure::NotClear),
        headline: "Building the page is slow on some visits and fast on others".into(),
        summary: format!(
            "Normal visits are fast. Visits that skip the cache took between {} and {}, and 0.8 seconds or less is good. A busy server can cause that, so run the audit again at another time.",
            seconds_long(low),
            seconds_long(high)
        ),
        reasons: vec![],
        fixes: vec![again("Visits that skip the cache varied too much to compare.")],
    }
}
