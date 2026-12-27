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

#[cfg(test)]
mod tests {
    use super::*;

    /// Visits with these server times, each after a connection of 100 ms.
    fn visits(server: &[f64]) -> Timing {
        let sample = |ms: &f64| Sample { connect_ms: 100.0, server_ms: *ms, ..Default::default() };
        Timing { samples: server.iter().map(sample).collect() }
    }

    /// Visits whose first part takes 0.2 seconds, and the rest these times.
    fn endings(body: &[f64]) -> Timing {
        let sample = |ms: &f64| Sample { connect_ms: 100.0, server_ms: 100.0, body_ms: *ms, ..Default::default() };
        Timing { samples: body.iter().map(sample).collect() }
    }

    #[test]
    fn slow_means_past_either_limit() {
        assert!(!slow(790.0, 590.0));
        assert!(slow(810.0, 100.0));
        assert!(slow(700.0, 610.0));
        assert!(is_slow(&visits(&[610.0; 3])) && !is_slow(&visits(&[590.0; 3])));
    }

    #[test]
    fn clearly_slow_needs_a_quarter_over_the_limit_on_three_visits_in_four() {
        assert!(!clearly_slow(&visits(&[740.0; 4])));
        assert!(clearly_slow(&visits(&[760.0; 4])));
        assert!(clearly_slow(&visits(&[500.0, 900.0, 900.0, 900.0])));
        assert!(!clearly_slow(&visits(&[500.0, 500.0, 900.0, 900.0, 900.0])));
        // By the whole wait alone: a server inside its limit, behind a slow connection.
        let mut far = visits(&[500.0; 4]);
        far.samples.iter_mut().for_each(|s| s.connect_ms = 520.0);
        assert!(clearly_slow(&far));
        far.samples.iter_mut().for_each(|s| s.connect_ms = 480.0);
        assert!(!clearly_slow(&far));
    }

    #[test]
    fn often_slow_needs_two_visits_and_a_quarter_of_them() {
        assert!(!often_slow(&visits(&[200.0, 200.0, 2000.0])), "one visit can be chance");
        assert!(often_slow(&visits(&[200.0, 200.0, 2000.0, 2000.0])));
        assert!(often_slow(&visits(&[200.0, 200.0, 200.0, 200.0, 200.0, 200.0, 2000.0, 2000.0])));
        assert!(!often_slow(&visits(&[200.0, 200.0, 200.0, 200.0, 200.0, 200.0, 200.0, 2000.0, 2000.0])));
        assert!(!often_slow(&visits(&[740.0; 4])) && often_slow(&visits(&[760.0; 4])));
        // By the whole wait alone: a server inside its limit, behind a slow connection.
        let mut far = visits(&[500.0; 4]);
        far.samples.iter_mut().for_each(|s| s.connect_ms = 520.0);
        assert!(often_slow(&far));
    }

    #[test]
    fn a_late_end_needs_both_a_long_wait_and_a_slow_rest() {
        assert!(!arrives_slowly(&endings(&[1500.0; 4])), "1.7 seconds in all");
        assert!(arrives_slowly(&endings(&[1700.0; 4])), "1.9 seconds in all");
        // The start took the time, and the rest came quickly.
        let mut slow_start = visits(&[1500.0; 4]);
        slow_start.samples.iter_mut().for_each(|s| s.body_ms = 900.0);
        assert!(!arrives_slowly(&slow_start));
        assert!(arrives_slowly(&endings(&[100.0, 2000.0, 2000.0, 2000.0])));
        assert!(!arrives_slowly(&endings(&[100.0, 100.0, 2000.0, 2000.0, 2000.0])));
    }

    #[test]
    fn more_visits_help_only_near_a_limit() {
        // By the server's limit of 600: from 540 to 960.
        assert!(!near_a_limit(&visits(&[530.0; 3])) && near_a_limit(&visits(&[550.0; 3])));
        assert!(near_a_limit(&visits(&[950.0; 3])) && !near_a_limit(&visits(&[970.0; 3])));
        // By the wait's limit of 800, when the server is quick.
        let mut far = visits(&[100.0; 3]);
        far.samples.iter_mut().for_each(|s| s.connect_ms = 640.0);
        assert!(near_a_limit(&far));
        far.samples.iter_mut().for_each(|s| s.connect_ms = 600.0);
        assert!(!near_a_limit(&far));
    }

    #[test]
    fn visits_vary_when_the_spread_is_large_beside_the_middle() {
        assert!(!varies(&visits(&[])) && !varies(&visits(&[100.0; 3])));
        assert!(!varies(&visits(&[50.0, 60.0, 340.0])), "0.3 seconds is never much");
        assert!(varies(&visits(&[50.0, 100.0, 400.0])));
        assert!(!varies(&visits(&[1400.0, 2000.0, 2600.0])), "slow either way");
        assert!(varies(&visits(&[500.0, 800.0, 1100.0])), "good on one visit and slow on another");
        assert!(!varies(&visits(&[600.0, 800.0, 950.0])), "the same, but close together");
    }

    #[test]
    fn one_odd_visit_in_four_is_forgiven_on_either_side() {
        assert!(!varies(&visits(&[100.0, 110.0, 120.0, 3000.0])));
        assert!(!varies(&visits(&[100.0, 3000.0, 3100.0, 3200.0])));
        assert!(varies(&visits(&[100.0, 110.0, 3000.0, 3100.0])));
        // What is left is compared with its own middle, not with its fastest visit.
        assert!(!varies(&visits(&[900.0, 1400.0, 1500.0, 1600.0, 9000.0])));
    }
}
