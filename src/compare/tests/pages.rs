//! Which audits and pages are put side by side, and what is said around them.

use super::*;

fn page(url: &str, visit: Visit, ms: f64) -> PageFacts {
    let mut facts = FactSet::default();
    if visit == Visit::Loaded {
        facts.put(&TIMING, timing_of(&[ms; 3]), Source::Address);
        facts.put(&REDIRECTS, 0, Source::Address);
    }
    PageFacts { url: url.into(), visit, facts }
}

fn audit_of(pages: Vec<PageFacts>, at: &str) -> Audit {
    let facts = Facts { pages, ..Default::default() };
    let mut a = Audit::new("x.test".into(), Some("Manila".into()), facts, vec![], vec![]);
    a.made = at.parse().unwrap();
    a
}

const OK: Visit = Visit::Loaded;

#[test]
fn a_page_is_found_again_under_its_other_names() {
    let same = |x: &str, y: &str| {
        let c = compare(&audit_of(vec![page(x, OK, 100.0)], DAY1), &audit_of(vec![page(y, OK, 100.0)], DAY2));
        c.is_ok()
    };
    assert!(same("http://x.test/shop", "https://www.x.test/shop/"));
    assert!(!same("https://x.test/shop/", "https://x.test/"));
    assert!(!same("https://x.test/shop/", "https://x.test/shop/cart/"));
    assert_eq!((key("https://www.x.test/a/"), bare("www.x.test")), ("x.test/a".into(), "x.test"));
}

#[test]
fn the_site_may_have_www_in_one_of_the_audits() {
    let mut other = audit(&[200.0; 3], 0, DAY2);
    other.site = "www.x.test".into();
    assert!(compare(&audit(&[200.0; 3], 0, DAY1), &other).is_ok());
}

#[test]
fn what_differs_between_the_audits_themselves_is_noted() {
    let notes = |change: &dyn Fn(&mut Audit)| {
        let mut b = audit(&[200.0; 3], 0, DAY2);
        change(&mut b);
        compare(&audit(&[200.0; 3], 0, DAY1), &b).unwrap().notes
    };
    assert!(notes(&|_| {}).is_empty());
    let place = notes(&|b| b.from = "Cebu".into());
    assert_eq!(place, ["The audits were made from different places (Manila and Cebu), which can change the times."]);
    let proxy = notes(&|b| b.proxied = !b.proxied);
    assert!(proxy.len() == 1 && proxy[0].contains("through a proxy"), "{proxy:?}");
    let version = notes(&|b| b.version = "9.9.9".into());
    assert!(version.len() == 1 && version[0].contains("different versions of everythingwp"), "{version:?}");
}

#[test]
fn only_pages_of_both_audits_are_compared() {
    let one = || audit_of(vec![page("https://x.test/", OK, 2000.0)], DAY1);
    let two = |at: &str| audit_of(vec![page("https://x.test/a/", OK, 100.0), page("https://x.test/", OK, 100.0)], at);
    let note = "Only pages tested both times are compared.";
    let c = compare(&one(), &two(DAY2)).unwrap();
    assert_eq!((c.notes.as_slice(), c.speed.len()), (&[note.to_string()][..], 1));
    assert_eq!(c.speed[0].change, Change::Better);
    assert!(c.lines.iter().all(|l| l.page.is_none() && l.change != Change::NewlyChecked), "{:?}", c.lines);
    let mut later = one();
    later.made = DAY2.parse().unwrap();
    assert_eq!(compare(&two(DAY1), &later).unwrap().notes, [note]);
    let c = compare(&two(DAY1), &two(DAY2)).unwrap();
    assert_eq!((c.notes.len(), c.speed.len()), (0, 2));
    assert!(c.lines.iter().any(|l| l.page.is_some()), "with several pages, each line names its own");
}

#[test]
fn pages_that_did_not_load_are_left_out_and_named() {
    let blocked = || Visit::Blocked("Code 403.".into());
    let failed = || Visit::Failed("No answer.".into());
    let pair = |x: Visit, y: Visit| {
        let with = |v: Visit, ms: f64, at: &str| {
            audit_of(vec![page("https://x.test/", OK, ms), page("https://x.test/a/", v, ms)], at)
        };
        compare(&with(x, 2000.0, DAY1), &with(y, 100.0, DAY2)).unwrap()
    };
    let c = pair(blocked(), OK);
    assert!(c.comparable && c.speed.len() == 1);
    assert_eq!(c.headline, "1 thing got better and nothing got worse, on the pages that loaded both times");
    assert!(c.notes[0].ends_with("isn't compared, because the site turned the first test away."), "{:?}", c.notes);
    let why = |x: Visit, y: Visit| pair(x, y).notes.remove(0);
    assert!(why(OK, failed()).contains("because the page didn't load in the second test."));
    assert!(why(failed(), failed()).contains("because the page didn't load in both tests."));

    let single = |v: Visit, at: &str| audit_of(vec![page("https://x.test/", v, 100.0)], at);
    let c = compare(&single(failed(), DAY1), &single(OK, DAY2)).unwrap();
    assert!(!c.comparable && c.speed.is_empty());
    assert_eq!(c.notes, ["Run the audit again once the site lets the test through, then compare."]);
}

#[test]
fn a_late_end_of_the_page_gets_its_own_line() {
    let with = |body_ms: f64, at: &str| {
        let mut p = page("https://x.test/", OK, 100.0);
        let s = Sample { server_ms: 100.0, body_ms, ..Default::default() };
        p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, Source::Address);
        audit_of(vec![p], at)
    };
    let lines = |x: f64, y: f64| {
        let c = compare(&with(x, DAY1), &with(y, DAY2)).unwrap();
        c.speed.iter().map(|s| (s.what, s.change)).collect::<Vec<_>>()
    };
    let normal = ("Normal visit", Change::Same);
    let end = |change| ("Until the whole page has arrived", change);
    assert_eq!(lines(3000.0, 50.0), [normal, end(Change::Better)]);
    assert_eq!(lines(50.0, 3000.0), [normal, end(Change::Worse)]);
    assert_eq!(lines(50.0, 60.0), [normal]);
    assert_eq!((lines(0.0, 3000.0), lines(3000.0, 0.0)), (vec![normal], vec![normal]), "one audit didn't time it");
}

#[test]
fn checks_that_only_one_audit_has_are_told_apart_from_changes() {
    let https = |f: &mut FactSet| {
        let said = SecurityResult { test: "https_status".into(), status: Health::Good };
        f.put(&SECURITY, vec![said], Source::Dashboard);
    };
    let with = |security: bool, at: &str| {
        let mut facts = Facts { pages: vec![page("https://x.test/", OK, 100.0)], ..Default::default() };
        if security {
            https(&mut facts.site);
        }
        let mut a = Audit::new("x.test".into(), Some("Manila".into()), facts, vec![], vec![]);
        a.made = at.parse().unwrap();
        a
    };
    let line = |x: bool, y: bool| {
        let c = compare(&with(x, DAY1), &with(y, DAY2)).unwrap();
        assert_eq!(c.headline, "Nothing clearly changed");
        let l = c.lines.into_iter().find(|l| l.check == "security-https-status").unwrap();
        (l.change, l.before, l.after)
    };
    assert_eq!(line(false, true), (Change::NewlyChecked, "Not checked".into(), "On".into()));
    assert_eq!(line(true, false), (Change::NoLongerChecked, "On".into(), "Not checked".into()));
    assert_eq!(line(true, true), (Change::Same, "On".into(), "On".into()));
}

/// A comparison with only these lines and, if asked, a faster page.
fn changed(better: &[&str], worse: &[&str], faster: bool) -> Comparison {
    let mut c = compare(&audit(&[2000.0; 3], 0, DAY1), &audit(&[200.0; 3], 0, DAY2)).unwrap();
    if !faster {
        c.speed.clear();
    }
    let line = |id: &&str, change| Line {
        check: id.to_string(),
        name: String::new(),
        page: None,
        change,
        before: String::new(),
        after: String::new(),
    };
    c.lines = better.iter().map(|id| line(id, Change::Better)).collect();
    c.lines.extend(worse.iter().map(|id| line(id, Change::Worse)));
    c
}

#[test]
fn what_follows_from_another_repair_is_not_counted() {
    let number = |ids: &[&str], faster: bool| changed(ids, &[], faster).number(Change::Better);
    assert_eq!(number(&[], false), 0);
    assert_eq!(number(&["theme", "theme"], false), 1, "the same check on two pages");
    assert_eq!(number(&["theme", "redirects"], false), 2);
    // Speed is a change of its own, unless something that makes pages faster was repaired.
    assert_eq!((number(&[], true), number(&["theme"], true), number(&["redirects"], true)), (1, 2, 1));
    // A smaller page follows from smaller images or from compression.
    assert_eq!((number(&["page-size"], false), number(&["page-size", "images"], false)), (1, 1));
    assert_eq!((number(&["compression", "page-size"], false), number(&["page-size", "theme"], false)), (1, 2));
    // Google's score follows from anything else.
    assert_eq!((number(&["google-score"], false), number(&["google-score", "theme"], false)), (1, 1));
    assert_eq!(number(&["google-score"], true), 1);
}

#[test]
fn the_headline_counts_both_ways() {
    let said = |better: &[&str], worse: &[&str]| headline(&changed(better, worse, false));
    assert_eq!(said(&[], &[]), "Nothing clearly changed");
    assert_eq!(said(&["theme", "plugins"], &[]), "2 things got better and nothing got worse");
    assert_eq!(said(&[], &["theme"]), "1 thing got worse and nothing got better");
    assert_eq!(said(&["theme"], &["images", "plugins"]), "1 thing got better and 2 things got worse");
}

#[test]
fn changes_have_plain_names() {
    use Change::*;
    let words = [Better, Worse, Same, NewlyChecked, NoLongerChecked].map(Change::label);
    let expected = ["Better", "Worse", "No clear change", "Checked for the first time", "Not checked this time"];
    assert_eq!(words, expected);
}
