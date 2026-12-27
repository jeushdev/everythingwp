//! Checks read facts and give a result. They never touch the network.

use crate::cause::{self, SERVER_LIMIT, WAIT_LIMIT};
use crate::collect::images;
use crate::facts::*;
use crate::text::{bytes, count, duration, list, seconds, seconds_long, version_parts};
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
            "No scripts in the head without defer or async, and something on screen within 1.8 s (Google). At most 5 style files (our own limit)"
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
    all.extend(security(&facts.site));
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
    add("server-response", server_response(f));
    add("page-cache", page_cache(f, &facts.site));
    add("compression", compression(f, wordpress));
    add("browser-cache", browser_cache(f, wordpress));
    add("page-size", page_size(f));
    add("images", image_files(f));
    add("blocking-files", blocking(f, wordpress));
    add("missing-files", missing_files(f));
    add("redirects", redirects(f));
    add("google-score", google(f));
}

fn server_response(f: &FactSet) -> Option<Out> {
    let t = f.get(&TIMING)?;
    let whole = t.middle(Sample::whole_ms);
    let server = t.middle(|s| s.server_ms);
    let (low, high) = t.range(Sample::whole_ms);
    let late = cause::arrives_slowly(&t);
    let slow = whole > WAIT_LIMIT || server > SERVER_LIMIT || late;
    let note = format!(
        "Middle of {} visits, which ranged from {} to {}. Redirects took {}, connecting {}, the server's own answer {}, and the rest of the page {}.",
        t.samples.len(),
        seconds(low),
        seconds(high),
        seconds(t.middle(|s| s.redirect_ms)),
        seconds(t.middle(|s| s.connect_ms)),
        seconds(server),
        seconds(t.middle(|s| s.body_ms))
    );
    let mut value = format!("{} whole wait, {} of it the server's own answer", seconds(whole), seconds(server));
    if late {
        value.push_str(&format!(". The end of the page arrives after {}", seconds(t.middle(Sample::arrival_ms))));
    }
    Some(Out::new(if slow { Status::Problem } else { Status::Good }, value).note(note).from(f, &TIMING))
}

fn page_cache(f: &FactSet, site: &FactSet) -> Option<Out> {
    let Some(c) = f.get(&CACHE) else {
        // WordPress can mistake a file version tag for a cache, so its word alone isn't proof.
        let status = site.get(&CACHE_STATUS)?;
        let value = match status {
            Health::Good => "WordPress's own test raised no warning, but we couldn't confirm a cache",
            _ => "WordPress's own test suggests a page cache, but we couldn't confirm that one is missing",
        };
        return Some(Out::new(Status::Info, value).from(site, &CACHE_STATUS));
    };
    if f.get(&PRIVATE_PAGE) == Some(true) && !c.working() {
        return Some(
            Out::new(Status::Info, "Not used here, which is right for a cart or account page").from(f, &CACHE),
        );
    }
    let out = if let Some(hit) = c.hit() {
        Out::new(Status::Good, format!("Working. The copy came from {}", hit.name))
    } else if c.faster {
        Out::new(Status::Good, "Working. Normal visits are clearly faster than ones that skip the cache")
    } else {
        let slow = f.get(&TIMING).is_some_and(|t| cause::is_slow(&t));
        let there = c.labels.iter().find(|l| l.layer == Layer::Hosting).or(c.labels.first());
        let mut value = match there {
            Some(l) => format!("{} has a cache, but it didn't store this page", capital(&l.name)),
            None => "None found".into(),
        };
        if !slow {
            value.push_str(match cause::slow_first_visit(f) {
                Some(_) => ". Our first visit was slow, and later ones were fast without it",
                None => ". The page is fast without it",
            });
        }
        Out::new(if slow { Status::Problem } else { Status::Info }, value)
    };
    Some(out.from(f, &CACHE))
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn compression(f: &FactSet, wordpress: bool) -> Option<Out> {
    let files: Vec<PageFile> = f.get(&FILES)?;
    let own: Vec<&PageFile> = files.iter().filter(|x| x.own && x.could_save.is_some()).collect();
    if own.is_empty() {
        return Some(Out::new(Status::Good, "On").from(f, &FILES));
    }
    let saved: u64 = own.iter().filter_map(|x| x.could_save).sum();
    let value = format!("Missing on {}, which would save {}", count(own.len(), "file", "files"), bytes(saved));
    Some(
        Out::new(Status::Problem, value)
            .fix(fix(
                Group::WorthFixing,
                "Turn on compression",
                format!("Text files are sent at full size. Compressing them would save {} on a first visit.", bytes(saved)),
                if wordpress {
                    "Most hosting panels have a setting for this, often called Gzip or Brotli. Many caching plugins can turn it on too."
                } else {
                    "Most hosting panels have a setting for this, often called Gzip or Brotli."
                },
                "Under an hour",
            ))
            .from(f, &FILES),
    )
}

pub const KEEP_LONGER: &str = "Let browsers keep files for longer";

const TIMELESS: [FileKind; 4] = [FileKind::Style, FileKind::Script, FileKind::Image, FileKind::Font];

pub fn kept_briefly(x: &PageFile) -> bool {
    TIMELESS.contains(&x.kind) && x.keep_seconds.unwrap_or(0) < 30 * DAY
}

/// The site itself says a long time, but a cache in front of it sent an older copy.
fn old_copy(x: &PageFile) -> bool {
    kept_briefly(x) && x.fresh_keep_seconds.is_some_and(|s| s >= 30 * DAY)
}

/// The site's own files that browsers aren't told to keep, and those kept for under 30 days.
pub fn poorly_kept(files: &[PageFile]) -> (Vec<&PageFile>, Vec<&PageFile>) {
    files.iter().filter(|x| x.own && kept_briefly(x) && !old_copy(x)).partition(|x| x.keep_seconds.unwrap_or(0) == 0)
}

fn browser_cache(f: &FactSet, wordpress: bool) -> Option<Out> {
    let files: Vec<PageFile> = f.get(&FILES)?;
    let own: Vec<&PageFile> = files.iter().filter(|x| x.own && TIMELESS.contains(&x.kind)).collect();
    if own.is_empty() {
        return Some(Out::new(Status::Good, "The page names no files of its own").from(f, &FILES));
    }
    let (unkept, short) = poorly_kept(&files);
    let longest = short.iter().filter_map(|x| x.keep_seconds).max().map(duration).unwrap_or_default();
    let same = short.iter().all(|x| x.keep_seconds == short[0].keep_seconds);
    let kept = if same { format!("only {longest}") } else { format!("{longest} or less") };
    // Hosts write a year as 365 days, 360 days or 12 months of 30 days.
    let under_year = own.iter().filter(|x| x.keep_seconds.unwrap_or(0) < 360 * DAY).count();
    let how = if wordpress {
        "Set a long browser cache time, ideally a year, for images, styles, scripts and fonts. Most caching plugins and hosting panels can do this. WordPress adds a version number to styles and scripts, so visitors still get new ones after an update. Images have none, so upload a changed image under a new name."
    } else {
        "Set a long browser cache time, ideally a year, for images, styles, scripts and fonts. Most hosting panels can do this. Give a changed file a new name or a version number in its address, so visitors still get the new one."
    };
    let all = count(own.len(), "file", "files");
    let old = own.iter().filter(|x| old_copy(x)).count();
    let out = if !unkept.is_empty() {
        let mut value = format!("Not set on {} of {all}", unkept.len());
        let mut why = format!(
            "{} may be downloaded or checked again on later visits, because the site doesn't tell browsers to keep them.",
            capital(&count(unkept.len(), "file", "files"))
        );
        if !short.is_empty() {
            value.push_str(&format!(", and {kept} on {}", short.len()));
            why.push_str(&format!(" Browsers keep {} more for {kept}.", short.len()));
        }
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Let browsers keep images, styles and scripts",
            why,
            how,
            "Under an hour",
        ))
    } else if !short.is_empty() {
        Out::new(Status::Problem, format!("On, but {kept} on {} of {all}", short.len())).fix(fix(
            Group::WorthFixing,
            KEEP_LONGER,
            format!(
                "Browsers keep {} for {kept}. People who come back later than that must download or check them again.",
                count(short.len(), "file", "files")
            ),
            how,
            "Under an hour",
        ))
    } else if old > 0 {
        let cdn = f.get(&CACHE).and_then(|c| c.cdn).unwrap_or_else(|| "the CDN".into());
        Out::new(Status::Problem, format!("On, but {cdn} still sends old copies of {old} of {all}, with a shorter time"))
            .fix(fix(
                Group::WorthFixing,
                "Clear the files your CDN has stored",
                format!(
                    "The site tells browsers to keep its files for long enough, but {cdn} still sends copies of {} from before that setting. We saw that by asking for fresh ones.",
                    count(old, "file", "files")
                ),
                "Open the CDN's page in the hosting panel, or the CDN's own website, and clear its whole cache once. Nothing on the site needs to change.",
                "A few minutes",
            ))
    } else if under_year > 0 {
        Out::new(
            Status::Info,
            format!("On, but shorter than the recommended year for {}", count(under_year, "file", "files")),
        )
    } else {
        Out::new(Status::Good, "On")
    };
    Some(out.from(f, &FILES))
}

fn page_size(f: &FactSet) -> Option<Out> {
    let total = f.get(&PAGE_BYTES)?;
    let skipped = f.get(&FILES_SKIPPED).unwrap_or(0) as usize;
    let certain = certain_bytes(f)?;
    let mut value = if certain < total { format!("About {}", bytes(total)) } else { bytes(total) };
    if skipped > 0 {
        value.push_str(&format!(", without {} we couldn't measure", count(skipped, "file", "files")));
    }
    let video = own_start_videos(f);
    let videos = if video.is_some() { "other videos" } else { "videos" };
    value.push_str(&format!(", without {videos}, embeds and what styles or scripts load"));
    if let Some((what, size)) = &video {
        value.push_str(&format!(". {}, up to {} of that", capital(what), bytes(*size)));
    }
    let cut = f.get(&PAGE_CUT) == Some(true);
    if cut {
        value = format!("Over {}. The page itself was too long to read to the end", bytes(total));
    }
    let out = if cut {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Find out why the page itself is so long",
            "The page without its images and other files is over 6 MB, so we stopped reading it. A normal page is under 0.2 MB.",
            "View the page's source. Look for the same block repeated many times, very long lists, or images pasted into the page as text.",
            "One to two hours",
        ))
    } else if certain > 5000 * 1024 {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Make the page lighter",
            format!(
                "The page and the files it names add up to {}. People on slow connections feel this the most.",
                bytes(certain)
            ),
            "Start with the largest images, then remove scripts, fonts and embeds the page doesn't need.",
            "Two to four hours",
        ))
    } else if total > 1600 * 1024 {
        let why = if certain < total { ". Some sizes are estimates" } else { "" };
        Out::new(Status::Info, format!("{value}, target 1.6 MB{why}"))
    } else {
        // This is only a part of what a visitor downloads, so it can't prove that the page is light.
        Out::new(Status::Info, value)
    };
    Some(
        out.note(format!(
            "Images are the ones {} would download, including those further down the page. Videos, embeds, fonts and other files that scripts and styles load aren't included. Google's speed test counts those.",
            images::SCREEN
        ))
        .from(f, &PAGE_BYTES),
    )
}

/// Videos that play without a click, in words, and their size together. Browsers decide how much
/// of a video to load, so this is the most it can be.
pub fn own_start_videos(f: &FactSet) -> Option<(String, u64)> {
    let sizes: Vec<u64> = f.get(&FILES)?.iter().filter(|x| x.kind == FileKind::Video).map(|x| x.bytes).collect();
    let what = match sizes.len() {
        0 => return None,
        1 => "one video starts by itself".into(),
        n => format!("{} videos start by themselves", number_word(n)),
    };
    Some((what, sizes.iter().sum()))
}

/// How many large images a phone downloads for sure, and their size together.
pub fn large_images(f: &FactSet) -> Option<(usize, u64)> {
    Some(count_large(&f.get(&FILES)?, false))
}

fn count_large(files: &[PageFile], unsure: bool) -> (usize, u64) {
    let large: Vec<u64> = files
        .iter()
        .filter(|x| x.kind == FileKind::Image && x.unsure == unsure && x.bytes > LARGE_IMAGE)
        .map(|x| x.bytes)
        .collect();
    (large.len(), large.iter().sum())
}

/// The page's weight without the images whose size on a phone couldn't be worked out.
pub fn certain_bytes(f: &FactSet) -> Option<u64> {
    let unsure: u64 = f.get(&FILES).iter().flatten().filter(|x: &&PageFile| x.unsure).map(|x| x.bytes).sum();
    Some(f.get(&PAGE_BYTES)?.saturating_sub(unsure))
}

/// Said wherever we call the images fine.
const BACKGROUNDS: &str = "Background pictures that style files load weren't checked";

fn image_files(f: &FactSet) -> Option<Out> {
    let (large, size) = large_images(f)?;
    let files = f.get(&FILES)?;
    let (maybe, most) = count_large(&files, true);
    let shown = files.iter().filter(|x| x.kind == FileKind::Image).count();
    let guessed = files.iter().filter(|x| x.kind == FileKind::Image && x.unsure).count();
    let late = f.get(&MAIN_IMAGE_LATE).unwrap_or(false);
    // Only a browser knows whether people see that image without scrolling, so this is a hint.
    let hint = "The first big image is set to load late, which is only wrong if people see it without scrolling";
    let out = match (large, late) {
        (0, false) if maybe > 0 => Out::new(
            Status::Info,
            format!(
                "Can't tell. {} may be large, up to {}, but only a browser can tell if phones load them at that size",
                capital(&count(maybe, "image", "images")),
                bytes(most)
            ),
        ),
        (0, false) if guessed > 0 => Out::new(
            Status::Good,
            format!(
                "No large files. {guessed} of {} are estimates, because only a browser can tell which ones a phone loads, and how large. {BACKGROUNDS}",
                count(shown, "image", "images")
            ),
        ),
        (0, false) => Out::new(Status::Good, format!("No large files. {BACKGROUNDS}")),
        (0, true) => Out::new(Status::Info, format!("No large files. {hint}")),
        (n, late) => {
            let files = count(n, "large file", "large files");
            let value =
                if late { format!("{files}, {}. {hint}", bytes(size)) } else { format!("{files}, {}", bytes(size)) };
            let value = match maybe {
                0 => value,
                more => format!("{value}. {} more may be large on some phones", capital(&number_word(more))),
            };
            let total = f.get(&PAGE_BYTES).unwrap_or(size);
            let how = "Save them as WebP or AVIF at the size the page needs, then check them on a phone.";
            let title = if n == 1 {
                "Shrink one large image".into()
            } else {
                format!("Shrink {} large images", number_word(n))
            };
            Out::new(Status::Problem, value).fix(fix(
                Group::WorthFixing,
                &title,
                format!(
                    "{} {} of the {} we counted for a phone. People on slow connections feel this the most.",
                    if n == 1 { "This file is" } else { "These files add up to" },
                    bytes(size),
                    bytes(total)
                ),
                how,
                if n > 10 { "Two to four hours" } else { "One to two hours" },
            ))
        }
    };
    let note = format!("Measured for {}, with the image formats it accepts.", images::SCREEN);
    Some(out.note(note).from(f, &FILES))
}

pub fn number_word(n: usize) -> String {
    const WORDS: [&str; 11] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).into())
}

/// How to stop files from blocking the page. The cause rules give the same advice.
pub fn unblock_how(wordpress: bool) -> &'static str {
    if wordpress {
        "Caching plugins such as WP Rocket, LiteSpeed Cache or Autoptimize can delay scripts and join styles. Turn on one setting at a time and check menus, forms and sliders after each."
    } else {
        "Add “defer” to scripts that can wait, put the styles for the top of the page in the page itself, and load the rest later. Check menus, forms and sliders after each change."
    }
}

fn blocking(f: &FactSet, wordpress: bool) -> Option<Out> {
    let scripts = f.get(&BLOCKING_SCRIPTS)? as usize;
    let styles = f.get(&BLOCKING_STYLES)? as usize;
    let mut value = format!(
        "{} and {} load before the page shows",
        count(scripts, "script", "scripts"),
        count(styles, "style file", "style files")
    );
    let files = f.get(&FILES)?;
    let all = files.iter().filter(|x| x.kind == FileKind::Script).count();
    if all > MANY_SCRIPTS {
        value.push_str(&format!(". The page names {all} script files in all"));
    }
    let heavy = files.iter().filter(|x| x.kind == FileKind::Script && x.bytes > HEAVY_SCRIPT).max_by_key(|x| x.bytes);
    if let Some(x) = heavy {
        value.push_str(&format!(". The largest script, {}, is {}", x.name, bytes(x.bytes)));
    }
    let out = if let Some(slow) = held_up(f) {
        value.push_str(&format!(". {}", capital(&slow.took())));
        Out::new(Status::Problem, value).fix(slow_file_fix(&slow, Group::WorthFixing))
    } else if scripts > 0 || styles > 5 {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Stop scripts and styles from holding the page up",
            format!(
                "{} must arrive before anything can appear on screen. We didn't measure how much time this would save.",
                capital(&count(scripts + styles, "file", "files"))
            ),
            unblock_how(wordpress),
            "One to three hours",
        ))
    } else if all > MANY_SCRIPTS || heavy.is_some() {
        Out::new(Status::Info, value)
    } else {
        Out::new(Status::Good, value)
    };
    Some(out.from(f, &BLOCKING_SCRIPTS))
}

/// More script files than this are worth a mention. The number alone doesn't make a page slow.
const MANY_SCRIPTS: usize = 40;
/// A script above this is named. Also only a hint, because we don't measure how long it runs.
const HEAVY_SCRIPT: u64 = 300 * 1024;

impl SlowFile {
    pub fn label(&self) -> String {
        let kind = if self.kind == FileKind::Style { "style file" } else { "script" };
        let from = self.from.as_ref().map(|h| format!(" from {h}")).unwrap_or_default();
        format!("the {kind} {}{from}", self.name)
    }
    pub fn took(&self) -> String {
        let took = if self.arrived { "takes" } else { "hadn't arrived after" };
        format!("{} {took} {}", self.label(), seconds_long(self.ms))
    }
}

/// The one file that keeps the page blank for longer than Google's limit for the first thing on
/// screen. The page's own wait comes first, because only the page tells browsers about the file.
pub fn held_up(f: &FactSet) -> Option<SlowFile> {
    let wait = f.get(&TIMING)?.middle(Sample::page_ms);
    f.get(&SLOW_BLOCKING_FILE).filter(|s| wait + s.ms > cause::PAINT_LIMIT)
}

pub fn slow_file_fix(slow: &SlowFile, group: Group) -> Fix {
    let how = if slow.from.is_some() {
        "It comes from another company's server. Remove what needs it, load it after the page has appeared, or keep a copy on your own site. Check the page afterwards."
    } else {
        "Open the file's address in a browser. If it's slow there too, something builds it on every visit, so look for a setting that saves it as a normal file, or ask the host. If the page works without it, load it later or remove it."
    };
    fix(
        group,
        "Speed up the file that keeps the page blank",
        format!("Browsers show nothing until {} has arrived. {}.", slow.label(), capital(&slow.took())),
        how,
        "One to two hours",
    )
}

fn missing_files(f: &FactSet) -> Option<Out> {
    let files = f.get(&MISSING_FILES)?;
    let out = if files.is_empty() {
        Out::new(Status::Good, "None")
    } else {
        let n = files.len();
        let mut names: Vec<String> = files.iter().take(5).map(|x| x.name.clone()).collect();
        if n > names.len() {
            names.push(format!("{} more", n - names.len()));
        }
        let names = list(&names);
        let title =
            if n == 1 { "Repair one missing file".into() } else { format!("Repair {} missing files", number_word(n)) };
        Out::new(Status::Problem, format!("{}: {names}", count(n, "file", "files"))).fix(fix(
            Group::WorthFixing,
            &title,
            format!(
                "The page asks for {names}, but the server says {}. Something may look or work wrong, and each one costs a request for nothing.",
                if n == 1 { "it isn't there" } else { "they aren't there" }
            ),
            "Search the page's source for each name to see which theme, plugin or block asks for it. Put the file back, or remove what asks for it.",
            "Under an hour",
        ))
    };
    Some(out.from(f, &MISSING_FILES))
}

/// The part of a slow wait from which a redirect is worth removing.
pub const REDIRECT_SHARE: f64 = 0.15;

fn redirects(f: &FactSet) -> Option<Out> {
    let n = f.get(&REDIRECTS)? as usize;
    let t = f.get(&TIMING).unwrap_or_default();
    let (lost, whole) = (t.middle(|s| s.redirect_ms), t.middle(Sample::whole_ms));
    // One redirect is normal, unless the wait is too long and it takes a noticeable part of that.
    let costly = n == 1 && whole > WAIT_LIMIT && (lost > whole * REDIRECT_SHARE || !cause::is_slow(&t));
    let out = if n >= 2 || costly {
        Out::new(Status::Problem, format!("{n} before the page, taking {}", seconds(lost))).fix(fix(
            Group::WorthFixing,
            "Send visitors straight to the page",
            format!(
                "Visitors are redirected {} before the page loads, which adds {}.",
                if n == 1 { "once".into() } else { format!("{} times", number_word(n)) },
                seconds(lost)
            ),
            "Point menus, adverts and old addresses straight at the final one. Where the redirects are set up, such as the hosting panel, replace each chain with a single redirect.",
            "Under an hour",
        ))
    } else {
        Out::new(Status::Good, if n == 0 { "None" } else { "One" })
    };
    Some(out.from(f, &REDIRECTS))
}

fn google(f: &FactSet) -> Option<Out> {
    let g = f.get(&GOOGLE)?;
    let score = g.score?;
    let device = if g.mobile { "mobile" } else { "desktop" };
    let out = Out::new(
        if score >= 90 {
            Status::Good
        } else if score >= 50 {
            Status::Info
        } else {
            Status::Problem
        },
        format!("{score} out of 100 on {device}"),
    );
    let out = if score < 50 {
        out.fix(fix(
            Group::WorthFixing,
            "Work through Google's speed results",
            format!("Google's {device} test gave this page {score} out of 100. Below 50 is poor."),
            "Fix the items above first, because they usually raise this score. Then run the audit again.",
            "Depends on the items above",
        ))
    } else {
        out
    };
    Some(out.note(format!("One test in Google's lab, run with Lighthouse {}.", g.lighthouse)).from(f, &GOOGLE))
}

fn needs(id: &'static str) -> String {
    let options: Vec<&str> = about(id).unlock.iter().map(|a| a.label()).collect();
    format!("Needs {}.", options.join(", or "))
}

fn site_checks(f: &FactSet, today: Date, all: &mut Vec<CheckResult>) {
    let mut add = |id: &'static str, why: Option<&str>, out: Option<Out>| {
        all.push(result(id, None, out, || why.map_or_else(|| needs(id), Into::into)));
    };
    add("wordpress-version", f.why_missing(&WP_VERSION), wordpress(f));
    add("plugins", f.why_missing(&PLUGINS), plugins(f));
    add("theme", f.why_missing(&THEMES), themes(f));
    add("memory-limit", f.why_missing(&MEMORY_LIMIT), memory(f));
    add("debug-mode", f.why_missing(&DEBUG), debug(f));
    add("scheduled-tasks", f.why_missing(&CRON_STATUS), scheduled(f));
    add(
        "database-size",
        f.why_missing(&DB_BYTES),
        f.get(&DB_BYTES).map(|b| {
            Out::new(Status::Info, format!("About {}, the database's own estimate", bytes(b))).from(f, &DB_BYTES)
        }),
    );
    add("autoloaded-options", f.why_missing(&AUTOLOAD_STATUS), autoload(f));
    add("object-cache", f.why_missing(&OBJECT_CACHE_STATUS), object_cache(f));
    add("leftover-data", f.why_missing(&REVISIONS), leftovers(f));
    add("php-version", f.why_missing(&PHP_VERSION), php(f, today));
    add("php-code-cache", f.why_missing(&OPCACHE), opcache(f));
    add("server-load", f.why_missing(&LOAD_PER_CORE), load(f));
    add("disk-space", f.why_missing(&DISK_STATUS), disk(f));
    add("php-errors", f.why_missing(&PHP_ERRORS), errors(f));
}

fn wordpress(f: &FactSet) -> Option<Out> {
    let v = f.get(&WP_VERSION)?;
    let out = match f.get(&WP_LATEST) {
        Some(true) => Out::new(Status::Good, format!("{v}, the latest")),
        Some(false) => Out::new(Status::Problem, format!("{v}, an update is waiting")).fix(fix(
            Group::Upkeep,
            "Update WordPress",
            format!("The site runs WordPress {v} and a newer version is out. Updates fix security holes."),
            "Back up first, then update from the dashboard and check the main pages.",
            "Under an hour",
        )),
        None => Out::new(Status::Info, format!("{v}. This access doesn't say whether it's the latest")),
    };
    Some(out.from(f, &WP_VERSION))
}

fn plugins(f: &FactSet) -> Option<Out> {
    let status = f.get(&PLUGINS_STATUS);
    let (active, inactive) = (f.get(&PLUGINS_ACTIVE), f.get(&PLUGINS_INACTIVE));
    let old = f.get(&PLUGINS_OUTDATED);
    let Some(active) = active else {
        // Only the Status page was saved: it gives a result without numbers.
        return Some(
            match status? {
                Health::Good => Out::new(Status::Good, "Up to date, none unused"),
                Health::Recommended => {
                    Out::new(Status::Problem, "Unused plugins are installed").fix(unused_plugins(None))
                }
                Health::Critical => Out::new(Status::Problem, "Updates are waiting").fix(old_plugins(None, 0)),
            }
            .from(f, &PLUGINS_STATUS),
        );
    };
    let inactive = inactive.unwrap_or(0);
    let multisite = f.get(&MULTISITE) == Some(true);
    let mut parts = vec![format!("{active} active")];
    if let Some(n) = old.filter(|n| *n > 0) {
        parts.push(format!("{n} with updates waiting"));
    }
    if inactive > 0 {
        parts.push(format!("{inactive} inactive"));
    }
    let value = parts.join(", ");
    let out = if let Some(n) = old.filter(|n| *n > 0) {
        Out::new(Status::Problem, value).fix(old_plugins(Some(n), inactive))
    } else if status == Some(Health::Critical) {
        Out::new(Status::Problem, format!("{value}. WordPress says updates are waiting"))
            .fix(old_plugins(None, inactive))
    } else if inactive > 0 && !multisite {
        Out::new(Status::Problem, value).fix(unused_plugins(Some(inactive)))
    } else if old.is_none() && status.is_none() {
        Out::new(Status::Info, format!("{value}. This access doesn't say whether they're up to date"))
    } else {
        Out::new(Status::Good, value)
    };
    Some(out.from(f, &PLUGINS_ACTIVE))
}

fn old_plugins(n: Option<u64>, inactive: u64) -> Fix {
    let plural = |n: u64| if n == 1 { "plugin" } else { "plugins" };
    let mut title =
        n.map_or("Update the plugins".into(), |n| format!("Update {} {}", number_word(n as usize), plural(n)));
    let mut why = match n {
        Some(1) => "One plugin has an update waiting.".into(),
        Some(n) => format!("{} plugins have updates waiting.", capital(&number_word(n as usize))),
        None => "WordPress says plugins have updates waiting.".to_string(),
    };
    why.push_str(" Updates often fix security holes.");
    if inactive > 0 {
        title.push_str(&format!(" and remove {}", number_word(inactive as usize)));
        why.push_str(&format!(
            " {} switched off but still installed.",
            if inactive == 1 { "One is".into() } else { format!("{} are", capital(&number_word(inactive as usize))) }
        ));
    }
    fix(
        Group::Upkeep,
        &title,
        why,
        "Back up first. Update one plugin at a time and check the site after each one.",
        "Under an hour",
    )
}

fn unused_plugins(n: Option<u64>) -> Fix {
    let title = match n {
        Some(1) => "Remove one unused plugin".to_string(),
        Some(n) => format!("Remove {} unused plugins", number_word(n as usize)),
        None => "Remove unused plugins".into(),
    };
    fix(
        Group::Upkeep,
        &title,
        "Plugins that are switched off don't slow the site down, but their files can still be attacked.",
        "Check that nobody needs them, back up, then delete them from the Plugins page.",
        "Under half an hour",
    )
}

fn themes(f: &FactSet) -> Option<Out> {
    let status = f.get(&THEMES_STATUS);
    let old = f.get(&THEMES_OUTDATED).filter(|n| *n > 0);
    let inactive = f.get(&THEMES_INACTIVE);
    if status.is_none() && inactive.is_none() {
        return None;
    }
    let update = || {
        fix(
            Group::Upkeep,
            "Update the theme",
            "A theme has an update waiting. Updates fix faults and security holes.",
            "Back up first. If someone changed the theme's own files, ask them before updating, because the changes would be lost.",
            "Under an hour",
        )
    };
    let multisite = f.get(&MULTISITE) == Some(true);
    let out = match (old, inactive) {
        (Some(n), _) => Out::new(Status::Problem, format!("{} waiting", count(n as usize, "update", "updates"))).fix(update()),
        _ if status == Some(Health::Critical) => Out::new(Status::Problem, "An update is waiting").fix(update()),
        (None, Some(n)) if n > 1 && !multisite => Out::new(Status::Problem, format!("{n} unused copies")).fix(fix(
            Group::Upkeep,
            "Remove unused themes",
            format!("{} themes are installed but not used. Their files can still be attacked.", capital(&number_word(n as usize))),
            "Keep the active theme, its parent if it has one, and one default WordPress theme as a spare. Delete the rest.",
            "Under half an hour",
        )),
        _ if f.get(&THEMES_OUTDATED).is_none() && status.is_none() => {
            Out::new(Status::Info, "This access doesn't say whether it's up to date")
        }
        _ => Out::new(Status::Good, "Up to date"),
    };
    Some(if inactive.is_some() { out.from(f, &THEMES_INACTIVE) } else { out.from(f, &THEMES_STATUS) })
}

/// Shops and page builders, which need more memory. Matched on names, for this decision only.
fn heavy_site(f: &FactSet) -> bool {
    const HEAVY: [&str; 9] = [
        "woocommerce",
        "elementor",
        "divi",
        "wpbakery",
        "beaver builder",
        "bricks",
        "oxygen",
        "avada",
        "easy digital downloads",
    ];
    let names = [f.get(&PLUGINS), f.get(&THEMES)].into_iter().flatten().flatten().filter(|e| e.active);
    names.into_iter().any(|e| {
        let n = e.name.to_ascii_lowercase();
        HEAVY.iter().any(|h| n.contains(h))
    })
}

fn memory(f: &FactSet) -> Option<Out> {
    let limit = f.get(&MEMORY_LIMIT)?;
    let heavy = heavy_site(f);
    let need = if heavy { 512 } else { 256 };
    let out = if limit == 0 {
        Out::new(Status::Good, "No limit")
    } else if limit >= need * MB {
        Out::new(Status::Good, format!("{} MB", limit / MB))
    } else {
        Out::new(Status::Problem, format!("{} MB, {need} MB is advised", limit / MB)).fix(fix(
            Group::Upkeep,
            "Raise the memory limit",
            format!(
                "PHP may use {} MB for one page. {need} MB is advised for {}, and too little can cause blank pages or failed updates.",
                limit / MB,
                if heavy { "shops and page builders" } else { "WordPress" }
            ),
            "Change memory_limit in the hosting panel's PHP settings, or ask the host.",
            "Under half an hour",
        ))
    };
    Some(out.note("This is PHP's limit, not WordPress's own smaller setting.").from(f, &MEMORY_LIMIT))
}

fn debug(f: &FactSet) -> Option<Out> {
    let status = f.get(&DEBUG_STATUS);
    let on = f.get(&DEBUG);
    let is_on = on.unwrap_or(status.is_some_and(|s| s != Health::Good));
    if on.is_none() && status.is_none() {
        return None;
    }
    let shown = status == Some(Health::Critical) || (is_on && f.get(&DEBUG_DISPLAY) == Some(true));
    let out = if !is_on {
        Out::new(Status::Good, "Off")
    } else {
        Out::new(Status::Problem, if shown { "On, and errors may be shown to visitors" } else { "On" }).fix(fix(
            if shown { Group::Security } else { Group::Upkeep },
            "Turn off debug mode",
            if shown {
                "Debug mode is on and may show visitors error messages with private details about the site."
            } else {
                "Debug mode is meant for building a site, not for a live one."
            },
            "Set WP_DEBUG to false in wp-config.php, or use the hosting panel's WordPress tools.",
            "A few minutes",
        ))
    };
    Some(if on.is_some() { out.from(f, &DEBUG) } else { out.from(f, &DEBUG_STATUS) })
}

fn scheduled(f: &FactSet) -> Option<Out> {
    let late = f.get(&CRON_LATE);
    let status = f.get(&CRON_STATUS);
    let how = fix(
        Group::Upkeep,
        "Get scheduled tasks running on time",
        "Some scheduled tasks are late. They handle jobs such as backups, scheduled posts and update checks.",
        "WordPress only runs these when someone visits. Ask the host to run them with a real cron job every 5 to 15 minutes.",
        "Under an hour",
    );
    let out = match (status, late) {
        (Some(Health::Critical), _) => Out::new(Status::Info, "WordPress couldn't check them"),
        (Some(Health::Recommended), _) => Out::new(Status::Problem, "At least one is late or failed").fix(how),
        (Some(Health::Good), _) => Out::new(Status::Good, "On time"),
        (None, Some(0)) => Out::new(Status::Good, "On time"),
        (None, Some(n)) => {
            Out::new(Status::Problem, format!("{} over an hour late", count(n as usize, "task", "tasks"))).fix(how)
        }
        (None, None) => return None,
    };
    Some(if status.is_some() { out.from(f, &CRON_STATUS) } else { out.from(f, &CRON_LATE) })
}

pub fn autoload_is_high(f: &FactSet) -> Option<bool> {
    match (f.get(&AUTOLOAD_STATUS), f.get(&AUTOLOAD_BYTES)) {
        (Some(s), _) => Some(s != Health::Good),
        (None, Some(b)) => Some(b > 800_000),
        _ => None,
    }
}

fn autoload(f: &FactSet) -> Option<Out> {
    let high = autoload_is_high(f)?;
    let size = f.get(&AUTOLOAD_BYTES).map(bytes);
    let about = size.as_ref().map(|s| format!("About {s}"));
    let out = if high {
        Out::new(Status::Problem, about.unwrap_or("More than WordPress advises".into())).fix(fix(
            Group::WorthFixing,
            "Cut down the settings loaded on every page",
            format!(
                "{} of settings load each time WordPress builds a page. WordPress warns at 0.8 MB.",
                size.map_or("A large amount".into(), |s| format!("About {s}"))
            ),
            AUTOLOAD_HOW,
            "Two to three hours",
        ))
    } else {
        Out::new(Status::Good, about.unwrap_or("Within WordPress's limit".into()))
    };
    let out = out.note("Site Health calls these autoloaded options, and rounds the size.");
    Some(if f.source(&AUTOLOAD_STATUS).is_some() {
        out.from(f, &AUTOLOAD_STATUS)
    } else {
        out.from(f, &AUTOLOAD_BYTES)
    })
}

pub const AUTOLOAD_HOW: &str = "Site Health reports these settings as autoloaded options. Back up first, find the largest entries and check which plugin owns each one before changing it.";

fn object_cache(f: &FactSet) -> Option<Out> {
    if let Some(on) = f.get(&OBJECT_CACHE) {
        return Some(
            Out::new(if on { Status::Good } else { Status::Info }, if on { "In use" } else { "Not in use" })
                .from(f, &OBJECT_CACHE),
        );
    }
    let out = match f.get(&OBJECT_CACHE_STATUS)? {
        Health::Good => Out::new(Status::Good, "In use, or not needed for a site this size"),
        _ => Out::new(Status::Info, "WordPress suggests one"),
    };
    Some(
        out.note("WordPress suggests one once a site has about 1,000 posts or comments, so this is only a weak clue.")
            .from(f, &OBJECT_CACHE_STATUS),
    )
}

fn leftovers(f: &FactSet) -> Option<Out> {
    let revisions = f.get(&REVISIONS)?;
    let expired = f.get(&EXPIRED).unwrap_or(0);
    Some(
        Out::new(
            Status::Info,
            format!(
                "{} and {} of temporary data",
                count(revisions as usize, "old revision", "old revisions"),
                count(expired as usize, "expired entry", "expired entries")
            ),
        )
        .from(f, &REVISIONS),
    )
}

/// The last day each PHP branch gets security fixes, from php.net on 25 December 2026.
const PHP_ENDS: &[(u32, u32, i16)] =
    &[(8, 1, 2025), (8, 2, 2026), (8, 3, 2027), (8, 4, 2028), (8, 5, 2029), (8, 6, 2030)];

/// Whether a PHP version still gets security fixes. None when we can't read the version.
pub fn php_supported(version: &str, today: Date) -> Option<bool> {
    let v = version_parts(version);
    let (major, minor) = (*v.first()?, *v.get(1)?);
    if (major, minor) < (8, 1) {
        return Some(false);
    }
    let end = PHP_ENDS.iter().find(|p| (p.0, p.1) == (major, minor)).map(|p| Date::constant(p.2, 12, 31));
    Some(end.is_none_or(|e| today <= e))
}

fn php(f: &FactSet, today: Date) -> Option<Out> {
    let full = f.get(&PHP_VERSION)?;
    let v = version_parts(&full);
    let supported = php_supported(&full, today)?;
    let short = format!("{}.{}", v[0], v[1]);
    let out = if !supported {
        Out::new(Status::Problem, format!("{short}, no longer supported")).fix(fix(
            Group::Upkeep,
            "Move to a newer version of PHP",
            format!("The site runs on PHP {short}, which no longer gets security fixes. WordPress's hosting team recommends 8.4 or newer."),
            "Test the theme and plugins on a staging copy first, then switch the version in the hosting panel.",
            "About an hour, plus testing",
        ))
    } else if (v[0], v[1]) < (8, 4) {
        Out::new(Status::Info, format!("{short}, still supported. 8.4 or newer is recommended"))
    } else {
        Out::new(Status::Good, short)
    };
    Some(out.from(f, &PHP_VERSION))
}

fn opcache(f: &FactSet) -> Option<Out> {
    let on = f.get(&OPCACHE)?;
    let out = if on {
        Out::new(Status::Good, "On")
    } else {
        Out::new(Status::Problem, "Off").fix(fix(
            Group::WorthFixing,
            "Turn on the PHP code cache",
            "PHP reads and prepares all its code again for every page. The code cache, called OPcache, avoids that.",
            "Turn on OPcache in the hosting panel's PHP settings, or ask the host to do it.",
            "Under half an hour",
        ))
    };
    Some(out.from(f, &OPCACHE))
}

fn load(f: &FactSet) -> Option<Out> {
    let load = f.get(&LOAD_PER_CORE);
    let free = f.get(&MEMORY_FREE_PERCENT);
    let mut parts = vec![];
    if let Some(l) = load {
        parts.push(format!("load {l:.1} per core"));
    }
    if let Some(m) = free {
        parts.push(format!("{m:.0}% of memory free"));
    }
    if parts.is_empty() {
        return None;
    }
    let busy = load.is_some_and(|l| l >= 1.0) || free.is_some_and(|m| m < 10.0);
    let out = Out::new(if busy { Status::Problem } else { Status::Good }, capital(&parts.join(", ")));
    let out = if busy {
        out.fix(fix(
            Group::WorthFixing,
            "Ask the host about the busy server",
            "The server had little processor time or memory to spare when we looked. Other sites on it may be part of the reason.",
            "Send the host these numbers and the time of the audit, and ask what is using the server.",
            "Under an hour, then waiting for the host",
        ))
    } else {
        out
    };
    let key_is_load = load.is_some();
    Some(if key_is_load { out.from(f, &LOAD_PER_CORE) } else { out.from(f, &MEMORY_FREE_PERCENT) })
}

fn disk(f: &FactSet) -> Option<Out> {
    let how = |why: &str| {
        fix(
            Group::Upkeep,
            "Free up disk space",
            why,
            "Delete old backups, logs and unused uploads, or ask the host for more space. A full disk can break updates, uploads and the database.",
            "About an hour",
        )
    };
    if let Some(free) = f.get(&DISK_FREE_BYTES) {
        let out =
            Out::new(if free < 100 * MB { Status::Problem } else { Status::Good }, format!("{} free", bytes(free)));
        return Some(
            if free < 100 * MB { out.fix(how(&format!("Only {} is left.", bytes(free)))) } else { out }
                .from(f, &DISK_FREE_BYTES),
        );
    }
    let out = match f.get(&DISK_STATUS)? {
        Health::Good => Out::new(Status::Good, "At least 100 MB free"),
        Health::Recommended => Out::new(Status::Problem, "Below 100 MB free, or WordPress couldn't tell")
            .fix(how("WordPress warns that disk space may be short.")),
        Health::Critical => Out::new(Status::Problem, "Below 20 MB free").fix(how("Less than 20 MB is left.")),
    };
    Some(out.from(f, &DISK_STATUS))
}

fn errors(f: &FactSet) -> Option<Out> {
    let total = f.get(&PHP_ERRORS)? as usize;
    let most = f.get(&PHP_ERRORS_REPEATED).unwrap_or(0) as usize;
    let out = if total == 0 {
        Out::new(Status::Good, "None found")
    } else if most > 1 {
        Out::new(
            Status::Problem,
            format!("{}, the most common one {most} times", count(total, "recent line", "recent lines")),
        )
        .fix(fix(
            Group::Upkeep,
            "Look into repeated PHP errors",
            "The same error keeps appearing in the server's PHP log, so part of the site may be broken.",
            "Open the PHP error log in the hosting panel and look for the plugin or theme named in the repeated lines.",
            "One to two hours",
        ))
    } else {
        Out::new(Status::Info, count(total, "recent line, none repeated", "recent lines, none repeated"))
    };
    Some(out.from(f, &PHP_ERRORS))
}

/// The few security results Site Health already gives. They are extra to the 25 checks.
fn security(f: &FactSet) -> Vec<CheckResult> {
    let results = f.get(&SECURITY).unwrap_or_default();
    let known: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "https_status",
            "Secure connection (HTTPS)",
            "On",
            "Not fully on",
            "Turn on HTTPS everywhere",
            "WordPress says the site doesn't fully use HTTPS, so what visitors type could be read on the way.",
            "Get a certificate from the host, usually free, then change the site address to https in Settings, General.",
        ),
        (
            "insecure_registration",
            "Open sign-ups",
            "New users get no special rights",
            "Anyone can sign up with editor or administrator rights",
            "Stop strangers signing up with special rights",
            "Anyone can create an account and gets rights to change the site.",
            "In Settings, General, set the default role to Subscriber or switch off membership. Then check the Users page for accounts you don't know.",
        ),
        (
            "background_updates",
            "Automatic security updates",
            "Working",
            "WordPress found something in the way",
            "Let WordPress install security updates",
            "WordPress says something stops its automatic security updates.",
            "Open Site Health and read the background updates result. It names what is in the way.",
        ),
    ];
    let mut out = vec![];
    for (test, name, good, bad, title, why, how) in known {
        let Some(r) = results.iter().find(|r| r.test == *test) else { continue };
        let fine = r.status == Health::Good;
        out.push(CheckResult {
            id: format!("security-{}", test.replace('_', "-")),
            area: Area::Security,
            name: (*name).into(),
            page: None,
            status: if fine { Status::Good } else { Status::Problem },
            value: (*if fine { good } else { bad }).into(),
            source: f.source(&SECURITY),
            limit: Some("Site Health's own result".into()),
            note: None,
            unlock: vec![],
            fix: (!fine).then(|| {
                fix(
                    if *test == "background_updates" { Group::Upkeep } else { Group::Security },
                    title,
                    *why,
                    how,
                    "Under an hour",
                )
            }),
        });
    }
    out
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
mod tests {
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
            let (i, p) = (image_files(&f).unwrap(), page_size(&f).unwrap());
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
            let out = browser_cache(&f, true).unwrap();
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
        assert_eq!(memory(&f).unwrap().status, Status::Good);
        let shop = Extension { name: "WooCommerce".into(), version: None, update: None, active: true };
        f.put(&PLUGINS, vec![shop], Source::Dashboard);
        assert_eq!(memory(&f).unwrap().status, Status::Problem);
    }

    #[test]
    fn a_large_site_health_total_is_judged_by_wordpress() {
        let mut f = FactSet::default();
        f.put(&AUTOLOAD_STATUS, Health::Critical, Source::Dashboard);
        f.put(&AUTOLOAD_BYTES, 2 * MB, Source::Dashboard);
        let out = autoload(&f).unwrap();
        assert_eq!((out.status, out.value.as_str()), (Status::Problem, "About 2 MB"));
    }
}
