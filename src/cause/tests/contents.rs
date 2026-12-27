//! What we say about a page whose server is fast: its files, Google's test and single slow visits.

use super::*;

/// A fast page with these files.
fn with_files(files: Vec<PageFile>) -> PageFacts {
    let mut p = page(HOME, 80.0, 90.0, vec![]);
    p.facts.put(&PAGE_BYTES, files.iter().map(|x| x.bytes).sum::<u64>(), A);
    p.facts.put(&FILES, files, A);
    p
}

#[test]
fn one_slow_file_keeps_the_page_blank() {
    let with = |ms: f64, arrived: bool| {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let slow = SlowFile { name: "a.css".into(), kind: FileKind::Style, from: None, through: None, ms, arrived };
        p.facts.put(&SLOW_BLOCKING_FILE, slow, A);
        one(p)
    };
    let d = with(3000.0, true);
    assert_eq!((d.kind, d.sure), (Kind::HeldUp, Some(Sure::Likely)));
    assert_eq!(d.headline, "One slow file keeps your home page blank");
    assert!(d.summary.contains("That takes 3.0 seconds"), "{}", d.summary);
    assert_eq!(d.fixes[0].title, "Speed up the file that keeps the page blank");
    assert!(with(10_000.0, false).summary.contains("It hadn't arrived after 10.0 seconds"));
    // The page takes about 0.15 seconds, and something should be on screen within 1.8.
    assert_eq!(with(1600.0, true).kind, Kind::NoSpeedProblem);
    assert_eq!(with(1700.0, true).kind, Kind::HeldUp);
}

#[test]
fn a_heavy_page_is_named_by_its_images_or_by_its_weight() {
    let image = |kb: u64| file(FileKind::Image, kb * 1024);
    let script = |kb: u64| file(FileKind::Script, kb * 1024);
    let kind = |files: Vec<PageFile>| one(with_files(files)).kind;
    // Without a large image, only the whole weight counts.
    assert_eq!(kind(vec![script(4900)]), Kind::NoSpeedProblem);
    assert_eq!(kind(vec![script(5100)]), Kind::LargeFiles);
    // With one, a third of that is enough.
    assert_eq!(kind(vec![image(400), script(1100)]), Kind::NoSpeedProblem);
    assert_eq!(kind(vec![image(400), script(1300)]), Kind::LargeFiles);
    assert_eq!(kind(vec![image(200), script(1500)]), Kind::NoSpeedProblem);
}

#[test]
fn making_the_page_lighter_is_advised_when_the_images_are_not_enough() {
    let titles = |files: Vec<PageFile>, cut: bool| {
        let mut p = with_files(files);
        p.facts.put(&PAGE_CUT, cut, A);
        one(p).fixes.into_iter().map(|f| f.title).collect::<Vec<_>>()
    };
    let image = file(FileKind::Image, 2 << 20);
    let script = |mb: u64| file(FileKind::Script, mb << 20);
    let lighter = |all: &[String]| all.iter().position(|t| t == "Make the page lighter");
    assert_eq!(lighter(&titles(vec![image.clone(), script(4)], false)), None);
    let all = titles(vec![image.clone(), script(6)], false);
    assert_eq!(lighter(&all), Some(all.len() - 1), "last, as the other repairs may already do it: {all:?}");
    assert!(lighter(&titles(vec![script(6)], false)).is_some());
    // Smaller images don't help a page whose own code is too long to read to the end.
    let all = titles(vec![image, script(4)], true);
    assert!(all.iter().any(|t| t == "Find out why the page itself is so long"), "{all:?}");
}

#[test]
fn a_video_that_starts_by_itself_is_mentioned_once_it_is_heavy() {
    let summary = |bytes: u64| one(with_files(vec![file(FileKind::Video, bytes)])).summary;
    assert!(!summary(1_900_000).contains("video"));
    assert!(summary(3 << 20).contains("One video starts by itself on this page, up to 3 MB to download."));
}

#[test]
fn a_slow_very_first_visit_is_told_and_named_in_the_headline() {
    let with = |first: f64, normal: f64, skip: f64| {
        let mut p = page(HOME, normal, skip, vec![]);
        p.facts.put(&FIRST_VISIT, timing(50.0, 15.0, &[first]).samples[0], A);
        one(p)
    };
    let slow = "The first visit was slow, and the ones after it were fast";
    let d = with(4000.0, 100.0, 200.0);
    assert_eq!((d.kind, d.headline.as_str()), (Kind::NoSpeedProblem, slow));
    assert!(d.summary.contains("On our very first visit the server took 4.0 seconds to answer, and later about 0.1"));
    // Below a second it's never far, and above it must be twice the slower kind of visit.
    let d = with(950.0, 100.0, 200.0);
    assert!(d.headline != slow && !d.summary.contains("very first visit"));
    assert!(with(1050.0, 100.0, 200.0).summary.contains("very first visit"));
    assert!(!with(2900.0, 100.0, 1500.0).summary.contains("very first visit"));
    // Another cause keeps its own headline.
    let d = with(5000.0, 100.0, 1500.0);
    assert_eq!(d.kind, Kind::SlowUncached);
    assert!(d.headline != slow && d.summary.contains("very first visit"));
    assert_ne!(one(page(HOME, 100.0, 200.0, vec![])).headline, slow);
}

#[test]
fn real_visitors_count_for_more_than_googles_test_unless_only_that_has_the_parts() {
    let late = |main: &str| MainContentParts {
        server: 200.0,
        load_delay: if main == "delay" { 3000.0 } else { 300.0 },
        load: if main == "load" { 3000.0 } else { 300.0 },
        render_delay: if main == "render" { 3000.0 } else { 300.0 },
    };
    let with = |visitors: Option<MainContentParts>, google: Option<MainContentParts>| {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let v = VisitorData { page_level: true, main_content_ms: Some(4200.0), parts: visitors, ..Default::default() };
        p.facts.put(&VISITORS, v, Source::Google);
        let g = GoogleTest { mobile: true, main_content_ms: Some(3800.0), parts: google, ..Default::default() };
        p.facts.put(&GOOGLE, g, Source::Google);
        one(p)
    };
    let d = with(Some(late("load")), Some(late("render")));
    assert_eq!(d.headline, "Your page's images take too long to download");
    assert!(d.summary.contains("for a quarter of real visits on phones, the main content takes 4.2 seconds or longer"));
    let d = with(None, Some(late("render")));
    assert_eq!(d.headline, "Scripts and styles hold your page up");
    assert!(d.summary.contains("in Google's mobile test, the main content takes 3.8 seconds to show"), "{}", d.summary);
}

#[test]
fn a_cause_google_names_is_likely_only_when_we_saw_it_too() {
    let google = |main: &str| {
        let mut p = page(HOME, 80.0, 90.0, vec![]);
        let time = |part: &str| if main == part { 3000.0 } else { 300.0 };
        let parts =
            MainContentParts { server: 200.0, load_delay: 300.0, load: time("load"), render_delay: time("render") };
        let g =
            GoogleTest { mobile: true, main_content_ms: Some(parts.total()), parts: Some(parts), ..Default::default() };
        p.facts.put(&GOOGLE, g, Source::Google);
        p
    };
    let sure = |main: &str, put: &dyn Fn(&mut FactSet)| {
        let mut p = google(main);
        put(&mut p.facts);
        let d = one(p);
        assert_eq!(d.kind, Kind::HeavyPage);
        d.sure
    };
    assert_eq!(sure("render", &|_| {}), Some(Sure::Possible));
    assert_eq!(sure("render", &|f| f.put(&BLOCKING_SCRIPTS, 1, A)), Some(Sure::Likely));
    assert_eq!(sure("render", &|f| f.put(&BLOCKING_STYLES, 4, A)), Some(Sure::Possible));
    assert_eq!(sure("render", &|f| f.put(&BLOCKING_STYLES, 6, A)), Some(Sure::Likely));
    let image = |kb: u64| move |f: &mut FactSet| f.put(&FILES, vec![file(FileKind::Image, kb * 1024)], A);
    assert_eq!(sure("load", &image(200)), Some(Sure::Possible));
    assert_eq!(sure("load", &image(400)), Some(Sure::Likely));
    let saves = |bytes: u64| {
        move |f: &mut FactSet| {
            let g = GoogleTest { image_savings: Some(bytes), ..f.get(&GOOGLE).unwrap() };
            f.put(&GOOGLE, g, Source::Google);
        }
    };
    assert_eq!(sure("load", &saves(90_000)), Some(Sure::Possible));
    assert_eq!(sure("load", &saves(110_000)), Some(Sure::Likely));
}

#[test]
fn the_wait_is_told_by_the_limit_it_passes() {
    // 0.9 seconds in all with 0.7 at the server passes both, and visitors feel the whole wait.
    let mut p = page(HOME, 0.0, 0.0, vec![]);
    p.facts.put(&TIMING, timing(200.0, 15.0, &[700.0; 3]), A);
    p.facts.put(&TIMING_UNCACHED, timing(200.0, 15.0, &[700.0; 3]), A);
    assert!(one(p).summary.contains("Visitors wait 0.9 seconds before anything can appear"));
}

#[test]
fn uneven_visits_ask_for_another_audit() {
    let mut p = page(HOME, 100.0, 150.0, vec![]);
    p.facts.put(&TIMING, timing(50.0, 15.0, &[200.0, 1500.0, 3000.0]), A);
    let d = one(p);
    assert_eq!(d.headline, "The site's speed changed too much between visits to name a cause");
    assert_eq!(d.fixes[0].title, "Run the audit again");
}

#[test]
fn shop_pages_are_called_by_their_name() {
    for (path, name) in [
        ("", "home page"),
        ("cart/", "cart page"),
        ("en/basket/", "cart page"),
        ("checkout/", "checkout page"),
        ("my-account/", "account page"),
        ("cartoons/", "page"),
    ] {
        assert_eq!(page_name(&format!("{HOME}{path}")), name);
    }
}

#[test]
fn how_sure_we_are_has_plain_words() {
    let words = [Sure::Likely, Sure::Possible, Sure::NotClear].map(Sure::label);
    assert_eq!(words, ["Likely", "Possible", "Not clear"]);
}
