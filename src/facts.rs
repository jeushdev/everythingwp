//! Facts: one typed list that every kind of access writes to and every check reads from.
//!
//! A fact remembers where it came from. A missing fact can remember why it is missing.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::marker::PhantomData;

/// The kinds of access. The order is also how much we trust them when two disagree:
/// a later one wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Address,
    Google,
    Login,
    Dashboard,
    Server,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Address => "Website address",
            Source::Google => "Google speed test",
            Source::Login => "WordPress login",
            Source::Dashboard => "WordPress dashboard",
            Source::Server => "Hosting server",
        }
    }
}

/// Names a fact and the type of its value.
pub struct Key<T> {
    pub id: &'static str,
    pub about: &'static str,
    kind: PhantomData<fn() -> T>,
}

impl<T> Key<T> {
    const fn new(id: &'static str, about: &'static str) -> Self {
        Key { id, about, kind: PhantomData }
    }
}

macro_rules! keys {
    ($($name:ident : $t:ty = $id:literal, $about:literal;)*) => {
        $(pub const $name: Key<$t> = Key::new($id, $about);)*
        /// Every fact's name and meaning, for people who write custom checks.
        pub const ALL: &[(&str, &str, &str)] = &[$(($id, stringify!($t), $about)),*];
    };
}

keys! {
    // About one page, from its address
    REQUESTED: String = "page.requested", "Address that was asked for";
    FINAL_URL: String = "page.final_url", "Address after redirects";
    TIMING: Timing = "page.timing", "Normal visits";
    TIMING_UNCACHED: Timing = "page.timing_uncached", "Visits that skip the cache";
    FIRST_VISIT: Sample = "page.first_visit", "The very first visit, before any that are counted";
    FIRST_BUILD: Sample = "page.first_build", "The first visit that skipped the cache";
    WAIT_MS: f64 = "page.wait_ms", "Whole wait for the first response, in milliseconds";
    SERVER_MS: f64 = "page.server_ms", "The server's own answer, in milliseconds";
    WORDPRESS_SEEN: bool = "page.wordpress_seen", "The page shows signs of WordPress";
    PAGE_CUT: bool = "page.cut", "The page was larger than our limit, so only its start was read";
    REDIRECTS: u64 = "page.redirects", "Number of redirects before the page";
    CACHE: CacheSeen = "page.cache", "Page cache labels and proof";
    PRIVATE_PAGE: bool = "page.private_page", "A cart, checkout or account page, which should not be cached";
    FILES: Vec<PageFile> = "page.files", "Files named in the page";
    FILES_SKIPPED: u64 = "page.files_skipped", "Files that could not be measured";
    MISSING_FILES: Vec<MissingFile> = "page.missing_files", "Files named in the page that don't exist (code 404 or 410)";
    PAGE_BYTES: u64 = "page.bytes", "Total size of the page and the files it names";
    PLAIN_TEXT_FILES: u64 = "page.uncompressed_files", "Text files sent without compression";
    MAIN_IMAGE_LATE: bool = "page.main_image_late", "The first large image is set to load late";
    BLOCKING_SCRIPTS: u64 = "page.blocking_scripts", "Scripts that browsers run before they show anything";
    BLOCKING_STYLES: u64 = "page.blocking_styles", "Style files that browsers wait for before they show anything";
    SLOW_BLOCKING_FILE: SlowFile = "page.slow_blocking_file", "The slowest file that the page can't show without, when it takes over a second";
    SMALL_FILE_MS: f64 = "page.small_file_ms", "The server's own answer for one small file, in milliseconds";
    SERVER_TIMING: String = "page.server_timing", "The site's Server-Timing label";
    // Google's test of one page
    GOOGLE: GoogleTest = "page.google", "Google's speed test";
    GOOGLE_SCORE: u64 = "page.google_score", "Google's speed score, 0 to 100";
    VISITORS: VisitorData = "page.visitors", "Google's data from real visitors";
    NO_VISITOR_DATA: bool = "page.no_visitor_data", "Google was asked and has no visitor data";
    // About the whole site
    WP_VERSION: String = "wordpress.version", "WordPress version";
    WP_LATEST: bool = "wordpress.is_latest", "WordPress says it is up to date";
    PLUGINS: Vec<Extension> = "wordpress.plugins", "Plugins";
    PLUGINS_ACTIVE: u64 = "wordpress.plugins_active", "Number of active plugins";
    PLUGINS_INACTIVE: u64 = "wordpress.plugins_inactive", "Number of inactive plugins";
    PLUGINS_OUTDATED: u64 = "wordpress.plugins_outdated", "Number of plugins with an update waiting";
    PLUGINS_STATUS: Health = "wordpress.plugins_status", "Site Health's plugin result";
    THEMES: Vec<Extension> = "wordpress.themes", "Themes";
    THEMES_INACTIVE: u64 = "wordpress.themes_inactive", "Number of inactive themes";
    THEMES_OUTDATED: u64 = "wordpress.themes_outdated", "Number of themes with an update waiting";
    THEMES_STATUS: Health = "wordpress.themes_status", "Site Health's theme result";
    MULTISITE: bool = "wordpress.multisite", "More than one site in this WordPress";
    MEMORY_LIMIT: u64 = "wordpress.memory_limit", "PHP memory limit in bytes, 0 for no limit";
    DEBUG: bool = "wordpress.debug", "Debug mode";
    DEBUG_DISPLAY: bool = "wordpress.debug_display", "Errors are shown to visitors";
    DEBUG_STATUS: Health = "wordpress.debug_status", "Site Health's debug result";
    CRON_STATUS: Health = "wordpress.scheduled_status", "Site Health's scheduled task result";
    CRON_LATE: u64 = "wordpress.scheduled_late", "Number of scheduled tasks over an hour late";
    DB_BYTES: u64 = "database.bytes", "Database size in bytes";
    AUTOLOAD_BYTES: u64 = "database.autoload_bytes", "Settings loaded on every page, in bytes";
    AUTOLOAD_STATUS: Health = "database.autoload_status", "Site Health's result for those settings";
    OBJECT_CACHE: bool = "database.object_cache", "A lasting object cache is in use";
    OBJECT_CACHE_STATUS: Health = "database.object_cache_status", "Site Health's object cache result";
    REVISIONS: u64 = "database.revisions", "Number of old revisions";
    EXPIRED: u64 = "database.expired_transients", "Number of expired temporary entries";
    PHP_VERSION: String = "hosting.php_version", "PHP version";
    OPCACHE: bool = "hosting.opcache", "PHP code cache is on";
    LOAD_PER_CORE: f64 = "hosting.load_per_core", "Processor load over 5 minutes, divided by cores";
    MEMORY_FREE_PERCENT: f64 = "hosting.memory_free_percent", "Free server memory, in percent";
    DISK_FREE_BYTES: u64 = "hosting.disk_free_bytes", "Free disk space in bytes";
    DISK_STATUS: Health = "hosting.disk_status", "Site Health's disk space result";
    PHP_ERRORS: u64 = "hosting.php_errors", "Number of recent lines in the PHP error log";
    PHP_ERRORS_REPEATED: u64 = "hosting.php_errors_repeated", "How often the most common recent error appears";
    CACHE_STATUS: Health = "wordpress.page_cache_status", "Site Health's page cache result";
    SECURITY: Vec<SecurityResult> = "wordpress.security", "Site Health's security results";
    STATUS_MISSING: Vec<String> = "wordpress.status_missing", "Site Health tests the saved page didn't hold";
}

/// Site Health's own words for a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Good,
    Recommended,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SecurityResult {
    /// WordPress's fixed name for the test, never its translated label.
    pub test: String,
    pub status: Health,
}

/// Several requests for the same page. All times are in milliseconds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Timing {
    pub samples: Vec<Sample>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Sample {
    /// Time spent on redirects before the page itself.
    pub redirect_ms: f64,
    /// Finding the server, connecting and setting up encryption.
    pub connect_ms: f64,
    /// One trip to the server and back.
    pub trip_ms: f64,
    /// From sending the request to the first part of the answer.
    pub server_ms: f64,
    /// From the first part of the answer to the last. Zero in audits from before this was timed.
    #[serde(default)]
    pub body_ms: f64,
}

impl Sample {
    pub fn page_ms(&self) -> f64 {
        self.connect_ms + self.server_ms
    }
    pub fn whole_ms(&self) -> f64 {
        self.redirect_ms + self.page_ms()
    }
    /// Until the last part of the page has arrived.
    pub fn arrival_ms(&self) -> f64 {
        self.page_ms() + self.body_ms
    }
}

impl Timing {
    pub fn middle(&self, f: impl Fn(&Sample) -> f64) -> f64 {
        let v = self.sorted(f);
        match v.len() {
            0 => 0.0,
            n if n % 2 == 1 => v[n / 2],
            n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
        }
    }
    pub fn range(&self, f: impl Fn(&Sample) -> f64) -> (f64, f64) {
        let v = self.sorted(f);
        (v.first().copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
    }
    fn sorted(&self, f: impl Fn(&Sample) -> f64) -> Vec<f64> {
        let mut v: Vec<f64> = self.samples.iter().map(f).collect();
        v.sort_by(f64::total_cmp);
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Cdn,
    Hosting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// A stored copy was sent.
    Hit,
    /// The cache is there but WordPress built the page.
    Miss,
    /// The cache is set not to store this page.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CacheLabel {
    pub layer: Layer,
    pub name: String,
    pub answer: Answer,
}

/// Images above this are called large.
pub const LARGE_IMAGE: u64 = 300 * 1024;

/// What the visits showed about a page cache.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CacheSeen {
    /// Labels on most of the normal visits.
    pub labels: Vec<CacheLabel>,
    /// The normal visit was clearly faster than one that skips the cache.
    pub faster: bool,
    /// The visit meant to skip the cache was answered from it anyway.
    pub skip_failed: bool,
    /// A CDN is in front of the site.
    pub cdn: Option<String>,
}

impl CacheSeen {
    pub fn hit(&self) -> Option<&CacheLabel> {
        self.labels
            .iter()
            .find(|l| l.answer == Answer::Hit && l.layer == Layer::Cdn)
            .or_else(|| self.labels.iter().find(|l| l.answer == Answer::Hit))
    }
    pub fn working(&self) -> bool {
        self.hit().is_some() || self.faster
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Page,
    Style,
    Script,
    Image,
    Font,
    Video,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageFile {
    /// Short, cleaned name. It comes from the site, so treat it as untrusted.
    pub name: String,
    pub kind: FileKind,
    pub bytes: u64,
    /// The file is on the site's own domain.
    pub own: bool,
    /// How long browsers may keep it, in seconds. None when the site doesn't say.
    pub keep_seconds: Option<u64>,
    /// The same for a fresh copy, when a cache in front of the site sent an older one.
    #[serde(default)]
    pub fresh_keep_seconds: Option<u64>,
    /// Bytes that compression would save, for text files sent without it.
    pub could_save: Option<u64>,
    /// An image that a phone may get smaller than this, or not at all. Only a browser can tell.
    #[serde(default)]
    pub unsure: bool,
}

/// A file that the page names and the server says isn't there. The name comes from the site.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MissingFile {
    pub name: String,
    pub kind: FileKind,
}

/// A script or style that browsers wait for before they show anything.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlowFile {
    /// Short, cleaned name. It comes from the site, so treat it as untrusted.
    pub name: String,
    pub kind: FileKind,
    /// The server it comes from, when that isn't the site's own.
    pub from: Option<String>,
    /// The style file that loads this one, which browsers therefore have to fetch first.
    #[serde(default)]
    pub through: Option<String>,
    /// The middle of three downloads, from asking to the last part. Includes the file that loads it.
    pub ms: f64,
    /// False when it still hadn't arrived by then.
    pub arrived: bool,
}

/// A plugin or theme. The name comes from the site, so treat it as untrusted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extension {
    pub name: String,
    pub version: Option<String>,
    pub update: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GoogleTest {
    pub mobile: bool,
    pub lighthouse: String,
    pub score: Option<u64>,
    pub main_content_ms: Option<f64>,
    pub first_paint_ms: Option<f64>,
    pub blocking_ms: Option<f64>,
    pub shift: Option<f64>,
    pub total_bytes: Option<u64>,
    /// How the main content time is split, in milliseconds.
    pub parts: Option<MainContentParts>,
    /// Time Google estimates each kind of repair would save on the main content.
    #[serde(default)]
    pub savings: MainContentParts,
    /// Bytes that better sized or better compressed images would save.
    pub image_savings: Option<u64>,
    pub design: Option<Design>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct MainContentParts {
    pub server: f64,
    pub load_delay: f64,
    pub load: f64,
    pub render_delay: f64,
}

impl MainContentParts {
    pub fn total(&self) -> f64 {
        self.server + self.load_delay + self.load + self.render_delay
    }
}

/// Measurable design results. None means Google's test didn't answer it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Design {
    pub low_contrast: Option<u64>,
    pub small_targets: Option<u64>,
    pub fits_phone: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VisitorData {
    /// True for this page, false for the whole site.
    pub page_level: bool,
    pub main_content_ms: Option<f64>,
    pub reaction_ms: Option<f64>,
    pub shift: Option<f64>,
    /// Main content time by part, when that content is an image.
    #[serde(default)]
    pub parts: Option<MainContentParts>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fact {
    pub value: serde_json::Value,
    pub source: Source,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FactSet {
    pub facts: BTreeMap<String, Fact>,
    /// Why a fact is missing, when a collector tried and couldn't get it.
    #[serde(default)]
    pub missing: BTreeMap<String, String>,
}

impl FactSet {
    /// Visits that skipped the cache, unless the cache answered them anyway.
    pub fn uncached(&self) -> Option<Timing> {
        self.get(&TIMING_UNCACHED).filter(|_| !self.get(&CACHE).is_some_and(|c| c.skip_failed))
    }

    pub fn put<T: Serialize>(&mut self, key: &Key<T>, value: T, source: Source) {
        if self.facts.get(key.id).is_some_and(|f| f.source > source) {
            return;
        }
        if let Ok(value) = serde_json::to_value(value) {
            self.missing.remove(key.id);
            self.facts.insert(key.id.into(), Fact { value, source });
        }
    }

    pub fn miss<T>(&mut self, key: &Key<T>, why: &str) {
        if !self.facts.contains_key(key.id) {
            self.missing.insert(key.id.into(), why.into());
        }
    }

    pub fn get<T: DeserializeOwned>(&self, key: &Key<T>) -> Option<T> {
        self.facts.get(key.id).and_then(|f| T::deserialize(&f.value).ok())
    }

    pub fn source<T>(&self, key: &Key<T>) -> Option<Source> {
        self.facts.get(key.id).map(|f| f.source)
    }

    pub fn why_missing<T>(&self, key: &Key<T>) -> Option<&str> {
        self.missing.get(key.id).map(String::as_str)
    }

    pub fn merge(&mut self, other: FactSet) {
        for (id, fact) in other.facts {
            if self.facts.get(&id).is_none_or(|f| f.source <= fact.source) {
                self.missing.remove(&id);
                self.facts.insert(id, fact);
            }
        }
        for (id, why) in other.missing {
            if !self.facts.contains_key(&id) {
                self.missing.insert(id, why);
            }
        }
    }
}

/// How asking for a page ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result", content = "why")]
pub enum Visit {
    Loaded,
    Blocked(String),
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageFacts {
    /// The address, without any sign-in details or fragment.
    pub url: String,
    pub visit: Visit,
    pub facts: FactSet,
}

/// Everything known about a site: what checks and reports read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Facts {
    pub site: FactSet,
    pub pages: Vec<PageFacts>,
}

impl Facts {
    /// False when we looked and saw no sign of WordPress. Some sites hide it, so false isn't proof.
    pub fn wordpress(&self) -> bool {
        // Facts about the whole site only come from inside WordPress or its server.
        !self.site.facts.is_empty() || !self.pages.iter().any(|p| p.facts.get(&WORDPRESS_SEEN) == Some(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_source_wins_whatever_the_order() {
        let mut a = FactSet::default();
        a.miss(&PHP_VERSION, "not asked");
        a.put(&PHP_VERSION, "8.1".into(), Source::Dashboard);
        a.put(&PHP_VERSION, "8.0".into(), Source::Login);
        assert_eq!(a.get(&PHP_VERSION).as_deref(), Some("8.1"));
        assert!(a.missing.is_empty());
        let mut b = FactSet::default();
        b.put(&PHP_VERSION, "8.2".into(), Source::Server);
        a.merge(b);
        assert_eq!(a.get(&PHP_VERSION).as_deref(), Some("8.2"));
    }

    #[test]
    fn middle_and_range() {
        let t =
            Timing { samples: [3.0, 1.0, 2.0].map(|server_ms| Sample { server_ms, ..Default::default() }).to_vec() };
        assert_eq!(t.middle(Sample::whole_ms), 2.0);
        assert_eq!(t.range(Sample::whole_ms), (1.0, 3.0));
    }
}
