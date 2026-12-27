//! When one check, one number or one time counts as a change, with a value on either side.

use super::*;
use Change::{Better, NewlyChecked, NoLongerChecked, Same, Worse};
use Status::{Good, Info, NotChecked, Problem};

fn result(id: &str, status: Status) -> CheckResult {
    let mut all = checks::run(&Facts::default(), jiff::civil::date(2026, 12, 25));
    let mut r = all.swap_remove(all.iter().position(|r| r.id == "plugins").unwrap());
    (r.id, r.status, r.value) = (id.into(), status, format!("{status:?}"));
    r
}

/// How a check changed between two statuses, with the facts behind each.
fn change(id: &str, (x, f): (Status, &FactSet), (y, g): (Status, &FactSet)) -> Change {
    line(&result(id, x), Some(&result(id, y)), f, g, None).unwrap().change
}

fn facts(put: impl Fn(&mut FactSet)) -> FactSet {
    let mut f = FactSet::default();
    put(&mut f);
    f
}

#[test]
fn a_status_that_moves_is_a_change() {
    let none = FactSet::default();
    let moved = |x, y| change("theme", (x, &none), (y, &none));
    for (from, to) in [(Problem, Info), (Problem, Good), (Info, Good)] {
        assert_eq!((moved(from, to), moved(to, from)), (Better, Worse), "{from:?} to {to:?}");
    }
    for same in [Problem, Info, Good] {
        assert_eq!(moved(same, same), Same);
    }
    assert_eq!((moved(NotChecked, Problem), moved(Good, NotChecked)), (NewlyChecked, NoLongerChecked));
    assert!(line(&result("theme", NotChecked), Some(&result("theme", NotChecked)), &none, &none, None).is_none());
}

#[test]
fn a_line_says_what_was_found_both_times() {
    let none = FactSet::default();
    let said = |x: Status, after: Option<Status>| {
        let after = after.map(|s| result("theme", s));
        let l = line(&result("theme", x), after.as_ref(), &none, &none, Some("home page".into())).unwrap();
        assert_eq!((l.check.as_str(), l.page.as_deref()), ("theme", Some("home page")));
        (l.before, l.after)
    };
    let words = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(said(Problem, Some(Good)), words("Problem", "Good"));
    assert_eq!(said(NotChecked, Some(Good)), words("Not checked", "Good"));
    assert_eq!(said(Good, Some(NotChecked)), words("Good", "Not checked"));
    assert_eq!(said(Good, None), words("Good", "Not checked"));
}

#[test]
fn the_servers_answer_and_a_missing_cache_are_left_to_the_times() {
    let none = FactSet::default();
    let r = result("server-response", Problem);
    assert!(line(&r, Some(&r), &none, &none, None).is_none());
    // The page only became fast enough to need no cache.
    assert_eq!(change("page-cache", (Problem, &none), (Info, &none)), Same);
    assert_eq!(change("page-cache", (Info, &none), (Problem, &none)), Same);
    assert_eq!(change("page-cache", (Problem, &none), (Good, &none)), Better);
    assert_eq!(change("page-cache", (Good, &none), (Problem, &none)), Worse);
}

/// Both audits found a problem, and only the number behind it differs. Less is better.
fn less_is_better(id: &str, less: &FactSet, more: &FactSet) {
    assert_eq!(change(id, (Problem, more), (Problem, less)), Better, "{id}");
    assert_eq!(change(id, (Problem, less), (Problem, more)), Worse, "{id}");
    assert_eq!(change(id, (Problem, less), (Problem, less)), Same, "{id}");
    assert_eq!(change(id, (Good, less), (Good, more)), Same, "{id}: fine both times");
}

const A: Source = Source::Address;

#[test]
fn a_smaller_problem_is_better_even_when_it_remains() {
    let count = |key: &'static Key<u64>, n: u64| facts(|f| f.put(key, n, A));
    less_is_better("redirects", &count(&REDIRECTS, 2), &count(&REDIRECTS, 3));

    let missing = |n: usize| {
        let file = MissingFile { name: "a".into(), kind: FileKind::Image };
        facts(|f| f.put(&MISSING_FILES, vec![file.clone(); n], A))
    };
    less_is_better("missing-files", &missing(1), &missing(2));

    let plugins = |old: u64, unused: u64| {
        facts(|f| {
            f.put(&PLUGINS_OUTDATED, old, A);
            f.put(&PLUGINS_INACTIVE, unused, A);
        })
    };
    less_is_better("plugins", &plugins(1, 2), &plugins(2, 2));
    less_is_better("plugins", &plugins(0, 1), &plugins(0, 2));

    let held = |scripts: u64, styles: u64, slow: bool| {
        facts(|f| {
            f.put(&BLOCKING_SCRIPTS, scripts, A);
            f.put(&BLOCKING_STYLES, styles, A);
            f.put(&TIMING, timing_of(&[100.0; 3]), A);
            if slow {
                let kind = FileKind::Style;
                let file = SlowFile { name: "a".into(), kind, from: None, through: None, ms: 3000.0, arrived: true };
                f.put(&SLOW_BLOCKING_FILE, file, A);
            }
        })
    };
    less_is_better("blocking-files", &held(1, 6, false), &held(2, 6, false));
    less_is_better("blocking-files", &held(0, 6, false), &held(0, 7, false));
    less_is_better("blocking-files", &held(9, 9, false), &held(0, 1, true));
}

#[test]
fn files_are_counted_as_their_check_counts_them() {
    let files = |change: &dyn Fn(&mut PageFile), n: usize| {
        let mut x = photo();
        change(&mut x);
        facts(|f| f.put(&FILES, vec![x.clone(); n], A))
    };
    let counted = |id: &str, change: &dyn Fn(&mut PageFile)| amount(id, &files(change, 2)).unwrap();
    assert_eq!(counted("images", &|_| {}), 2.0);
    assert_eq!(counted("images", &|x| x.bytes = LARGE_IMAGE), 0.0);
    assert_eq!(counted("images", &|x| x.unsure = true), 0.0);
    assert_eq!(counted("images", &|x| x.kind = FileKind::Script), 0.0);

    assert_eq!(counted("compression", &|x| x.could_save = Some(9000)), 2.0);
    assert_eq!(counted("compression", &|_| {}), 0.0);
    assert_eq!(
        counted("compression", &|x| {
            x.could_save = Some(9000);
            x.own = false;
        }),
        0.0
    );

    // Not kept at all weighs more than kept too briefly.
    assert_eq!(counted("browser-cache", &|x| x.keep_seconds = None), 4.0);
    assert_eq!(counted("browser-cache", &|x| x.keep_seconds = Some(86_400)), 2.0);
    assert_eq!(counted("browser-cache", &|_| {}), 0.0);
    assert_eq!(amount("theme", &files(&|_| {}, 2)), None);
}

#[test]
fn sizes_and_scores_have_to_move_by_more_than_they_wobble() {
    let size = |key: &'static Key<u64>, n: u64| facts(|f| f.put(key, n, A));
    for (id, key) in [("page-size", &PAGE_BYTES), ("autoloaded-options", &AUTOLOAD_BYTES)] {
        less_is_better(id, &size(key, 8_900_000), &size(key, 10_000_000));
        let (x, y) = (size(key, 9_100_000), size(key, 10_000_000));
        assert_eq!((change(id, (Problem, &x), (Problem, &y)), change(id, (Problem, &y), (Info, &x))), (Same, Same));
    }
    let score = |n: u64| size(&GOOGLE_SCORE, n);
    less_is_better("google-score", &score(41), &score(30));
    let (x, y) = (score(45), score(54));
    assert_eq!((change("google-score", (Problem, &x), (Info, &y)), amount("google-score", &x)), (Same, Some(55.0)));
    // Counts don't wobble.
    let n = |n: u64| size(&REDIRECTS, n);
    assert_eq!(change("redirects", (Problem, &n(100)), (Problem, &n(99))), Better);
}

#[test]
fn a_time_has_to_change_a_lot_without_any_overlap() {
    let change = |x: &[f64], y: &[f64]| {
        let times = |x, y| timing(&timing_of(x), &timing_of(y), Sample::whole_ms, "home page".into(), "Normal visit");
        let (there, back) = (times(x, y), times(y, x));
        assert_eq!((there.before_ms, there.after_ms), (back.after_ms, back.before_ms));
        (there.change, back.change)
    };
    assert_eq!(change(&[600.0; 3], &[390.0; 3]), (Better, Worse), "0.21 seconds, and over a fifth");
    assert_eq!(change(&[600.0; 3], &[410.0; 3]), (Same, Same), "under 0.2 seconds");
    assert_eq!(change(&[3000.0; 3], &[2350.0; 3]), (Better, Worse));
    assert_eq!(change(&[3000.0; 3], &[2450.0; 3]), (Same, Same), "under a fifth");
    assert_eq!(change(&[900.0, 2000.0, 2100.0], &[800.0, 850.0, 890.0]), (Better, Worse));
    assert_eq!(change(&[900.0, 2000.0, 2100.0], &[800.0, 850.0, 910.0]), (Same, Same), "they overlap");
}

#[test]
fn times_are_told_in_a_sentence() {
    let said = |before: f64, after: f64| {
        let t = |ms| timing_of(&[ms; 3]);
        speed_sentence(&timing(&t(before), &t(after), Sample::whole_ms, "home page".into(), "Normal visit"))
    };
    assert_eq!(said(2400.0, 200.0), "2.4 seconds before, 0.2 seconds now");
    assert_eq!(said(410.0, 420.0), "0.4 seconds both times");
    assert_eq!(said(300.0, 400.0), "0.3 seconds before, 0.4 seconds now");
}

#[test]
fn smaller_images_and_the_smaller_page_become_one_line() {
    let line = |id: &str, page: Option<&str>, change: Change| Line {
        check: id.into(),
        name: id.into(),
        page: page.map(Into::into),
        change,
        before: format!("{id} before"),
        after: format!("{id} after"),
    };
    let fold = |mut lines: Vec<Line>, page: Option<&str>| {
        fold_page_size(&mut lines, page);
        lines.into_iter().map(|l| format!("{}: {} / {}", l.check, l.before, l.after)).collect::<Vec<_>>()
    };
    let one =
        ["images: images before. Page and files: page-size before / images after. Page and files: page-size after"];
    for change in [Better, Worse] {
        assert_eq!(fold(vec![line("page-size", None, change), line("images", None, change)], None), one);
        assert_eq!(fold(vec![line("images", None, change), line("page-size", None, change)], None), one);
    }
    let apart = |a: Change, b: Change| fold(vec![line("page-size", None, a), line("images", None, b)], None).len();
    assert_eq!((apart(Better, Worse), apart(Same, Same)), (2, 2));
    let two = vec![line("page-size", Some("a"), Better), line("images", Some("b"), Better)];
    assert_eq!(fold(two, Some("a")).len(), 2, "they belong to different pages");
}
