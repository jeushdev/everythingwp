//! The first response, the page cache, redirects and Google's score.

use super::{Group, Out, Status, fix};
use crate::cause::{self, SERVER_LIMIT, WAIT_LIMIT};
use crate::facts::*;
use crate::text::{capital, number_word, seconds};

pub(super) fn server_response(f: &FactSet) -> Option<Out> {
    let t = f.get(&TIMING)?;
    let whole = t.middle(Sample::whole_ms);
    let server = t.middle(|s| s.server_ms);
    let (low, high) = t.range(Sample::whole_ms);
    let late = cause::arrives_slowly(&t);
    let slow = whole > WAIT_LIMIT || server > SERVER_LIMIT || late;
    let note = format!(
        "Middle of {} visits, which ranged from {} to {}. Redirects took {}, connecting {}, the server's own answer {}, and the rest of the page {}.",
        t.samples.len(),
        seconds(low),
        seconds(high),
        seconds(t.middle(|s| s.redirect_ms)),
        seconds(t.middle(|s| s.connect_ms)),
        seconds(server),
        seconds(t.middle(|s| s.body_ms))
    );
    let mut value = format!("{} whole wait, {} of it the server's own answer", seconds(whole), seconds(server));
    if late {
        value.push_str(&format!(". The end of the page arrives after {}", seconds(t.middle(Sample::arrival_ms))));
    }
    Some(Out::new(if slow { Status::Problem } else { Status::Good }, value).note(note).from(f, &TIMING))
}

pub(super) fn page_cache(f: &FactSet, site: &FactSet) -> Option<Out> {
    let Some(c) = f.get(&CACHE) else {
        // WordPress can mistake a file version tag for a cache, so its word alone isn't proof.
        let status = site.get(&CACHE_STATUS)?;
        let value = match status {
            Health::Good => "WordPress's own test raised no warning, but we couldn't confirm a cache",
            _ => "WordPress's own test suggests a page cache, but we couldn't confirm that one is missing",
        };
        return Some(Out::new(Status::Info, value).from(site, &CACHE_STATUS));
    };
    if f.get(&PRIVATE_PAGE) == Some(true) && !c.working() {
        return Some(
            Out::new(Status::Info, "Not used here, which is right for a cart or account page").from(f, &CACHE),
        );
    }
    let out = if let Some(hit) = c.hit() {
        Out::new(Status::Good, format!("Working. The copy came from {}", hit.name))
    } else if c.faster {
        Out::new(Status::Good, "Working. Normal visits are clearly faster than ones that skip the cache")
    } else {
        let slow = f.get(&TIMING).is_some_and(|t| cause::is_slow(&t));
        let there = c.labels.iter().find(|l| l.layer == Layer::Hosting).or(c.labels.first());
        let mut value = match there {
            Some(l) => format!("{} has a cache, but it didn't store this page", capital(&l.name)),
            None => "None found".into(),
        };
        if !slow {
            value.push_str(match cause::slow_first_visit(f) {
                Some(_) => ". Our first visit was slow, and later ones were fast without it",
                None => ". The page is fast without it",
            });
        }
        Out::new(if slow { Status::Problem } else { Status::Info }, value)
    };
    Some(out.from(f, &CACHE))
}

/// The part of a slow wait from which a redirect is worth removing.
pub const REDIRECT_SHARE: f64 = 0.15;

pub(super) fn redirects(f: &FactSet) -> Option<Out> {
    let n = f.get(&REDIRECTS)? as usize;
    let t = f.get(&TIMING).unwrap_or_default();
    let (lost, whole) = (t.middle(|s| s.redirect_ms), t.middle(Sample::whole_ms));
    // One redirect is normal, unless the wait is too long and it takes a noticeable part of that.
    let costly = n == 1 && whole > WAIT_LIMIT && (lost > whole * REDIRECT_SHARE || !cause::is_slow(&t));
    let out = if n >= 2 || costly {
        Out::new(Status::Problem, format!("{n} before the page, taking {}", seconds(lost))).fix(fix(
            Group::WorthFixing,
            "Send visitors straight to the page",
            format!(
                "Visitors are redirected {} before the page loads, which adds {}.",
                if n == 1 { "once".into() } else { format!("{} times", number_word(n)) },
                seconds(lost)
            ),
            "Point menus, adverts and old addresses straight at the final one. Where the redirects are set up, such as the hosting panel, replace each chain with a single redirect.",
            "Under an hour",
        ))
    } else {
        Out::new(Status::Good, if n == 0 { "None" } else { "One" })
    };
    Some(out.from(f, &REDIRECTS))
}

pub(super) fn google(f: &FactSet) -> Option<Out> {
    let g = f.get(&GOOGLE)?;
    let score = g.score?;
    let device = if g.mobile { "mobile" } else { "desktop" };
    let out = Out::new(
        if score >= 90 {
            Status::Good
        } else if score >= 50 {
            Status::Info
        } else {
            Status::Problem
        },
        format!("{score} out of 100 on {device}"),
    );
    let out = if score < 50 {
        out.fix(fix(
            Group::WorthFixing,
            "Work through Google's speed results",
            format!("Google's {device} test gave this page {score} out of 100. Below 50 is poor."),
            "Fix the items above first, because they usually raise this score. Then run the audit again.",
            "Depends on the items above",
        ))
    } else {
        out
    };
    Some(out.note(format!("One test in Google's lab, run with Lighthouse {}.", g.lighthouse)).from(f, &GOOGLE))
}
