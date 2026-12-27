//! Sentences about single visits that were far slower than the rest, which a middle time hides.

use crate::checks::{capital, number_word};
use crate::facts::*;
use crate::text::{list, seconds, seconds_long};

/// Longer than this is far from the middle.
fn far(middle: f64) -> f64 {
    (middle * 2.0).max(1000.0)
}

/// Our very first visit, when it was far slower than both kinds of visits after it. It comes before
/// the counted ones, so without this nobody would hear about it.
pub fn slow_first_visit(f: &FactSet) -> Option<f64> {
    let first = f.get(&FIRST_VISIT)?;
    let normal = f.get(&TIMING)?.middle(|s| s.server_ms);
    let built = f.uncached().map_or(0.0, |u| u.middle(|s| s.server_ms));
    (first.server_ms > far(normal.max(built))).then_some(first.server_ms)
}

pub fn first_visit(f: &FactSet) -> Option<String> {
    let first = slow_first_visit(f)?;
    Some(format!(
        " On our very first visit the server took {} to answer, and later about {}. That can happen when the server or a cache has to start up again after a quiet time, and then the first visitor waits. One visit doesn't prove it, so test again after a quiet hour.",
        seconds_long(first),
        seconds_long(f.get(&TIMING)?.middle(|s| s.server_ms))
    ))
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
pub fn first_build(f: &FactSet) -> Option<String> {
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
pub fn rare_slow_visits(f: &FactSet) -> Option<String> {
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
