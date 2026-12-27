//! The checks of the whole site, with a value on either side of each limit.

use super::*;
use Status::{Good, Info, NotChecked, Problem};

type Put<'a> = &'a dyn Fn(&mut FactSet);

const DAY_OF_TEST: Date = Date::constant(2026, 12, 25);

fn check(id: &str, put: Put) -> CheckResult {
    let mut facts = Facts::default();
    put(&mut facts.site);
    run(&facts, DAY_OF_TEST).into_iter().find(|r| r.id == id).unwrap()
}

/// Each row: the facts, then the status, the value and the title of the fix they must give.
fn expect(id: &str, rows: &[(Put, Status, &str, &str)]) {
    for (put, status, value, title) in rows {
        let r = check(id, put);
        let fix = r.fix.map_or(String::new(), |f| f.title);
        assert_eq!((r.status, r.value.as_str(), fix.as_str()), (*status, *value, *title), "{id}");
    }
}

fn put<T: serde::Serialize>(f: &mut FactSet, key: &Key<T>, value: T) {
    f.put(key, value, Source::Dashboard);
}

#[test]
fn wordpress_itself() {
    let facts = |latest: Option<bool>| {
        move |f: &mut FactSet| {
            put(f, &WP_VERSION, "7.0".into());
            if let Some(l) = latest {
                put(f, &WP_LATEST, l);
            }
        }
    };
    expect(
        "wordpress-version",
        &[
            (&facts(Some(true)), Good, "7.0, the latest", ""),
            (&facts(Some(false)), Problem, "7.0, an update is waiting", "Update WordPress"),
            (&facts(None), Info, "7.0. This access doesn't say whether it's the latest", ""),
        ],
    );
}

#[test]
fn plugins_by_the_numbers() {
    let facts = |inactive: u64, old: Option<u64>, status: Option<Health>, multisite: bool| {
        move |f: &mut FactSet| {
            put(f, &PLUGINS_ACTIVE, 12);
            put(f, &PLUGINS_INACTIVE, inactive);
            put(f, &MULTISITE, multisite);
            if let Some(n) = old {
                put(f, &PLUGINS_OUTDATED, n);
            }
            if let Some(s) = status {
                put(f, &PLUGINS_STATUS, s);
            }
        }
    };
    let critical = Some(Health::Critical);
    let two = "12 active, 3 with updates waiting, 2 inactive";
    let word = "12 active. WordPress says updates are waiting";
    let unknown = "12 active. This access doesn't say whether they're up to date";
    expect(
        "plugins",
        &[
            (&facts(0, Some(0), None, false), Good, "12 active", ""),
            (&facts(0, None, Some(Health::Good), false), Good, "12 active", ""),
            (&facts(0, None, None, false), Info, unknown, ""),
            (&facts(0, Some(1), None, false), Problem, "12 active, 1 with updates waiting", "Update one plugin"),
            (&facts(2, Some(3), None, false), Problem, two, "Update three plugins and remove two"),
            (&facts(0, None, critical, false), Problem, word, "Update the plugins"),
            (&facts(1, Some(0), None, false), Problem, "12 active, 1 inactive", "Remove one unused plugin"),
            // On a network, a plugin that is off here can be on for another site.
            (&facts(1, Some(0), None, true), Good, "12 active, 1 inactive", ""),
        ],
    );
    let why = |inactive: u64| check("plugins", &facts(inactive, Some(1), None, false)).fix.unwrap().why;
    assert_eq!(why(0), "One plugin has an update waiting. Updates often fix security holes.");
    assert!(why(1).ends_with("One is switched off but still installed."));
    assert!(why(2).ends_with("Two are switched off but still installed."));
}

#[test]
fn plugins_and_themes_by_site_healths_word_alone() {
    let word = |key: &'static Key<Health>, s: Health| move |f: &mut FactSet| put(f, key, s);
    let plugins = |s| word(&PLUGINS_STATUS, s);
    expect(
        "plugins",
        &[
            (&plugins(Health::Good), Good, "Up to date, none unused", ""),
            (&plugins(Health::Recommended), Problem, "Unused plugins are installed", "Remove unused plugins"),
            (&plugins(Health::Critical), Problem, "Updates are waiting", "Update the plugins"),
        ],
    );
    let themes = |s| word(&THEMES_STATUS, s);
    expect(
        "theme",
        &[
            (&themes(Health::Good), Good, "Up to date", ""),
            (&themes(Health::Recommended), Good, "Up to date", ""),
            (&themes(Health::Critical), Problem, "An update is waiting", "Update the theme"),
        ],
    );
}

#[test]
fn themes_by_the_numbers() {
    let facts = |inactive: u64, old: Option<u64>, status: Option<Health>, multisite: bool| {
        move |f: &mut FactSet| {
            put(f, &THEMES_INACTIVE, inactive);
            put(f, &MULTISITE, multisite);
            if let Some(n) = old {
                put(f, &THEMES_OUTDATED, n);
            }
            if let Some(s) = status {
                put(f, &THEMES_STATUS, s);
            }
        }
    };
    let unknown = "This access doesn't say whether it's up to date";
    expect(
        "theme",
        &[
            (&facts(0, Some(0), None, false), Good, "Up to date", ""),
            (&facts(0, Some(1), None, false), Problem, "1 update waiting", "Update the theme"),
            (&facts(1, Some(0), None, false), Good, "Up to date", ""),
            (&facts(2, Some(0), None, false), Problem, "2 unused copies", "Remove unused themes"),
            (&facts(5, Some(0), None, true), Good, "Up to date", ""),
            (&facts(1, None, None, false), Info, unknown, ""),
            (&facts(1, None, Some(Health::Good), false), Good, "Up to date", ""),
        ],
    );
}

#[test]
fn debug_mode_is_a_security_matter_once_visitors_can_see_errors() {
    let facts = |on: bool, shown: bool| {
        move |f: &mut FactSet| {
            put(f, &DEBUG, on);
            put(f, &DEBUG_DISPLAY, shown);
        }
    };
    let word = |s: Health| move |f: &mut FactSet| put(f, &DEBUG_STATUS, s);
    let shown = "On, and errors may be shown to visitors";
    expect(
        "debug-mode",
        &[
            (&facts(false, true), Good, "Off", ""),
            (&facts(true, false), Problem, "On", "Turn off debug mode"),
            (&facts(true, true), Problem, shown, "Turn off debug mode"),
            (&word(Health::Good), Good, "Off", ""),
            (&word(Health::Recommended), Problem, "On", "Turn off debug mode"),
            (&word(Health::Critical), Problem, shown, "Turn off debug mode"),
        ],
    );
    let group = |put: Put| check("debug-mode", put).fix.map(|f| f.group);
    assert_eq!(group(&facts(true, false)), Some(Group::Upkeep));
    assert_eq!(group(&facts(true, true)), Some(Group::Security));
}

#[test]
fn scheduled_tasks() {
    let title = "Get scheduled tasks running on time";
    let word = |s: Health| move |f: &mut FactSet| put(f, &CRON_STATUS, s);
    let late = |n: u64| move |f: &mut FactSet| put(f, &CRON_LATE, n);
    expect(
        "scheduled-tasks",
        &[
            (&word(Health::Good), Good, "On time", ""),
            (&word(Health::Recommended), Problem, "At least one is late or failed", title),
            (&word(Health::Critical), Info, "WordPress couldn't check them", ""),
            (&late(0), Good, "On time", ""),
            (&late(1), Problem, "1 task over an hour late", title),
        ],
    );
}

#[test]
fn the_database() {
    let size = "About 50 MB, the database's own estimate";
    expect("database-size", &[(&|f| put(f, &DB_BYTES, 50 * MB), Info, size, "")]);

    let title = "Cut down the settings loaded on every page";
    let bytes = |n: u64| move |f: &mut FactSet| put(f, &AUTOLOAD_BYTES, n);
    let word = |s: Health| move |f: &mut FactSet| put(f, &AUTOLOAD_STATUS, s);
    expect(
        "autoloaded-options",
        &[
            (&bytes(700_000), Good, "About 684 KB", ""),
            (&bytes(900_000), Problem, "About 879 KB", title),
            (&word(Health::Good), Good, "Within WordPress's limit", ""),
            (&word(Health::Critical), Problem, "More than WordPress advises", title),
        ],
    );

    let on = |on: bool| move |f: &mut FactSet| put(f, &OBJECT_CACHE, on);
    let word = |s: Health| move |f: &mut FactSet| put(f, &OBJECT_CACHE_STATUS, s);
    expect(
        "object-cache",
        &[
            (&on(true), Good, "In use", ""),
            (&on(false), Info, "Not in use", ""),
            (&word(Health::Good), Good, "In use, or not needed for a site this size", ""),
            (&word(Health::Recommended), Info, "WordPress suggests one", ""),
        ],
    );

    let old = |f: &mut FactSet| {
        put(f, &REVISIONS, 1);
        put(f, &EXPIRED, 7);
    };
    expect("leftover-data", &[(&old, Info, "1 old revision and 7 expired entries of temporary data", "")]);
}

#[test]
fn php_itself() {
    let version = |v: &'static str| move |f: &mut FactSet| put(f, &PHP_VERSION, v.into());
    let title = "Move to a newer version of PHP";
    expect(
        "php-version",
        &[
            (&version("8.1.30"), Problem, "8.1, no longer supported", title),
            (&version("8.3.1"), Info, "8.3, still supported. 8.4 or newer is recommended", ""),
            (&version("8.4.1"), Good, "8.4", ""),
        ],
    );
    let cache = |on: bool| move |f: &mut FactSet| put(f, &OPCACHE, on);
    expect(
        "php-code-cache",
        &[(&cache(true), Good, "On", ""), (&cache(false), Problem, "Off", "Turn on the PHP code cache")],
    );
    let errors = |total: u64, most: u64| {
        move |f: &mut FactSet| {
            put(f, &PHP_ERRORS, total);
            put(f, &PHP_ERRORS_REPEATED, most);
        }
    };
    let repeated = "9 recent lines, the most common one 2 times";
    expect(
        "php-errors",
        &[
            (&errors(0, 0), Good, "None found", ""),
            (&errors(3, 1), Info, "3 recent lines, none repeated", ""),
            (&errors(9, 2), Problem, repeated, "Look into repeated PHP errors"),
        ],
    );
}

#[test]
fn the_server_is_busy_by_load_or_by_memory() {
    let title = "Ask the host about the busy server";
    let both = |load: f64, free: f64| {
        move |f: &mut FactSet| {
            put(f, &LOAD_PER_CORE, load);
            put(f, &MEMORY_FREE_PERCENT, free);
        }
    };
    expect(
        "server-load",
        &[
            (&both(0.9, 11.0), Good, "Load 0.9 per core, 11% of memory free", ""),
            (&both(1.1, 11.0), Problem, "Load 1.1 per core, 11% of memory free", title),
            (&both(0.9, 9.0), Problem, "Load 0.9 per core, 9% of memory free", title),
            (&|f| put(f, &MEMORY_FREE_PERCENT, 50.0), Good, "50% of memory free", ""),
        ],
    );
}

#[test]
fn disk_space() {
    let title = "Free up disk space";
    let free = |mb: u64| move |f: &mut FactSet| put(f, &DISK_FREE_BYTES, mb * MB);
    let word = |s: Health| move |f: &mut FactSet| put(f, &DISK_STATUS, s);
    expect(
        "disk-space",
        &[
            (&free(90), Problem, "90 MB free", title),
            (&free(110), Good, "110 MB free", ""),
            (&word(Health::Good), Good, "At least 100 MB free", ""),
            (&word(Health::Recommended), Problem, "Below 100 MB free, or WordPress couldn't tell", title),
            (&word(Health::Critical), Problem, "Below 20 MB free", title),
        ],
    );
}

#[test]
fn site_healths_security_results_are_passed_on() {
    let said = |test: &str, status: Health| SecurityResult { test: test.into(), status };
    let mut facts = Facts::default();
    let all = vec![
        said("https_status", Health::Good),
        said("insecure_registration", Health::Critical),
        said("background_updates", Health::Recommended),
        said("something_new", Health::Critical),
    ];
    put(&mut facts.site, &SECURITY, all);
    let results = run(&facts, DAY_OF_TEST);
    let extra: Vec<_> = results
        .iter()
        .filter(|r| r.area == Area::Security)
        .map(|r| (r.id.as_str(), r.status, r.fix.as_ref().map(|f| f.group)))
        .collect();
    let expected = [
        ("security-https-status", Good, None),
        ("security-insecure-registration", Problem, Some(Group::Security)),
        ("security-background-updates", Problem, Some(Group::Upkeep)),
    ];
    assert_eq!(extra, expected);
}

#[test]
fn a_check_that_cannot_run_says_what_it_needs() {
    let r = check("server-load", &|_| {});
    assert_eq!((r.status, r.value.as_str()), (NotChecked, "Needs access to the hosting server."));
    assert_eq!(r.unlock, [Access::Server]);
    let words = [Access::Dashboard, Access::Login, Access::GoogleKey].map(Access::label);
    assert!(words[0].contains("Site Health pages") && words[1].contains("application password"));
    assert!(words[2].contains("Google key"));
}
