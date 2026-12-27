//! What two audits of one site must say about each other.

mod lines;
mod pages;

use super::*;

fn timing_of(ms: &[f64]) -> Timing {
    Timing { samples: ms.iter().map(|m| Sample { server_ms: *m, ..Default::default() }).collect() }
}

/// A large image that browsers keep for years.
fn photo() -> PageFile {
    PageFile {
        name: "a".into(),
        kind: FileKind::Image,
        bytes: 700 << 10,
        own: true,
        keep_seconds: Some(99_999_999),
        fresh_keep_seconds: None,
        could_save: None,
        unsure: false,
    }
}

fn audit(ms: &[f64], images: usize, at: &str) -> Audit {
    let mut f = FactSet::default();
    f.put(&TIMING, timing_of(ms), Source::Address);
    f.put(&FILES, vec![photo(); images], Source::Address);
    f.put(&PAGE_BYTES, 50_000 + images as u64 * (700 << 10), Source::Address);
    let page = PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts: f };
    let facts = Facts { pages: vec![page], ..Default::default() };
    let mut a = Audit::new("x.test".into(), Some("Manila".into()), facts, vec![], vec![]);
    a.made = at.parse().unwrap();
    a
}
const DAY1: &str = "2026-12-01T10:00:00+08:00[Asia/Manila]";
const DAY2: &str = "2026-12-02T10:00:00+08:00[Asia/Manila]";

#[test]
fn normal_wobble_is_not_a_change() {
    let c = compare(&audit(&[700.0, 790.0, 900.0], 2, DAY1), &audit(&[720.0, 830.0, 880.0], 2, DAY2)).unwrap();
    assert_eq!(c.headline, "Nothing clearly changed");
}

#[test]
fn one_fix_is_one_improvement_in_either_order() {
    let (old, new) = (audit(&[200.0; 3], 3, DAY1), audit(&[210.0; 3], 0, DAY2));
    for c in [compare(&old, &new).unwrap(), compare(&new, &old).unwrap()] {
        assert_eq!((c.number(Change::Better), c.number(Change::Worse)), (1, 0), "{:?}", c.lines);
    }
    let c = compare(&old, &audit(&[200.0; 3], 1, DAY2)).unwrap();
    assert_eq!(c.number(Change::Better), 1, "fewer large images is better even if some remain");
}

#[test]
fn a_blocked_test_is_never_no_change() {
    let blocked = |at: &str| {
        let visit = Visit::Blocked("Code 403.".into());
        let page = PageFacts { url: "https://x.test/".into(), visit, facts: FactSet::default() };
        let facts = Facts { pages: vec![page], ..Default::default() };
        let mut a = Audit::new("x.test".into(), Some("Manila".into()), facts, vec![], vec![]);
        a.made = at.parse().unwrap();
        a
    };
    let c = compare(&audit(&[200.0; 3], 0, DAY1), &blocked(DAY2)).unwrap();
    assert_eq!(c.headline, "These audits can't be compared, because the site turned the second test away");
    assert!(!c.comparable && c.lines.iter().all(|l| l.page.is_none()));
    let c = compare(&blocked(DAY1), &audit(&[200.0; 3], 0, DAY2)).unwrap();
    assert!(c.headline.ends_with("the first test away"));
}

#[test]
fn one_repair_counts_once() {
    let with_cache = |ms: f64, skip: f64, labels: Vec<CacheLabel>, at: &str| {
        let mut a = audit(&[ms; 3], 0, at);
        let f = &mut a.facts.pages[0].facts;
        f.put(&TIMING_UNCACHED, timing_of(&[skip; 3]), Source::Address);
        f.put(&CACHE, CacheSeen { labels, ..Default::default() }, Source::Address);
        let mut b = Audit::new("x.test".into(), Some("Manila".into()), a.facts, vec![], vec![]);
        b.made = a.made;
        b
    };
    let old = with_cache(1800.0, 1850.0, vec![], DAY1);
    // The slowness itself was repaired, and there is still no cache.
    let c = compare(&old, &with_cache(100.0, 110.0, vec![], DAY2)).unwrap();
    assert_eq!(c.headline, "1 thing got better and nothing got worse", "{:?}", c.lines);
    assert!(c.all(Change::Better).all(|l| l.check != "page-cache"));
    // Only a cache was added.
    let hit = CacheLabel { layer: Layer::Hosting, name: "the hosting".into(), answer: Answer::Hit };
    let c = compare(&old, &with_cache(60.0, 1850.0, vec![hit], DAY2)).unwrap();
    assert_eq!(c.headline, "1 thing got better and nothing got worse", "{:?}", c.lines);
}

#[test]
fn a_real_speed_up_is_seen() {
    let c = compare(&audit(&[2400.0, 2500.0, 2600.0], 0, DAY1), &audit(&[180.0, 200.0, 220.0], 0, DAY2)).unwrap();
    assert_eq!(c.speed[0].change, Change::Better);
}

#[test]
fn different_sites_are_refused() {
    let mut other = audit(&[200.0; 3], 0, DAY2);
    other.site = "y.test".into();
    assert!(compare(&audit(&[200.0; 3], 0, DAY1), &other).is_err());
}
