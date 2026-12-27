//! The reasons and advice a client reads, with a value on either side of each limit.

use super::*;

/// A page that takes 2.5 seconds with and without a cache.
fn slow_page() -> PageFacts {
    page(HOME, 2450.0, 2450.0, vec![])
}

/// The reasons and the "find out why" fix for a slow page of a site with these facts.
fn reasons(put: impl Fn(&mut FactSet)) -> (Vec<String>, Fix) {
    let mut site = FactSet::default();
    put(&mut site);
    let d = run(vec![slow_page()], site);
    let find = d.fixes.into_iter().find(|f| f.title == "Find out why building a page is slow");
    (d.reasons, find.expect("a slow page always gets this fix"))
}

#[test]
fn a_busy_server_is_a_reason_by_load_or_by_memory() {
    let busy = |load: f64, free: f64| {
        let (why, fix) = reasons(|s| {
            s.put(&LOAD_PER_CORE, load, Source::Server);
            s.put(&MEMORY_FREE_PERCENT, free, Source::Server);
        });
        assert_eq!(fix.how.contains("Ask the host what is using the server."), !why.is_empty());
        why == ["the server was busy when we looked"]
    };
    assert!(!busy(0.9, 11.0));
    assert!(busy(1.1, 11.0), "load alone is enough");
    assert!(busy(0.9, 9.0), "memory alone is enough");
}

#[test]
fn an_old_php_is_a_reason_and_a_supported_one_is_not() {
    let (why, fix) = reasons(|s| s.put(&PHP_VERSION, "7.4.33".into(), Source::Dashboard));
    assert_eq!(why, ["PHP 7.4 is old, and newer versions usually run faster"]);
    assert!(fix.how.starts_with("Move to PHP 8.4 or newer after testing on a staging copy."));
    assert!(reasons(|s| s.put(&PHP_VERSION, "8.3.1".into(), Source::Dashboard)).0.is_empty());
}

#[test]
fn a_php_code_cache_is_a_reason_only_when_it_is_off() {
    let (why, fix) = reasons(|s| s.put(&OPCACHE, false, Source::Dashboard));
    assert_eq!(why, ["the PHP code cache is off"]);
    assert!(fix.how.starts_with("Turn on OPcache"));
    assert!(reasons(|s| s.put(&OPCACHE, true, Source::Dashboard)).0.is_empty());
}

#[test]
fn a_slow_small_file_points_to_the_hosting() {
    let why = |ms: f64| {
        let mut p = slow_page();
        p.facts.put(&SMALL_FILE_MS, ms, A);
        one(p).reasons
    };
    assert!(why(590.0).is_empty());
    assert_eq!(
        why(700.0),
        [
            "even a small style or script file took 0.7 seconds, which points to the hosting or the distance rather than WordPress"
        ]
    );
}

#[test]
fn the_next_step_depends_on_what_we_could_see() {
    // Nothing seen inside: the quickest way to learn more comes first.
    let (_, fix) = reasons(|_| {});
    assert_eq!((fix.group, fix.effort.as_str()), (Group::Unclear, "About ten minutes to find out more"));
    assert!(fix.how.starts_with("Run the audit again with the two Site Health pages"), "{}", fix.how);

    // A version from the page's own header is no look inside.
    let (_, fix) = reasons(|s| s.put(&PHP_VERSION, "8.4.1".into(), A));
    assert!(fix.how.starts_with("Run the audit again with the two Site Health pages"), "{}", fix.how);

    // Seen inside, and nothing found.
    let (_, fix) = reasons(|s| s.put(&PHP_VERSION, "8.4.1".into(), Source::Dashboard));
    assert_eq!((fix.group, fix.effort.as_str()), (Group::Unclear, "Two to three hours"));
    assert!(fix.how.starts_with("The dashboard can't tell a slow WordPress from weak hosting."), "{}", fix.how);

    // A reason found.
    let (_, fix) = reasons(|s| s.put(&OPCACHE, false, Source::Server));
    assert_eq!((fix.group, fix.effort.as_str()), (Group::PossibleCause, "Two to three hours"));
    assert!(fix.how.contains("If pages are still slow afterwards, switch plugins off"), "{}", fix.how);
}

#[test]
fn a_site_without_wordpress_is_sent_to_its_builder() {
    let mut p = slow_page();
    p.facts.put(&WORDPRESS_SEEN, false, A);
    let d = one(p);
    assert!(d.fixes[0].how.contains("otherwise a CDN that stores pages"), "{}", d.fixes[0].how);
    assert!(d.fixes[1].how.starts_with("Ask whoever built the site"), "{}", d.fixes[1].how);
    assert_eq!(d.fixes[1].effort, "Two to three hours");
    assert!(one(slow_page()).fixes[0].how.contains("otherwise a caching plugin"));
}

#[test]
fn a_cache_that_did_not_store_the_page_is_told_from_no_cache() {
    let with = |labels: Vec<CacheLabel>| {
        let d = one(page(HOME, 2450.0, 2450.0, labels));
        assert_eq!(d.kind, Kind::NoPageCache);
        (d.fixes[0].title.clone(), d.fixes[0].why.clone(), d.summary)
    };
    let (title, why, summary) = with(vec![label(Layer::Hosting, Answer::Miss)]);
    assert_eq!(title, "Get the page cache working");
    assert!(why.starts_with("The hosting has a cache, but it didn't send a stored copy"), "{why}");
    assert!(summary.contains("Getting the page cache to work should help most visitors"), "{summary}");

    // A CDN that passes the page on says nothing about a page cache at the hosting.
    for labels in [vec![], vec![label(Layer::Cdn, Answer::Skipped)]] {
        let (title, why, summary) = with(labels);
        assert_eq!(title, "Turn on page caching");
        assert!(why.starts_with("WordPress builds the whole page again each time"), "{why}");
        assert!(summary.contains("Turning on page caching should help most visitors"), "{summary}");
    }
}

#[test]
fn distance_is_blamed_only_when_it_takes_longer_than_the_work() {
    let with = |connect: f64, trip: f64, server: f64, cdn: Option<String>| {
        let mut p = slow_page();
        p.facts.put(&TIMING, timing(connect, trip, &[server; 3]), A);
        p.facts.put(&TIMING_UNCACHED, timing(connect, trip, &[server; 3]), A);
        p.facts.put(&CACHE, CacheSeen { cdn, ..Default::default() }, A);
        one(p)
    };
    // 0.6 s to connect and 0.2 s for one trip, against 0.7 s of work, and then 0.9 s.
    let d = with(600.0, 200.0, 900.0, None);
    assert_eq!((d.kind, d.sure), (Kind::FarAway, Some(Sure::Likely)));
    assert!(d.summary.contains("About 0.8 seconds goes on reaching the server"), "{}", d.summary);
    assert!(d.fixes[0].how.starts_with("Use a CDN that also stores the page itself"));
    assert_eq!(with(600.0, 200.0, 1100.0, None).kind, Kind::NoPageCache);
    // A nearby server that is slow to connect to is a weaker sign of distance.
    assert_eq!(with(900.0, 90.0, 500.0, None).sure, Some(Sure::Possible));
    assert_eq!(with(900.0, 110.0, 500.0, None).sure, Some(Sure::Likely));
    let d = with(600.0, 200.0, 900.0, Some("Cloudflare".into()));
    assert!(d.fixes[0].how.starts_with("The site already uses a CDN"), "{}", d.fixes[0].how);
}

#[test]
fn a_redirect_is_named_beside_the_cause_once_it_takes_a_noticeable_part() {
    let with = |redirect_ms: f64, server_ms: f64, redirects: u64| {
        let mut p = slow_page();
        let s = Sample { redirect_ms, connect_ms: 50.0, trip_ms: 15.0, server_ms, body_ms: 0.0 };
        p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
        p.facts.put(&REDIRECTS, redirects, A);
        one(p)
    };
    let straight = |d: &Diagnosis| d.fixes.iter().position(|f| f.title == "Send visitors straight to the page");
    // 0.15 of the whole wait is the limit.
    let d = with(300.0, 2050.0, 1);
    assert_eq!((d.kind, straight(&d)), (Kind::NoPageCache, None), "0.3 of 2.4 seconds");
    let d = with(500.0, 1950.0, 1);
    assert_eq!((d.kind, straight(&d)), (Kind::NoPageCache, Some(1)), "0.5 of 2.5 seconds");
    assert!(d.summary.contains("A redirect takes 0.5 seconds of the wait."), "{}", d.summary);
    assert!(d.fixes[1].why.starts_with("A redirect before the page adds 0.5 seconds."), "{}", d.fixes[1].why);

    // The larger part is the cause, and a page that is slow too keeps its own fixes.
    let d = with(1500.0, 1200.0, 2);
    assert_eq!((d.kind, straight(&d)), (Kind::Redirects, Some(0)));
    assert!(d.summary.contains("which is slow as well."), "{}", d.summary);
    assert!(d.fixes[0].why.starts_with("Two redirects before the page add 1.5 seconds."), "{}", d.fixes[0].why);
    assert_eq!(d.fixes[1].title, "Turn on page caching");
    let d = with(1500.0, 200.0, 2);
    assert!(d.summary.contains("which is good.") && d.fixes.len() == 1, "{}", d.summary);
}

#[test]
fn building_a_page_is_judged_by_its_wait_its_server_and_its_end() {
    let without_cache = |visits: Timing| {
        let mut p = page(HOME, 80.0, 1600.0, vec![label(Layer::Hosting, Answer::Hit)]);
        p.facts.put(&TIMING_UNCACHED, visits, A);
        one(p)
    };
    let said = |visits: Timing, words: &str| {
        let d = without_cache(visits);
        assert!(d.summary.contains(words), "{}", d.summary);
        d.kind
    };
    assert_eq!(said(timing(50.0, 15.0, &[1500.0; 5]), "visitors wait 1.6 seconds. 0.8 seconds"), Kind::SlowUncached);
    // Slow only by the server's own limit.
    let words = "The server's part of that is 0.8 seconds, and 0.6 seconds or less is good.";
    assert_eq!(said(timing(10.0, 5.0, &[760.0; 5]), words), Kind::SlowUncached);
    // Slow only at the end.
    let mut late = timing(50.0, 15.0, &[100.0; 5]);
    late.samples.iter_mut().for_each(|s| s.body_ms = 3000.0);
    assert_eq!(said(late, "visitors wait 3.1 seconds. The first part comes in time"), Kind::SlowUncached);
    // Too close to the wait's limit, with a server inside its own.
    let words = "the wait is 0.9 seconds, and 0.8 seconds or less is good. That's too close";
    assert_eq!(said(timing(350.0, 15.0, &[550.0; 5]), words), Kind::NoSpeedProblem);
    // Past the limit in the middle, but too many visits were quick.
    let words = "Too many of the visits were faster than that to call it a problem.";
    assert_eq!(said(timing(50.0, 15.0, &[590.0, 595.0, 800.0, 810.0, 820.0]), words), Kind::NoSpeedProblem);
}

#[test]
fn uneven_visits_make_the_answer_less_sure() {
    let mut p = page(HOME, 80.0, 1600.0, vec![label(Layer::Hosting, Answer::Hit)]);
    assert_eq!(one(p.clone()).sure, Some(Sure::Likely));
    p.facts.put(&TIMING_UNCACHED, timing(50.0, 15.0, &[900.0, 1000.0, 3000.0, 5000.0, 5200.0]), A);
    let d = one(p);
    assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Possible)));
    assert!(d.summary.contains("Those visits ranged from 0.9 to 5.2 seconds"), "{}", d.summary);
}

#[test]
fn a_page_that_finishes_late_is_blamed_on_its_size_only_when_it_is_long() {
    let with = |bytes: u64, body_ms: f64| {
        let mut visits = timing(50.0, 15.0, &[100.0; 5]);
        visits.samples.iter_mut().for_each(|s| s.body_ms = body_ms);
        let mut p = page(HOME, 80.0, 80.0, vec![]);
        p.facts.put(&TIMING, visits, A);
        // The style file is large, but only the page's own code counts here.
        p.facts.put(&FILES, vec![file(FileKind::Style, 900 * 1024), file(FileKind::Page, bytes)], A);
        one(p)
    };
    let d = with(400 * 1024, 3000.0);
    assert_eq!((d.kind, d.sure), (Kind::SlowToArrive, Some(Sure::Possible)));
    assert_eq!(d.fixes[0].title, "Find out why the page arrives slowly");
    let d = with(600 * 1024, 3000.0);
    assert_eq!(d.kind, Kind::SlowToArrive);
    assert_eq!(d.fixes[0].title, "Make the page's own code smaller");
    assert_ne!(with(600 * 1024, 1500.0).kind, Kind::SlowToArrive);
}

#[test]
fn a_slow_stored_copy_is_told_by_who_sent_it() {
    let said = |layer: Layer, skip: f64| one(page(HOME, 1500.0, skip, vec![label(layer, Answer::Hit)])).summary;
    let s = said(Layer::Cdn, 1700.0);
    assert!(s.contains("The copy came from Cloudflare, so its slowness could be the network"), "{s}");
    let s = said(Layer::Hosting, 200.0);
    assert!(s.contains("A stored copy was slow, yet building the page fresh was fast."), "{s}");
}

#[test]
fn the_headline_names_the_page() {
    let headline = |url: &str| one(page(url, 2450.0, 2450.0, vec![])).headline;
    assert_eq!(headline(HOME), "Your website rebuilds its home page for every visitor");
    assert_eq!(headline("https://x.test/about/"), "Your website rebuilds this page for every visitor");
}

#[test]
fn a_reason_is_not_repeated_as_a_fix_of_its_own_and_other_problems_stay() {
    let titles = |normal: f64| {
        let mut site = FactSet::default();
        site.put(&OPCACHE, false, Source::Dashboard);
        site.put(&PHP_VERSION, "7.4.33".into(), Source::Dashboard);
        let d = run(vec![page(HOME, normal, normal, vec![])], site);
        let has = |word: &str| d.fixes.iter().any(|f| f.title.contains(word));
        (has("OPcache") || has("code cache"), has("PHP"))
    };
    assert_eq!(titles(2450.0), (false, true));
    assert!(titles(80.0).0, "a fast page has no reasons, so the fix stands alone");
}
