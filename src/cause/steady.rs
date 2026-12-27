//! When times count as slow, and when visits differ too much to say.

use crate::facts::{Sample, Timing};

pub const WAIT_LIMIT: f64 = 800.0;
pub const SERVER_LIMIT: f64 = 600.0;
/// Until the whole page has arrived. Our own limit: Google wants something on screen by then.
pub const ARRIVAL_LIMIT: f64 = 1800.0;

/// Until something is on screen (Google's First Contentful Paint).
pub const PAINT_LIMIT: f64 = 1800.0;

pub fn slow(whole: f64, server: f64) -> bool {
    whole > WAIT_LIMIT || server > SERVER_LIMIT
}

/// How far past a limit the visits that skip the cache must be. Most visitors never see these
/// times, and they move by a tenth or so from one audit to the next.
pub const CLEARLY: f64 = 1.25;

/// The middle wait for a page, and the server's part of it.
pub fn times(t: &Timing) -> (f64, f64) {
    (t.middle(Sample::page_ms), t.middle(|s| s.server_ms))
}

pub fn is_slow(t: &Timing) -> bool {
    let (own, server) = times(t);
    slow(own, server)
}

/// Clearly past a limit in the middle, with at least three visits in four past it too.
pub fn clearly_slow(t: &Timing) -> bool {
    let (own, server) = times(t);
    let past = t.samples.iter().filter(|s| slow(s.page_ms(), s.server_ms)).count();
    slow(own / CLEARLY, server / CLEARLY) && past * 4 >= t.samples.len() * 3
}

/// Past a limit on at least a quarter of the visits, and on two or more. For visits that differ.
pub fn often_slow(t: &Timing) -> bool {
    let past = t.samples.iter().filter(|s| slow(s.page_ms() / CLEARLY, s.server_ms / CLEARLY)).count();
    past >= 2 && past * 4 >= t.samples.len()
}

/// The first part comes in time, but on three visits in four the rest keeps people waiting.
pub fn arrives_slowly(t: &Timing) -> bool {
    let late = |all: f64, rest: f64| all > ARRIVAL_LIMIT && rest > 1000.0;
    let past = t.samples.iter().filter(|s| late(s.arrival_ms(), s.body_ms)).count();
    late(t.middle(Sample::arrival_ms), t.middle(|s| s.body_ms)) && past * 4 >= t.samples.len() * 3
}

/// Whether a few more visits could change the answer.
pub fn near_a_limit(t: &Timing) -> bool {
    let (own, server) = times(t);
    let share = (own / WAIT_LIMIT).max(server / SERVER_LIMIT);
    (0.9..1.6).contains(&share)
}

/// Visits that disagree so much that the middle one means little. One odd visit out of
/// four or more is forgiven.
pub fn varies(t: &Timing) -> bool {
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
