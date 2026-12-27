//! Checks read facts and give a result. They never touch the network.

mod blocking;
mod database;
mod files;
mod hosting;
mod page;
mod security;
mod wordpress;

pub use blocking::{held_up, slow_file_fix, unblock_how};
pub use database::{AUTOLOAD_HOW, autoload_is_high};
pub use files::{KEEP_LONGER, certain_bytes, kept_briefly, large_images, own_start_videos, poorly_kept};
pub use hosting::php_supported;
pub use page::REDIRECT_SHARE;

use crate::facts::*;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Problem,
    Info,
    Good,
    NotChecked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Page,
    WordPress,
    Database,
    Hosting,
    Security,
    Design,
    Custom,
}

/// Something a person can provide to unlock a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Dashboard,
    Login,
    GoogleKey,
    Server,
}

impl Access {
    pub fn label(self) -> &'static str {
        match self {
            Access::Dashboard => "the two Site Health pages from the WordPress dashboard",
            Access::Login => "a WordPress application password",
            Access::GoogleKey => "a free Google key",
            Access::Server => "access to the hosting server",
        }
    }
}

/// Why something is on the list of fixes. The order is the order fixes appear in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    LikelyCause,
    PossibleCause,
    Unclear,
    Security,
    WorthFixing,
    Upkeep,
    Design,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::LikelyCause => "Likely cause",
            Group::PossibleCause => "Possible cause",
            Group::Unclear => "Not clear yet",
            Group::Security => "Security",
            Group::WorthFixing => "Worth fixing",
            Group::Upkeep => "Upkeep",
            Group::Design => "Design",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub group: Group,
    pub title: String,
    /// What is wrong and why it matters.
    pub why: String,
    pub how: String,
    pub effort: String,
}

pub fn fix(group: Group, title: &str, why: impl Into<String>, how: &str, effort: &str) -> Fix {
    Fix { group, title: title.into(), why: why.into(), how: how.into(), effort: effort.into() }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckResult {
    /// A fixed name, used to compare audits.
    pub id: String,
    pub area: Area,
    pub name: String,
    /// Which page, counting from 0. None for the whole site.
    pub page: Option<usize>,
    pub status: Status,
    /// What we found, in our own words and numbers.
    pub value: String,
    pub source: Option<Source>,
    /// The limit used, and whose it is.
    pub limit: Option<String>,
    /// Extra explanation for the technical report.
    pub note: Option<String>,
    /// For checks that didn't run: any one of these would unlock it.
    pub unlock: Vec<Access>,
    pub fix: Option<Fix>,
}

struct About {
    id: &'static str,
    area: Area,
    name: &'static str,
    limit: Option<&'static str>,
    unlock: &'static [Access],
}

use Access::{Dashboard, GoogleKey, Login, Server};

const DASH: &[Access] = &[Dashboard, Server];
/// Settings that belong to the PHP behind the website, which a server command line can't see.
const ONLY_DASH: &[Access] = &[Dashboard];
const ANY: &[Access] = &[Dashboard, Login, Server];

macro_rules! about {
    ($id:literal, $area:ident, $name:literal, $limit:expr, $unlock:expr) => {
        About { id: $id, area: Area::$area, name: $name, limit: $limit, unlock: $unlock }
    };
}

/// The 25 checks, in the order reports show them.
const CHECKS: [About; 25] = [
    about!(
        "server-response",
        Page,
        "Server response",
        Some(
            "0.8 s for the whole wait, 0.6 s for the server's own answer (Google). 1.8 s until the whole page has arrived (ours)"
        ),
        &[]
    ),
    about!(
        "page-cache",
        Page,
        "Page cache",
        Some("A label that says a stored copy was sent, or a clearly faster normal visit (our own rule)"),
        &[]
    ),
    about!(
        "compression",
        Page,
        "Compression",
        Some("Text files of 1.4 KiB or more that would shrink by 10% (Google)"),
        &[]
    ),
    about!(
        "browser-cache",
        Page,
        "Browser caching",
        Some("A year or longer for files that never change (Google)"),
        &[]
    ),
    about!(
        "page-size",
        Page,
        "Size of files named in the page",
        Some("Target 1,600 KiB, flagged above 5,000 KiB (Google)"),
        &[]
    ),
    about!(
        "images",
        Page,
        "Images",
        Some("300 KB for one image (our own limit). Google advises against loading the main image late"),
        &[]
    ),
    about!(
        "blocking-files",
        Page,
        "Scripts and styles",
        Some(
            "No scripts without defer or async before the first content, and something on screen within 1.8 s (Google). At most 5 style files (our own limit)"
        ),
        &[]
    ),
    about!("missing-files", Page, "Missing files", Some("None (our own limit)"), &[]),
    about!(
        "redirects",
        Page,
        "Redirects",
        Some("Fewer than two (Google), and none that makes the wait too long (our own rule)"),
        &[]
    ),
    about!(
        "google-score",
        Page,
        "Google speed score",
        Some("90 or more is good, 50 to 89 needs work (Google)"),
        &[GoogleKey]
    ),
    about!("wordpress-version", WordPress, "WordPress version", Some("The latest version (WordPress)"), ANY),
    about!("plugins", WordPress, "Plugins", Some("No updates waiting and no unused plugins (WordPress)"), ANY),
    about!(
        "theme",
        WordPress,
        "Theme",
        Some("No updates waiting and at most one spare theme (WordPress)"),
        &[Dashboard, Login]
    ),
    about!("memory-limit", WordPress, "Memory limit", Some("256 MB, or 512 MB for shops and page builders"), ONLY_DASH),
    about!("debug-mode", WordPress, "Debug mode", Some("Off on live sites (WordPress)"), ONLY_DASH),
    about!("scheduled-tasks", WordPress, "Scheduled tasks", Some("Site Health's own result"), ONLY_DASH),
    about!("database-size", Database, "Database size", None, ANY),
    about!("autoloaded-options", Database, "Settings loaded on every page", Some("800 KB (WordPress)"), DASH),
    about!("object-cache", Database, "Object cache", Some("Site Health's suggestion, a weak clue"), ONLY_DASH),
    about!("leftover-data", Database, "Old revisions and expired data", None, &[Server]),
    about!(
        "php-version",
        Hosting,
        "PHP version",
        Some("Supported by PHP's makers. WordPress's hosting team recommends 8.4 or newer"),
        // A server's command line often runs another PHP than the website, so it can't tell.
        &[Dashboard, Login]
    ),
    about!("php-code-cache", Hosting, "PHP code cache", Some("On"), ONLY_DASH),
    about!(
        "server-load",
        Hosting,
        "Server load and free memory",
        Some("Load below 1 per core, 10% memory free (our own limits)"),
        &[Server]
    ),
    about!(
        "disk-space",
        Hosting,
        "Disk space",
        Some("Below 100 MB is a warning, below 20 MB is critical (WordPress)"),
        DASH
    ),
    about!("php-errors", Hosting, "Repeated errors in the PHP log", Some("None"), &[Server]),
];

pub const TOTAL: usize = CHECKS.len();
const MB: u64 = 1024 * 1024;
const DAY: u64 = 86_400;

fn about(id: &str) -> &'static About {
    CHECKS.iter().find(|c| c.id == id).expect("known check")
}

struct Out {
    status: Status,
    value: String,
    source: Option<Source>,
    note: Option<String>,
    fix: Option<Fix>,
}

impl Out {
    fn new(status: Status, value: impl Into<String>) -> Self {
        Out { status, value: value.into(), source: None, note: None, fix: None }
    }
    fn note(mut self, n: impl Into<String>) -> Self {
        self.note = Some(n.into());
        self
    }
    fn fix(mut self, f: Fix) -> Self {
        self.fix = Some(f);
        self
    }
    fn from<T>(mut self, facts: &FactSet, key: &Key<T>) -> Self {
        self.source = facts.source(key);
        self
    }
}

fn result(id: &str, page: Option<usize>, out: Option<Out>, why_not: impl FnOnce() -> String) -> CheckResult {
    let a = about(id);
    let out = out.unwrap_or_else(|| Out::new(Status::NotChecked, why_not()));
    CheckResult {
        id: a.id.into(),
        area: a.area,
        name: a.name.into(),
        page,
        status: out.status,
        value: out.value,
        source: out.source,
        limit: a.limit.map(Into::into),
        note: out.note,
        unlock: if out.status == Status::NotChecked { a.unlock.to_vec() } else { vec![] },
        fix: out.fix,
    }
}

/// Runs every check the facts allow. The rest say why they didn't run.
pub fn run(facts: &Facts, today: Date) -> Vec<CheckResult> {
    let mut all = vec![];
    for (i, page) in facts.pages.iter().enumerate() {
        page_checks(page, facts, i, &mut all);
    }
    site_checks(&facts.site, today, &mut all);
    all.extend(security::results(&facts.site));
    all
}

fn page_checks(page: &PageFacts, facts: &Facts, i: usize, all: &mut Vec<CheckResult>) {
    let f = &page.facts;
    let wordpress = facts.wordpress();
    let why = |id: &'static str| {
        move || match (&page.visit, id) {
            (_, "google-score") => f.why_missing(&GOOGLE).unwrap_or("Needs a free Google key.").to_string(),
            (Visit::Blocked(why), _) => format!("Blocked. {why}"),
            (Visit::Failed(why), _) => format!("The page didn't load. {why}"),
            _ => "This couldn't be measured.".to_string(),
        }
    };
    let mut add = |id: &'static str, out: Option<Out>| all.push(result(id, Some(i), out, why(id)));
    add("server-response", page::server_response(f));
    add("page-cache", page::page_cache(f, &facts.site));
    add("compression", files::compression(f, wordpress));
    add("browser-cache", files::browser_cache(f, wordpress));
    add("page-size", files::page_size(f));
    add("images", files::image_files(f));
    add("blocking-files", blocking::blocking(f, wordpress));
    add("missing-files", files::missing_files(f));
    add("redirects", page::redirects(f));
    add("google-score", page::google(f));
}

fn needs(id: &'static str) -> String {
    let options: Vec<&str> = about(id).unlock.iter().map(|a| a.label()).collect();
    format!("Needs {}.", options.join(", or "))
}

fn site_checks(f: &FactSet, today: Date, all: &mut Vec<CheckResult>) {
    let mut add = |id: &'static str, why: Option<&str>, out: Option<Out>| {
        all.push(result(id, None, out, || why.map_or_else(|| needs(id), Into::into)));
    };
    add("wordpress-version", f.why_missing(&WP_VERSION), wordpress::version(f));
    add("plugins", f.why_missing(&PLUGINS), wordpress::plugins(f));
    add("theme", f.why_missing(&THEMES), wordpress::themes(f));
    add("memory-limit", f.why_missing(&MEMORY_LIMIT), wordpress::memory(f));
    add("debug-mode", f.why_missing(&DEBUG), wordpress::debug(f));
    add("scheduled-tasks", f.why_missing(&CRON_STATUS), wordpress::scheduled(f));
    add("database-size", f.why_missing(&DB_BYTES), database::size(f));
    add("autoloaded-options", f.why_missing(&AUTOLOAD_STATUS), database::autoload(f));
    add("object-cache", f.why_missing(&OBJECT_CACHE_STATUS), database::object_cache(f));
    add("leftover-data", f.why_missing(&REVISIONS), database::leftovers(f));
    add("php-version", f.why_missing(&PHP_VERSION), hosting::php(f, today));
    add("php-code-cache", f.why_missing(&OPCACHE), hosting::opcache(f));
    add("server-load", f.why_missing(&LOAD_PER_CORE), hosting::load(f));
    add("disk-space", f.why_missing(&DISK_STATUS), hosting::disk(f));
    add("php-errors", f.why_missing(&PHP_ERRORS), hosting::errors(f));
}

/// How many of the 25 checks ran, and how they came out. With several pages, a check
/// counts once, by its worst result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub ran: usize,
    pub total: usize,
    pub problems: usize,
    pub info: usize,
    pub good: usize,
}

pub fn tally(results: &[CheckResult]) -> Tally {
    let mut t = Tally { total: TOTAL, ..Default::default() };
    for c in &CHECKS {
        let all: Vec<Status> = results.iter().filter(|r| r.id == c.id).map(|r| r.status).collect();
        if all.contains(&Status::Problem) {
            t.problems += 1;
        } else if all.contains(&Status::Info) {
            t.info += 1;
        } else if all.contains(&Status::Good) {
            t.good += 1;
        }
    }
    t.ran = t.problems + t.info + t.good;
    t
}

#[cfg(test)]
mod tests;
