use super::*;
use jiff::civil::date;

const A: Source = Source::Address;

fn timing(connect: f64, trip: f64, server: &[f64]) -> Timing {
    Timing {
        samples: server
            .iter()
            .map(|s| Sample { redirect_ms: 0.0, connect_ms: connect, trip_ms: trip, server_ms: *s, body_ms: 0.0 })
            .collect(),
    }
}
fn label(layer: Layer, answer: Answer) -> CacheLabel {
    CacheLabel { layer, name: if layer == Layer::Cdn { "Cloudflare" } else { "the hosting" }.into(), answer }
}
/// A page from a normal time, a time that skips the cache, and what the cache said.
fn page(url: &str, normal: f64, skip: f64, labels: Vec<CacheLabel>) -> PageFacts {
    let mut f = FactSet::default();
    f.put(&TIMING, timing(50.0, 15.0, &[normal; 3]), A);
    f.put(&TIMING_UNCACHED, timing(50.0, 15.0, &[skip; 3]), A);
    f.put(&CACHE, CacheSeen { labels, faster: skip > normal * 2.0, ..Default::default() }, A);
    f.put(&FILES, Vec::<PageFile>::new(), A);
    f.put(&PRIVATE_PAGE, url.contains("cart"), A);
    PageFacts { url: url.into(), visit: Visit::Loaded, facts: f }
}
fn run(pages: Vec<PageFacts>, site: FactSet) -> Diagnosis {
    let facts = Facts { site, pages };
    let day = date(2026, 12, 25);
    diagnose(&facts, &checks::run(&facts, day), day)
}
fn one(p: PageFacts) -> Diagnosis {
    run(vec![p], FactSet::default())
}
const HOME: &str = "https://x.test/";

#[test]
fn slow_without_a_cache_gives_two_findings_and_caching_comes_first() {
    let mut site = FactSet::default();
    site.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
    site.put(&AUTOLOAD_BYTES, 2 << 20, Source::Dashboard);
    let d = run(vec![page(HOME, 2400.0, 2600.0, vec![])], site);
    assert_eq!((d.kind, d.sure), (Kind::NoPageCache, Some(Sure::Likely)));
    assert_eq!(d.fixes[0].title, "Turn on page caching");
    assert_eq!(d.fixes[1].title, "Find out why building a page is slow");
    assert_eq!(d.fixes[1].group, Group::PossibleCause);
    assert_eq!(d.fixes.len(), 2, "the settings are named inside the second fix, not twice");
}

#[test]
fn one_very_slow_visit_is_mentioned_but_names_no_cause() {
    let mut p = page(HOME, 80.0, 500.0, vec![]);
    p.facts.put(&TIMING_UNCACHED, timing(50.0, 15.0, &[400.0, 420.0, 4235.0, 410.0, 430.0]), A);
    let d = one(p);
    assert_eq!(d.kind, Kind::NoSpeedProblem);
    assert!(d.summary.contains("One of 5 visits that skip the cache took 4.3 seconds"), "{}", d.summary);
    assert!(!one(page(HOME, 80.0, 500.0, vec![])).summary.contains("longer than the rest"));
}

#[test]
fn building_a_page_right_at_the_limit_is_not_called_slow() {
    // Four audits of one real site, without the first visit of each.
    let audit = |first: f64, server: &[f64]| {
        let mut p = page(HOME, 80.0, 600.0, vec![label(Layer::Hosting, Answer::Hit)]);
        p.facts.put(&FIRST_BUILD, timing(80.0, 30.0, &[first]).samples[0], A);
        p.facts.put(&TIMING_UNCACHED, timing(80.0, 30.0, server), A);
        one(p)
    };
    let d = audit(4667.8, &[588.3, 598.6, 656.1, 610.5]);
    assert_eq!((d.kind, d.fixes.len()), (Kind::NoSpeedProblem, 0));
    assert!(d.summary.contains("and 0.6 seconds or less is good. That's too close"), "{}", d.summary);
    assert!(
        d.summary.contains("The first visit that skipped the cache took 4.7 seconds, and most later ones"),
        "{}",
        d.summary
    );
    assert_eq!(audit(4954.0, &[766.0, 771.0, 597.0, 578.0]).kind, Kind::NoSpeedProblem);
    assert_eq!(audit(600.0, &[766.0, 771.0, 760.0, 590.0, 580.0]).kind, Kind::NoSpeedProblem, "only three of five");
    let d = audit(910.0, &[900.0; 5]);
    assert_eq!(d.kind, Kind::SlowUncached);
    assert!(!d.summary.contains("The first visit that"));
}

#[test]
fn slow_visits_at_the_start_are_told_together() {
    let mut p = page(HOME, 80.0, 600.0, vec![label(Layer::Hosting, Answer::Hit)]);
    let later = [2505.0, 956.0, 721.0, 741.0, 689.0, 721.0, 704.0, 652.0, 663.0, 734.0, 615.0];
    p.facts.put(&FIRST_BUILD, timing(80.0, 30.0, &[2054.0]).samples[0], A);
    p.facts.put(&TIMING_UNCACHED, timing(80.0, 30.0, &later), A);
    let s = one(p).summary;
    assert!(s.contains("The first two visits that skipped the cache took 2.1 and 2.6 seconds, and most"), "{s}");
    assert!(!s.contains("busy moment on the server"), "{s}");
}

#[test]
fn more_visits_are_worth_it_only_near_a_limit() {
    let near = |ms: f64| near_a_limit(&timing(10.0, 5.0, &[ms; 5]));
    assert!(near(560.0) && near(766.0) && near(900.0));
    assert!(!near(300.0) && !near(1500.0));
}

#[test]
fn who_sent_the_stored_copy_decides_who_is_blamed() {
    assert_eq!(one(page(HOME, 1500.0, 1700.0, vec![label(Layer::Hosting, Answer::Hit)])).kind, Kind::HostingOverloaded);
    assert_eq!(one(page(HOME, 1500.0, 1700.0, vec![label(Layer::Cdn, Answer::Hit)])).kind, Kind::Unclear);
    let bypassed = vec![label(Layer::Cdn, Answer::Skipped), label(Layer::Hosting, Answer::Hit)];
    assert_eq!(one(page(HOME, 1500.0, 1700.0, bypassed)).kind, Kind::HostingOverloaded);
}

#[test]
fn slow_then_fast_is_not_clear() {
    assert_eq!(one(page(HOME, 1500.0, 200.0, vec![])).sure, Some(Sure::NotClear));
}

#[test]
fn distance_is_not_blamed_on_wordpress() {
    let mut p = page(HOME, 0.0, 0.0, vec![]);
    p.facts.put(&TIMING, timing(700.0, 230.0, &[380.0; 3]), A);
    p.facts.put(&TIMING_UNCACHED, timing(700.0, 230.0, &[390.0; 3]), A);
    let d = one(p);
    assert_eq!((d.kind, d.sure), (Kind::FarAway, Some(Sure::Likely)));
}

#[test]
fn a_fast_stored_copy_can_hide_a_slow_wordpress() {
    let d = one(page(HOME, 80.0, 1600.0, vec![label(Layer::Hosting, Answer::Hit)]));
    assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Likely)));
}

#[test]
fn a_fast_site_with_old_software_has_no_speed_cause() {
    let mut site = FactSet::default();
    site.put(&PHP_VERSION, "7.4.3".into(), Source::Dashboard);
    site.put(&PLUGINS_ACTIVE, 40, Source::Dashboard);
    site.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
    let d = run(vec![page(HOME, 80.0, 120.0, vec![])], site);
    assert_eq!((d.kind, d.sure), (Kind::NoSpeedProblem, None));
    assert!(d.fixes.iter().all(|f| f.group >= Group::WorthFixing));
    assert!(d.fixes.iter().any(|f| f.title.contains("PHP") && f.group == Group::Upkeep));
}

#[test]
fn large_photos_on_a_fast_server_are_worth_fixing_not_the_cause() {
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    let photo = PageFile {
        name: "a.jpg".into(),
        kind: FileKind::Image,
        bytes: 6 << 20,
        own: true,
        keep_seconds: Some(31_536_000),
        fresh_keep_seconds: None,
        could_save: None,
        unsure: false,
    };
    p.facts.put(&FILES, vec![photo], A);
    p.facts.put(&PAGE_BYTES, 6 << 20, A);
    let d = one(p);
    assert_eq!((d.kind, d.sure), (Kind::LargeFiles, None));
    assert!(d.fixes.iter().all(|f| f.group == Group::WorthFixing));
}

#[test]
fn redirects_are_the_cause_when_they_outlast_the_page_or_tip_it_over() {
    let with = |redirect_ms: f64, server_ms: f64| {
        let mut p = page(HOME, 0.0, 200.0, vec![]);
        let s = Sample { redirect_ms, connect_ms: 50.0, trip_ms: 15.0, server_ms, body_ms: 0.0 };
        p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
        p.facts.put(&REDIRECTS, 3, A);
        one(p).kind
    };
    assert_eq!(with(900.0, 200.0), Kind::Redirects);
    assert_ne!(with(300.0, 200.0), Kind::Redirects);
    // Neither is over its limit alone, but together they are.
    assert_eq!(with(500.0, 450.0), Kind::Redirects);
    assert_eq!(with(350.0, 480.0), Kind::Redirects);
    assert_ne!(with(500.0, 1900.0), Kind::Redirects);
}

#[test]
fn wild_timings_are_not_clear_but_one_odd_visit_is_forgiven() {
    let with = |v: &[f64]| {
        let mut p = page(HOME, 100.0, 150.0, vec![]);
        p.facts.put(&TIMING, timing(50.0, 15.0, v), A);
        one(p).kind
    };
    assert_eq!(with(&[200.0, 1500.0, 3000.0]), Kind::Unclear);
    assert_eq!(with(&[100.0, 110.0, 105.0, 98.0, 2500.0]), Kind::NoSpeedProblem);
}

#[test]
fn a_slow_cart_beside_a_fast_home_page_is_noticed_without_advising_a_cache() {
    let d = run(
        vec![page(HOME, 80.0, 90.0, vec![]), page("https://x.test/cart/", 1900.0, 1950.0, vec![])],
        FactSet::default(),
    );
    assert_eq!((d.kind, d.page), (Kind::SlowPrivatePage, 1));
    assert!(d.fixes.iter().all(|f| f.title != "Turn on page caching"));
}

#[test]
fn a_blocked_page_gets_no_guess() {
    let p = PageFacts { url: HOME.into(), visit: Visit::Blocked("Code 403.".into()), facts: FactSet::default() };
    let d = one(p);
    assert_eq!((d.kind, d.sure, d.fixes.len()), (Kind::Blocked, None, 0));
}

#[test]
fn google_names_the_part_that_takes_longest() {
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    let g = GoogleTest {
        mobile: true,
        score: Some(40),
        main_content_ms: Some(5200.0),
        parts: Some(MainContentParts { server: 200.0, load_delay: 3500.0, load: 1000.0, render_delay: 500.0 }),
        ..Default::default()
    };
    p.facts.put(&GOOGLE, g, Source::Google);
    assert_eq!(one(p.clone()).sure, Some(Sure::Possible));
    p.facts.put(&MAIN_IMAGE_LATE, true, A);
    let d = one(p);
    assert_eq!((d.kind, d.sure), (Kind::HeavyPage, Some(Sure::Likely)));
}

#[test]
fn slow_for_visitors_without_a_reason_still_gives_a_first_step() {
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    let v = VisitorData { page_level: true, main_content_ms: Some(4200.0), ..Default::default() };
    p.facts.put(&VISITORS, v, Source::Google);
    let d = one(p);
    assert_eq!(d.sure, Some(Sure::NotClear));
    assert_eq!(d.fixes[0].title, "Find out what delays the main content");
}

#[test]
fn a_split_that_does_not_add_up_is_not_trusted() {
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    p.facts.put(&BLOCKING_SCRIPTS, 4, A);
    let mut g = GoogleTest { mobile: true, main_content_ms: Some(7000.0), ..Default::default() };
    // The split Google saw on its fast connection adds up to 0.2 s, not 7.
    g.parts = Some(MainContentParts { server: 50.0, load_delay: 20.0, load: 10.0, render_delay: 90.0 });
    p.facts.put(&GOOGLE, g.clone(), Source::Google);
    let d = one(p.clone());
    assert_eq!((d.kind, d.sure), (Kind::HeavyPage, Some(Sure::NotClear)));
    assert!(d.summary.contains("Google didn't say which part"));
    // Even when the server is the largest of parts that don't add up, it isn't named.
    g.parts = Some(MainContentParts { server: 500.0, load_delay: 60.0, load: 70.0, render_delay: 70.0 });
    p.facts.put(&GOOGLE, g.clone(), Source::Google);
    assert!(!one(p.clone()).headline.contains("server"));
    g.savings.load = 2250.0;
    g.image_savings = Some(1_500_000);
    p.facts.put(&GOOGLE, g, Source::Google);
    let d = one(p);
    assert_eq!(d.sure, Some(Sure::Likely));
    assert!(d.headline.contains("images"));
    assert!(d.summary.contains("Google estimates") && !d.summary.contains("largest part"));
}
#[test]
fn a_redirect_is_named_even_when_distance_is_the_larger_part() {
    let mut p = page(HOME, 0.0, 0.0, vec![]);
    let s = Sample { redirect_ms: 1250.0, connect_ms: 900.0, trip_ms: 220.0, server_ms: 450.0, body_ms: 0.0 };
    p.facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
    p.facts.put(&REDIRECTS, 1, A);
    let facts = Facts { site: FactSet::default(), pages: vec![p.clone()] };
    let named = |f: &Facts| {
        let all = checks::run(f, date(2026, 12, 25));
        all.iter().find(|r| r.id == "redirects").unwrap().status
    };
    assert_eq!(named(&facts), Status::Problem, "the results agree with the fix list");
    let mut quick = facts.clone();
    let s = Sample { redirect_ms: 900.0, connect_ms: 50.0, trip_ms: 15.0, server_ms: 100.0, body_ms: 0.0 };
    quick.pages[0].facts.put(&TIMING, Timing { samples: vec![s; 3] }, A);
    assert_eq!(named(&quick), Status::Problem);
    let d = one(p);
    assert_eq!(d.kind, Kind::FarAway);
    assert!(d.summary.contains("A redirect takes 1.2 seconds"), "{}", d.summary);
    assert!(d.fixes.iter().any(|f| f.title == "Send visitors straight to the page"));
}

#[test]
fn passing_only_the_servers_own_limit_is_said_with_that_number() {
    let d = one(page(HOME, 660.0, 680.0, vec![]));
    assert_eq!((d.kind, d.sure), (Kind::NoPageCache, Some(Sure::Possible)));
    assert!(d.summary.contains("The server takes 0.7 seconds to answer, and 0.6 seconds or less is good"));
    assert!(!d.summary.contains("most likely"));
    assert!(d.fixes.iter().all(|f| f.group != Group::LikelyCause));
    assert_eq!(against(612.0, 600.0), "0.62 seconds");
}

#[test]
fn wordpress_is_not_blamed_when_it_was_not_seen() {
    let mut p = page(HOME, 1500.0, 1600.0, vec![]);
    p.facts.put(&WORDPRESS_SEEN, false, A);
    let d = one(p);
    assert!(d.fixes[0].why.starts_with("The website builds"), "{}", d.fixes[0].why);
}

#[test]
fn timing_alone_is_not_called_a_stored_copy() {
    let d = one(page(HOME, 80.0, 1600.0, vec![]));
    assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Possible)));
    assert!(!d.summary.contains("stored copy") && d.summary.contains("only evidence"));
}

#[test]
fn a_week_of_browser_cache_ranks_below_large_images() {
    let titles = |keep: Option<u64>| {
        let photo = PageFile {
            name: "a.jpg".into(),
            kind: FileKind::Image,
            bytes: 1 << 20,
            own: true,
            keep_seconds: keep,
            fresh_keep_seconds: None,
            could_save: None,
            unsure: false,
        };
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        p.facts.put(&FILES, vec![photo], A);
        p.facts.put(&PAGE_BYTES, 1 << 20, A);
        one(p).fixes.into_iter().map(|f| f.title).collect::<Vec<_>>()
    };
    assert_eq!(titles(Some(7 * 86_400)), ["Shrink one large image", checks::KEEP_LONGER]);
    assert_eq!(titles(None), ["Let browsers keep images, styles and scripts", "Shrink one large image"]);
}

#[test]
fn large_images_are_the_job_when_they_are_the_weight() {
    let photo = |n: u64| PageFile {
        name: "a.jpg".into(),
        kind: FileKind::Image,
        bytes: n,
        own: true,
        keep_seconds: Some(31_536_000),
        fresh_keep_seconds: None,
        could_save: None,
        unsure: false,
    };
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    p.facts.put(&FILES, vec![photo(6 << 20)], A);
    p.facts.put(&PAGE_BYTES, 7 << 20, A);
    assert!(one(p).fixes.iter().all(|f| f.title != "Make the page lighter"));
}

#[test]
fn a_slow_build_counts_even_beside_an_almost_slow_normal_visit() {
    let d = one(page(HOME, 590.0, 880.0, vec![]));
    assert_eq!((d.kind, d.sure), (Kind::SlowUncached, Some(Sure::Possible)));
}

#[test]
fn a_cache_that_answers_every_visit_leaves_the_question_open() {
    let mut p = page(HOME, 80.0, 80.0, vec![label(Layer::Hosting, Answer::Hit)]);
    p.facts.put(&CACHE, CacheSeen { skip_failed: true, ..Default::default() }, A);
    let d = one(p);
    assert_eq!(d.kind, Kind::NoSpeedProblem);
    assert_eq!(d.headline, "Normal visits are fast, but the test without a cache failed");
    assert!(d.summary.contains("The cache also answered"), "{}", d.summary);
}
