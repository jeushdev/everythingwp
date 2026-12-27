//! The checks of one page, with a value on either side of each limit.

use super::*;
use Status::{Good, Info, NotChecked, Problem};

const A: Source = Source::Address;

type Put<'a> = &'a dyn Fn(&mut FactSet);

fn check(id: &str, put: Put) -> CheckResult {
    let mut facts = FactSet::default();
    put(&mut facts);
    seen(id, Visit::Loaded, facts)
}

fn seen(id: &str, visit: Visit, facts: FactSet) -> CheckResult {
    let page = PageFacts { url: "https://x.test/".into(), visit, facts };
    let facts = Facts { pages: vec![page], ..Default::default() };
    run(&facts, date(2026, 12, 25)).into_iter().find(|r| r.id == id).unwrap()
}

/// Each row: the facts, then the status, how the value starts and the title of the fix.
fn expect(id: &str, rows: &[(Put, Status, &str, &str)]) {
    for (put, status, value, title) in rows {
        let r = check(id, put);
        let fix = r.fix.map_or(String::new(), |f| f.title);
        assert_eq!((r.status, fix.as_str()), (*status, *title), "{id}: {}", r.value);
        assert!(r.value.starts_with(value), "{id}: {:?} should start with {value:?}", r.value);
    }
}

fn file(kind: FileKind, bytes: u64) -> PageFile {
    PageFile {
        name: "a.js".into(),
        kind,
        bytes,
        own: true,
        keep_seconds: Some(365 * DAY),
        fresh_keep_seconds: None,
        could_save: None,
        unsure: false,
    }
}

/// Three visits that each take 0.1 seconds to connect.
fn answers(redirect_ms: f64, server_ms: f64, body_ms: f64) -> Timing {
    Timing { samples: vec![Sample { redirect_ms, connect_ms: 100.0, trip_ms: 15.0, server_ms, body_ms }; 3] }
}

#[test]
fn the_first_response() {
    let with = |server: f64, body: f64| move |f: &mut FactSet| f.put(&TIMING, answers(0.0, server, body), A);
    let far = |connect_ms: f64| {
        let s = Sample { connect_ms, server_ms: 300.0, ..Default::default() };
        move |f: &mut FactSet| f.put(&TIMING, Timing { samples: vec![s; 3] }, A)
    };
    let status = |put: Put| check("server-response", put).status;
    assert_eq!((status(&with(590.0, 0.0)), status(&with(610.0, 0.0))), (Good, Problem), "the server's part");
    assert_eq!((status(&far(490.0)), status(&far(510.0))), (Good, Problem), "the whole wait");
    assert_eq!((status(&with(100.0, 1500.0)), status(&with(100.0, 1700.0))), (Good, Problem), "the end");
    let value = |body: f64| check("server-response", &with(100.0, body)).value;
    assert!(!value(1500.0).contains("The end of the page"));
    assert!(value(1700.0).contains("The end of the page arrives after 1.9"), "{}", value(1700.0));
}

#[test]
fn a_page_cache() {
    let with = |answer: Option<Answer>, faster: bool, server: f64, private: bool, first: Option<f64>| {
        move |f: &mut FactSet| {
            let label = |layer: Layer, name: &str, answer: Answer| CacheLabel { layer, name: name.into(), answer };
            // The CDN passes the page on, and the hosting behind it decides.
            let labels = answer.map_or(vec![], |a| {
                vec![label(Layer::Cdn, "Cloudflare", Answer::Skipped), label(Layer::Hosting, "the hosting", a)]
            });
            f.put(&CACHE, CacheSeen { labels, faster, ..Default::default() }, A);
            f.put(&TIMING, answers(0.0, server, 0.0), A);
            f.put(&PRIVATE_PAGE, private, A);
            if let Some(ms) = first {
                f.put(&FIRST_VISIT, answers(0.0, ms, 0.0).samples[0], A);
            }
        }
    };
    let hit = Some(Answer::Hit);
    let stored = "Working. The copy came from the hosting";
    let first = "None found. Our first visit was slow, and later ones were fast without it";
    let miss = "The hosting has a cache, but it didn't store this page";
    let cart = "Not used here, which is right for a cart or account page";
    expect(
        "page-cache",
        &[
            (&with(hit, false, 100.0, false, None), Good, stored, ""),
            (&with(None, true, 100.0, false, None), Good, "Working. Normal visits are clearly faster", ""),
            (&with(None, false, 100.0, false, None), Info, "None found. The page is fast without it", ""),
            (&with(None, false, 100.0, false, Some(5000.0)), Info, first, ""),
            (&with(None, false, 900.0, false, None), Problem, "None found", ""),
            (&with(Some(Answer::Miss), false, 900.0, false, None), Problem, miss, ""),
            (&with(None, false, 900.0, true, None), Info, cart, ""),
            (&with(hit, false, 100.0, true, None), Good, stored, ""),
        ],
    );
    assert_eq!(check("page-cache", &with(None, false, 900.0, false, None)).value, "None found");
}

#[test]
fn wordpresss_own_word_on_a_page_cache_proves_nothing() {
    let value = |status: Health| {
        let mut site = FactSet::default();
        site.put(&CACHE_STATUS, status, Source::Dashboard);
        let out = super::super::page::page_cache(&FactSet::default(), &site).unwrap();
        assert_eq!(out.status, Info);
        out.value
    };
    assert!(value(Health::Good).starts_with("WordPress's own test raised no warning"));
    assert!(value(Health::Critical).starts_with("WordPress's own test suggests a page cache"));
}

#[test]
fn compression_counts_only_the_sites_own_files() {
    let with = |own: bool, could_save: Option<u64>| {
        move |f: &mut FactSet| {
            f.put(&FILES, vec![PageFile { own, could_save, ..file(FileKind::Script, 90_000) }], A);
        }
    };
    expect(
        "compression",
        &[
            (&with(true, None), Good, "On", ""),
            (&with(false, Some(60_000)), Good, "On", ""),
            (&with(true, Some(60_000)), Problem, "Missing on 1 file, which would save", "Turn on compression"),
        ],
    );
}

#[test]
fn how_long_browsers_keep_files() {
    let with = |kind: FileKind, own: bool, keep: Option<u64>, fresh: Option<u64>| {
        move |f: &mut FactSet| {
            let (keep_seconds, fresh_keep_seconds) = (keep.map(|d| d * DAY), fresh.map(|d| d * DAY));
            f.put(&FILES, vec![PageFile { own, keep_seconds, fresh_keep_seconds, ..file(kind, 10) }], A);
        }
    };
    let style = |days: u64| with(FileKind::Style, true, Some(days), None);
    let copy = |days: u64| with(FileKind::Style, true, Some(1), Some(days));
    let short = "On, but shorter than the recommended year for 1 file";
    let clear = "Clear the files your CDN has stored";
    let none = "The page names no files of its own";
    expect(
        "browser-cache",
        &[
            (
                &with(FileKind::Style, true, None, None),
                Problem,
                "Not set on 1 of 1 file",
                "Let browsers keep images, styles and scripts",
            ),
            (&style(29), Problem, "On, but only 29 days on 1 of 1 file", KEEP_LONGER),
            (&style(31), Info, short, ""),
            (&style(359), Info, short, ""),
            (&style(361), Good, "On", ""),
            (&copy(29), Problem, "On, but only", KEEP_LONGER),
            (&copy(31), Problem, "On, but the CDN still sends old copies of 1", clear),
            // Neither the page itself nor other companies' files count.
            (&with(FileKind::Page, true, None, None), Good, none, ""),
            (&with(FileKind::Style, false, None, None), Good, none, ""),
        ],
    );
    assert_eq!(check("browser-cache", &style(361)).value, "On");
}

#[test]
fn the_weight_of_a_page() {
    let with = |kb: u64, guessed_kb: u64, cut: bool| {
        move |f: &mut FactSet| {
            f.put(&PAGE_BYTES, (kb + guessed_kb) * 1024, A);
            f.put(&FILES, vec![PageFile { unsure: true, ..file(FileKind::Image, guessed_kb * 1024) }], A);
            f.put(&PAGE_CUT, cut, A);
        }
    };
    let cut = "Find out why the page itself is so long";
    expect(
        "page-size",
        &[
            (&with(4900, 0, false), Info, "4.", ""),
            (&with(5100, 0, false), Problem, "5", "Make the page lighter"),
            (&with(4900, 900, false), Info, "About 5.", ""),
            (&with(6100, 0, true), Problem, "Over 6", cut),
        ],
    );
    let target = |kb: u64, guessed: u64| {
        let value = check("page-size", &with(kb, guessed, false)).value;
        value.split_once(", target ").map(|x| x.1.to_string())
    };
    assert_eq!(target(1500, 0), None);
    assert_eq!(target(1700, 0).as_deref(), Some("1.6 MB"));
    assert_eq!(target(1700, 10).as_deref(), Some("1.6 MB. Some sizes are estimates"));
    let skipped = |n: u64| {
        let put = |f: &mut FactSet| {
            with(1500, 0, false)(f);
            f.put(&FILES_SKIPPED, n, A);
        };
        check("page-size", &put).value.contains(", without 1 file we couldn't measure")
    };
    assert!(skipped(1) && !skipped(0));
}

#[test]
fn large_images() {
    let with = |n: usize, late: bool| {
        move |f: &mut FactSet| {
            f.put(&FILES, vec![file(FileKind::Image, 400 * 1024); n], A);
            f.put(&MAIN_IMAGE_LATE, late, A);
        }
    };
    let late = "No large files. The first big image is set to load late";
    expect(
        "images",
        &[
            (&with(0, false), Good, "No large files. Background pictures", ""),
            (&with(0, true), Info, late, ""),
            (&with(1, false), Problem, "1 large file, ", "Shrink one large image"),
            (&with(10, true), Problem, "10 large files, ", "Shrink ten large images"),
        ],
    );
    let effort = |n: usize| check("images", &with(n, false)).fix.unwrap().effort;
    assert_eq!((effort(10).as_str(), effort(11).as_str()), ("One to two hours", "Two to four hours"));
}

#[test]
fn files_that_hold_the_page_up() {
    let with = |scripts: u64, styles: u64, kind: FileKind, n: usize, kb: u64| {
        move |f: &mut FactSet| {
            f.put(&BLOCKING_SCRIPTS, scripts, A);
            f.put(&BLOCKING_STYLES, styles, A);
            f.put(&FILES, vec![file(kind, kb * 1024); n], A);
        }
    };
    let script = |n: usize, kb: u64| with(0, 0, FileKind::Script, n, kb);
    let hold = "Stop scripts and styles from holding the page up";
    let fine = "0 scripts and 0 style files load before the page shows";
    expect(
        "blocking-files",
        &[
            (&with(0, 5, FileKind::Style, 5, 1), Good, "0 scripts and 5 style files", ""),
            (&with(0, 6, FileKind::Style, 6, 1), Problem, "0 scripts and 6 style files", hold),
            (&with(1, 0, FileKind::Script, 1, 1), Problem, "1 script and 0 style files", hold),
            (&script(40, 1), Good, fine, ""),
            (&script(41, 1), Info, fine, ""),
            (&script(1, 290), Good, fine, ""),
            (&script(1, 310), Info, fine, ""),
            (&with(0, 0, FileKind::Image, 50, 900), Good, fine, ""),
        ],
    );
    let end = |put: Put| check("blocking-files", put).value.split_off(fine.len());
    assert_eq!(end(&script(40, 290)), "");
    assert_eq!(end(&script(41, 290)), ". The page names 41 script files in all");
    assert!(end(&script(1, 310)).starts_with(". The largest script, a.js, is "));

    let how = |wordpress: bool| {
        let mut f = FactSet::default();
        with(1, 0, FileKind::Script, 1, 1)(&mut f);
        super::super::blocking::blocking(&f, wordpress).unwrap().fix.unwrap().how
    };
    assert!(how(true).starts_with("Caching plugins such as WP Rocket"));
    assert!(how(false).starts_with("Add “defer” to scripts that can wait"));
}

#[test]
fn a_slow_blocking_file_is_named_with_its_kind_and_its_server() {
    let with = |kind: FileKind, from: Option<&str>, through: Option<&str>, arrived: bool| {
        let r = check("blocking-files", &|f| {
            let slow = SlowFile {
                name: "a".into(),
                kind,
                from: from.map(Into::into),
                through: through.map(Into::into),
                ms: 3000.0,
                arrived,
            };
            f.put(&TIMING, answers(0.0, 100.0, 0.0), A);
            f.put(&BLOCKING_SCRIPTS, 0, A);
            f.put(&BLOCKING_STYLES, 1, A);
            f.put(&FILES, vec![], A);
            f.put(&SLOW_BLOCKING_FILE, slow, A);
        });
        assert_eq!(r.status, Problem);
        (r.value, r.fix.unwrap().how)
    };
    let (value, how) = with(FileKind::Style, None, None, true);
    assert!(value.ends_with(". The style file a takes 3.0 seconds"), "{value}");
    assert!(how.starts_with("Open the file's address in a browser."), "{how}");
    let (value, how) = with(FileKind::Script, Some("cdn.test"), None, false);
    assert!(value.ends_with(". The script a from cdn.test hadn't arrived after 3.0 seconds"), "{value}");
    assert!(how.starts_with("It comes from another company's server."), "{how}");
    let (value, how) = with(FileKind::Style, Some("fonts.test"), Some("theme.css"), true);
    let said = ". The style file a from fonts.test, which theme.css loads, arrives 3.0 seconds after the page";
    assert!(value.ends_with(said), "{value}");
    assert!(how.starts_with("Another style file loads it"), "{how}");
}

#[test]
fn missing_files_are_named_up_to_five() {
    let with = |n: usize| {
        move |f: &mut FactSet| {
            let file = |i: usize| MissingFile { name: format!("{i}.png"), kind: FileKind::Image };
            f.put(&MISSING_FILES, (1..=n).map(file).collect(), A);
        }
    };
    let seven = "7 files: 1.png, 2.png, 3.png, 4.png, 5.png and 2 more";
    expect(
        "missing-files",
        &[
            (&with(0), Good, "None", ""),
            (&with(1), Problem, "1 file: 1.png", "Repair one missing file"),
            (&with(5), Problem, "5 files: 1.png, 2.png, 3.png, 4.png and 5.png", "Repair five missing files"),
            (&with(7), Problem, seven, "Repair seven missing files"),
        ],
    );
    let why = |n: usize| check("missing-files", &with(n)).fix.unwrap().why;
    assert!(why(1).contains("the server says it isn't there") && why(2).contains("they aren't there"));
}

#[test]
fn redirects_before_the_page() {
    let with = |n: u64, redirect: f64, server: f64| {
        move |f: &mut FactSet| {
            f.put(&REDIRECTS, n, A);
            f.put(&TIMING, answers(redirect, server, 0.0), A);
        }
    };
    let title = "Send visitors straight to the page";
    expect(
        "redirects",
        &[
            (&with(0, 0.0, 100.0), Good, "None", ""),
            (&with(1, 100.0, 100.0), Good, "One", ""),
            (&with(2, 100.0, 100.0), Problem, "2 before the page, taking ", title),
            // On a slow page one redirect counts from 0.15 of the wait, or when the page alone is fast.
            (&with(1, 100.0, 1800.0), Good, "One", ""),
            (&with(1, 400.0, 1500.0), Problem, "1 before the page", title),
            (&with(1, 700.0, 100.0), Problem, "1 before the page", title),
        ],
    );
    let why = |n: u64| check("redirects", &with(n, 700.0, 100.0)).fix.unwrap().why;
    assert!(why(1).starts_with("Visitors are redirected once before the page loads"), "{}", why(1));
    assert!(why(3).starts_with("Visitors are redirected three times before the page loads"), "{}", why(3));
}

#[test]
fn googles_score() {
    let with = |score: u64| {
        move |f: &mut FactSet| {
            let g = GoogleTest { mobile: true, score: Some(score), ..Default::default() };
            f.put(&GOOGLE, g, Source::Google);
        }
    };
    expect(
        "google-score",
        &[
            (&with(90), Good, "90 out of 100 on mobile", ""),
            (&with(89), Info, "89 out of 100", ""),
            (&with(50), Info, "50 out of 100", ""),
            (&with(49), Problem, "49 out of 100", "Work through Google's speed results"),
        ],
    );
}

#[test]
fn a_page_that_was_not_seen_says_why() {
    let value = |visit: Visit, id: &str| {
        let r = seen(id, visit, FactSet::default());
        assert_eq!(r.status, NotChecked);
        r.value
    };
    assert_eq!(value(Visit::Blocked("Code 403.".into()), "images"), "Blocked. Code 403.");
    assert_eq!(value(Visit::Failed("No answer.".into()), "images"), "The page didn't load. No answer.");
    assert_eq!(value(Visit::Loaded, "images"), "This couldn't be measured.");
    assert_eq!(value(Visit::Blocked("Code 403.".into()), "google-score"), "Needs a free Google key.");
}

#[test]
fn a_check_of_several_pages_counts_once_by_its_worst_result() {
    let page = |redirects: u64| {
        let mut facts = FactSet::default();
        facts.put(&REDIRECTS, redirects, A);
        facts.put(&FILES, vec![], A);
        PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts }
    };
    let mut facts = Facts { pages: vec![page(0), page(3), page(0)], ..Default::default() };
    facts.site.put(&REVISIONS, 5, Source::Server);
    facts.site.put(&DB_BYTES, 5, Source::Server);
    // Good: compression, browser cache and images. Info: old revisions and the database's size.
    let t = tally(&run(&facts, date(2026, 12, 25)));
    assert_eq!(t, Tally { ran: 6, total: 25, problems: 1, info: 2, good: 3 });
}

#[test]
fn the_groups_of_fixes_have_plain_names() {
    use Group::*;
    let all = [LikelyCause, PossibleCause, Unclear, Security, WorthFixing, Upkeep, Design].map(Group::label);
    let names = ["Likely cause", "Possible cause", "Not clear yet", "Security", "Worth fixing", "Upkeep", "Design"];
    assert_eq!(all, names);
}
