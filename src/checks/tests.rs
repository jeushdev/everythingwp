//! What each check says for the facts it gets.

mod page;
mod site;

use super::*;
use jiff::civil::date;

#[test]
fn php_support_follows_the_calendar() {
    let day = date(2026, 12, 25);
    assert_eq!(php_supported("7.4.33", day), Some(false));
    assert_eq!(php_supported("8.1.2", day), Some(false));
    assert_eq!(php_supported("8.2.30", day), Some(true));
    assert_eq!(php_supported("8.2.30", date(2027, 1, 1)), Some(false));
    assert_eq!(php_supported("8.10.0", day), Some(true));
    assert_eq!(php_supported("unknown", day), None);
}

#[test]
fn nothing_known_means_nothing_judged() {
    let facts = Facts {
        pages: vec![PageFacts {
            url: "https://x.test/".into(),
            visit: Visit::Blocked("No.".into()),
            facts: FactSet::default(),
        }],
        ..Default::default()
    };
    let r = run(&facts, date(2026, 12, 25));
    assert_eq!(r.len(), TOTAL);
    assert!(r.iter().all(|r| r.status == Status::NotChecked && r.fix.is_none()));
    assert_eq!(tally(&r), Tally { total: 25, ..Default::default() });
}

#[test]
fn an_image_we_cannot_size_is_never_called_large() {
    let photo = |unsure: bool, bytes: u64| PageFile {
        name: "a.jpg".into(),
        kind: FileKind::Image,
        bytes,
        own: true,
        keep_seconds: None,
        fresh_keep_seconds: None,
        could_save: None,
        unsure,
    };
    let judge = |files: Vec<PageFile>| {
        let mut f = FactSet::default();
        f.put(&PAGE_BYTES, files.iter().map(|x| x.bytes).sum(), Source::Address);
        f.put(&FILES, files, Source::Address);
        let (i, p) = (files::image_files(&f).unwrap(), files::page_size(&f).unwrap());
        (i.status, i.value, p.status, p.value, p.fix.is_some())
    };
    let mb = 1024 * 1024;
    let (images, said, page, size, fix) = judge(vec![photo(true, 6 * mb)]);
    assert_eq!((images, page, fix), (Status::Info, Status::Info, false), "{said}");
    assert!(said.starts_with("Can't tell") && size.starts_with("About 6"), "{said}, {size}");
    let (images, said, ..) = judge(vec![photo(true, 9000), photo(false, 9000)]);
    assert!(images == Status::Good && said.contains("1 of 2 images are estimates"), "{said}");
    let (images, said, page, size, fix) = judge(vec![photo(true, 2 * mb), photo(false, 6 * mb)]);
    assert_eq!((images, page, fix), (Status::Problem, Status::Problem, true));
    assert!(
        said.starts_with("1 large file, 6") && said.contains("One more may be") && size.starts_with("About 8"),
        "{said}, {size}"
    );
}

#[test]
fn files_kept_briefly_are_not_called_unkept() {
    let judge = |times: &[Option<u64>]| {
        let file = |t: &Option<u64>| PageFile {
            name: "a.css".into(),
            kind: FileKind::Style,
            bytes: 10,
            own: true,
            keep_seconds: *t,
            fresh_keep_seconds: None,
            could_save: None,
            unsure: false,
        };
        let mut f = FactSet::default();
        f.put(&FILES, times.iter().map(file).collect(), Source::Address);
        let out = files::browser_cache(&f, true).unwrap();
        (out.status, out.value, out.fix.map(|x| (x.title, x.why)))
    };
    let week = Some(7 * DAY);
    let (status, value, fix) = judge(&[week, week]);
    let (title, why) = fix.unwrap();
    assert_eq!((status, value.as_str()), (Status::Problem, "On, but only 7 days on 2 of 2 files"));
    assert_eq!(title, KEEP_LONGER);
    assert!(why.contains("only 7 days") && !why.contains("doesn't tell"));

    let (_, value, fix) = judge(&[None, Some(0), week, Some(DAY)]);
    let why = fix.unwrap().1;
    assert_eq!(value, "Not set on 2 of 4 files, and 7 days or less on 2");
    assert!(why.starts_with("2 files") && why.ends_with("keep 2 more for 7 days or less."));

    assert_eq!(judge(&[Some(365 * DAY)]).0, Status::Good);
}

#[test]
fn php_memory_is_judged_by_what_the_site_runs() {
    let mut f = FactSet::default();
    f.put(&MEMORY_LIMIT, 256 * MB, Source::Dashboard);
    assert_eq!(wordpress::memory(&f).unwrap().status, Status::Good);
    let shop = Extension { name: "WooCommerce".into(), version: None, update: None, active: true };
    f.put(&PLUGINS, vec![shop], Source::Dashboard);
    assert_eq!(wordpress::memory(&f).unwrap().status, Status::Problem);
}

#[test]
fn a_large_site_health_total_is_judged_by_wordpress() {
    let mut f = FactSet::default();
    f.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
    f.put(&AUTOLOAD_BYTES, 2 * MB, Source::Dashboard);
    let out = database::autoload(&f).unwrap();
    assert_eq!((out.status, out.value.as_str()), (Status::Problem, "About 2 MB"));
}
