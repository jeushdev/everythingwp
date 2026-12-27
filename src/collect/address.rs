//! Looks at a site from the outside, using only its address.

use super::{cache, html};
use crate::cause;
use crate::checks;
use crate::facts::*;
use crate::net::{Client, Followed, Limits, NetError, Response};
use crate::text;
use futures_util::StreamExt;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use url::Url;

const PAGE_LIMIT: Limits = Limits { time: Duration::from_secs(30), body: 6 << 20 };
const FILE_LIMIT: Limits = Limits { time: Duration::from_secs(20), body: 25 << 20 };
/// Stop starting new downloads after this long, or once this much has arrived.
const FILES_TIME: Duration = Duration::from_secs(25);
const FILES_BYTES: u64 = 80 << 20;
/// More rounds of visits only when they fit in this time.
const TIMING_TIME: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(300);
/// Who we say we are when we look at the page as a phone. Many sites send phones another page, or
/// smaller files under the same name, and some only compress files for browsers. Our own name
/// stays in it.
const PHONE: &str = concat!(
    "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Mobile Safari/537.36 everythingwp/",
    env!("CARGO_PKG_VERSION")
);

/// What a phone's browser says when it asks for a file of this kind.
fn as_phone(kind: FileKind, page: &Url) -> Vec<(&'static str, String)> {
    let accept = match kind {
        FileKind::Page => "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        FileKind::Image => "image/jxl,image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
        FileKind::Style => "text/css,*/*;q=0.1",
        _ => "*/*",
    };
    let mut headers =
        vec![("accept", accept.to_string()), ("user-agent", PHONE.to_string()), ("sec-ch-ua-mobile", "?1".to_string())];
    if kind != FileKind::Page {
        headers.push(("referer", format!("{}/", page.origin().ascii_serialization())));
    }
    headers
}
/// Extra visits when the time without a cache is close to a limit.
const MORE_VISITS: usize = 6;

pub async fn collect(client: &Client, url: Url, scheme_was_added: bool, say: &dyn Fn(&str)) -> PageFacts {
    let mut page = PageFacts { url: url.to_string(), visit: Visit::Loaded, facts: FactSet::default() };
    let first = match client.follow(url.clone(), &[], PAGE_LIMIT).await {
        Err(NetError::Failed(_)) if scheme_was_added => {
            let mut plain = url.clone();
            let _ = plain.set_scheme("http");
            page.url = plain.to_string();
            client.follow(plain, &[], PAGE_LIMIT).await
        }
        r => r,
    };
    let first = match first {
        Ok(f) => f,
        Err(e) => {
            page.visit = Visit::Failed(e.to_string());
            return page;
        }
    };
    let Ok(start) = Url::parse(&page.url) else {
        page.visit = Visit::Failed("The address isn't valid.".into());
        return page;
    };
    let parts = html::read(&first.response.text(), &first.response.url);
    if let Some(bad) = problem_with(&first.response) {
        page.visit = bad;
        return page;
    }

    if let Some(next) = &parts.sends_on {
        page.visit = Visit::Failed(format!(
            "The page only sends visitors on to {}. Test that address instead.",
            text::clean(next.as_str(), 200)
        ));
        return page;
    }

    let f = &mut page.facts;
    let address = Source::Address;
    f.put(&REQUESTED, text::clean(start.as_str(), 300), address);
    f.put(&FINAL_URL, text::clean(first.response.url.as_str(), 300), address);
    f.put(&WORDPRESS_SEEN, wordpress_seen(&first.response), address);
    f.put(&PAGE_CUT, first.response.cut, address);
    f.put(&FIRST_VISIT, sample(&first), address);
    if let Some(php) = php_label(&first.response) {
        f.put(&PHP_VERSION, php, address);
    }
    f.put(&REDIRECTS, first.redirects as u64, address);
    let private_path =
        first.response.url.path().split('/').any(|p| matches!(p, "cart" | "checkout" | "my-account" | "basket"));
    f.put(&PRIVATE_PAGE, parts.private_page || private_path, address);
    if let Some(label) = first.response.header("server-timing") {
        f.put(&SERVER_TIMING, text::clean(&label, 120), address);
    }

    say("Timing the page");
    match time_page(client, &start, &first.response.url).await {
        Ok(t) => put_timing(f, t, &first.response),
        Err(bad) => {
            page.visit = bad;
            page.facts = FactSet::default();
            return page;
        }
    }

    say("Measuring the files named in the page");
    // Phones can get another page than the one we timed. If the site turns this request away,
    // the first page is still a real one.
    let phone = client.follow(first.response.url.clone(), &as_phone(FileKind::Page, &start), PAGE_LIMIT).await.ok();
    let phone = phone.filter(|p| problem_with(&p.response).is_none());
    match phone.map(|p| (html::read(&p.response.text(), &p.response.url), p)) {
        Some((parts, page)) if parts.looks_like_html => measure_files(client, f, &page, &parts).await,
        _ => measure_files(client, f, &first, &parts).await,
    }
    page
}

/// The PHP version, on sites that tell everyone: "PHP/8.1.34".
fn php_label(r: &Response) -> Option<String> {
    let label = r.header("x-powered-by")?;
    let version = label.split("PHP/").nth(1)?.split(|c: char| !c.is_ascii_digit() && c != '.').next()?;
    (text::version_parts(version).len() >= 2).then(|| text::clean(version, 20))
}

/// Paths and labels that WordPress adds by itself. A site can hide them, so false isn't proof.
fn wordpress_seen(r: &Response) -> bool {
    let has = |h: &str, what: &str| r.header(h).is_some_and(|v| v.to_ascii_lowercase().contains(what));
    if has("link", "api.w.org") || has("x-redirect-by", "wordpress") || has("x-pingback", "xmlrpc.php") {
        return true;
    }
    let text = r.text().to_ascii_lowercase();
    ["/wp-content/", "/wp-includes/", "/wp-json", "content=\"wordpress", "api.w.org", "wp-block-"]
        .iter()
        .any(|s| text.contains(s))
}

/// Pages above this are never a bot check, so they aren't searched for one.
const SMALL_PAGE: usize = 100_000;

fn problem_with(r: &Response) -> Option<Visit> {
    let small = r.body.len() < SMALL_PAGE;
    let (title, empty) = if small { html::title_and_emptiness(&r.text()) } else { Default::default() };
    if let Some(why) = cache::blocked(r, &title) {
        return Some(Visit::Blocked(why));
    }
    if r.status != 200 {
        return Some(Visit::Failed(format!("The page answered with error code {}.", r.status)));
    }
    let kind = r.header("content-type").unwrap_or_default().to_ascii_lowercase();
    if !kind.is_empty() && !kind.contains("html") {
        return Some(Visit::Failed("The address leads to a file, not a web page.".into()));
    }
    if r.body.iter().all(u8::is_ascii_whitespace) {
        return Some(Visit::Failed("The page is empty.".into()));
    }
    if empty {
        return Some(Visit::Blocked(
            "The answer held no page, only a script that loads another one, as bot checks do. If a browser ends up at another address, test that one."
                .into(),
        ));
    }
    None
}

#[derive(Default)]
struct Visits {
    normal: Round,
    uncached: Round,
    first_build: Option<Sample>,
}

/// Visits of one kind, with what the caches said each time.
#[derive(Default)]
struct Round {
    timing: Timing,
    labels: Vec<Vec<CacheLabel>>,
    notes: Vec<Option<(&'static str, String)>>,
}

impl Round {
    fn add(&mut self, done: &Followed) {
        self.timing.samples.push(sample(done));
        self.labels.push(cache::labels(&done.response));
        self.notes.push(cache::note(&done.response));
    }

    /// Labels on more than half of the visits. A plugin's note adds one only when no header
    /// already says that the hosting sent a stored copy.
    fn usual(&self) -> Vec<CacheLabel> {
        let mut labels = usual(&self.labels);
        if !labels.iter().any(|l| l.layer == Layer::Hosting && l.answer == Answer::Hit) {
            labels.extend(cache::stored(&self.notes));
        }
        labels
    }
}

/// One visit that skips the cache, then at least three normal visits and three that skip the cache, taken in turns so that a
/// busy moment affects both.
async fn time_page(client: &Client, start: &Url, page: &Url) -> Result<Visits, Visit> {
    let mut v = Visits::default();
    let began = Instant::now();
    let seed = began_at();
    let skip = |n: usize| {
        let mut url = page.clone();
        url.query_pairs_mut().append_pair("ewp-check", &format!("{seed}{n}"));
        url
    };
    // The first visit that skips the cache can be much slower than the rest, so it's kept apart.
    let mut last_bad = match visit(client, skip(0), PAUSE).await {
        Ok(done) => {
            v.first_build = Some(sample(&done));
            None
        }
        Err(bad) => Some(bad),
    };
    // A firewall may refuse only the visits with the extra tag, so those stop by themselves.
    let mut refused = matches!(last_bad, Some(Visit::Blocked(_)));
    for round in 0..5 {
        if round >= 3 && began.elapsed() > TIMING_TIME || began.elapsed() > TIMING_TIME * 4 {
            break;
        }
        match visit(client, start.clone(), PAUSE).await {
            Ok(done) => v.normal.add(&done),
            Err(bad) => {
                let stop = matches!(bad, Visit::Blocked(_));
                last_bad = Some(bad);
                if stop {
                    break;
                }
            }
        }
        if !refused {
            match visit(client, skip(round + 1), PAUSE).await {
                Ok(done) => v.uncached.add(&done),
                Err(bad) => {
                    refused = matches!(bad, Visit::Blocked(_));
                    last_bad = Some(bad);
                }
            }
        }
    }
    // Close to a limit, five visits can land on either side of it. A few more settle it.
    let fast = !cause::is_slow(&v.normal.timing);
    for extra in 0..MORE_VISITS {
        if refused || !fast || began.elapsed() > TIMING_TIME * 2 || !cause::near_a_limit(&v.uncached.timing) {
            break;
        }
        match visit(client, skip(extra + 6), PAUSE * 3).await {
            Ok(done) => v.uncached.add(&done),
            Err(_) => break,
        }
    }
    if v.normal.timing.samples.len() < 3 {
        return Err(last_bad.unwrap_or(Visit::Failed("The page didn't answer often enough to time it.".into())));
    }
    Ok(v)
}

async fn visit(client: &Client, url: Url, pause: Duration) -> Result<Followed, Visit> {
    tokio::time::sleep(pause).await;
    let done = client.follow(url, &[], PAGE_LIMIT).await.map_err(|e| Visit::Failed(e.to_string()))?;
    match problem_with(&done.response) {
        Some(bad) => Err(bad),
        None => Ok(done),
    }
}

fn sample(f: &Followed) -> Sample {
    let r = &f.response;
    Sample {
        redirect_ms: f.redirect_ms,
        connect_ms: r.connect_ms,
        trip_ms: r.trip_ms,
        server_ms: r.server_ms,
        body_ms: r.body_ms,
    }
}

fn put_timing(f: &mut FactSet, v: Visits, first: &Response) {
    let source = Source::Address;
    let mut seen = CacheSeen { labels: v.normal.usual(), cdn: cache::cdn(first), ..Default::default() };
    let skipped = v.uncached.usual();
    let (normal_visits, uncached) = (v.normal.timing, v.uncached.timing);
    if uncached.samples.len() >= 3 {
        let (normal, skip) = (normal_visits.middle(Sample::page_ms), uncached.middle(Sample::page_ms));
        seen.skip_failed = skipped.iter().any(|l| l.answer == Answer::Hit);
        // Every normal visit has to beat every other one, so chance alone can't look like a cache.
        let (_, slowest_normal) = normal_visits.range(Sample::page_ms);
        let (fastest_skip, _) = uncached.range(Sample::page_ms);
        seen.faster = skip > normal * 2.0 && skip - normal > 150.0 && slowest_normal < fastest_skip;
        f.put(&TIMING_UNCACHED, uncached, source);
        if let Some(first) = v.first_build {
            f.put(&FIRST_BUILD, first, source);
        }
    } else {
        f.miss(&TIMING_UNCACHED, "The site didn't answer visits that skip its cache.");
    }
    f.put(&WAIT_MS, normal_visits.middle(Sample::whole_ms).round(), source);
    f.put(&SERVER_MS, normal_visits.middle(|s| s.server_ms).round(), source);
    f.put(&CACHE, seen, source);
    f.put(&TIMING, normal_visits, source);
}

/// Labels that appear on more than half of the visits.
fn usual(visits: &[Vec<CacheLabel>]) -> Vec<CacheLabel> {
    let mut counts: Vec<(CacheLabel, usize)> = vec![];
    for label in visits.iter().flatten() {
        match counts.iter_mut().find(|(l, _)| l == label) {
            Some((_, n)) => *n += 1,
            None => counts.push((label.clone(), 1)),
        }
    }
    counts.into_iter().filter(|(_, n)| n * 2 > visits.len()).map(|(l, _)| l).collect()
}

/// The part of a name that one owner controls: example.co.uk for shop.example.co.uk.
fn owner(url: &Url) -> String {
    match url.host() {
        Some(url::Host::Domain(d)) => psl::domain_str(d).unwrap_or(d).to_string(),
        _ => url.host_str().unwrap_or_default().to_string(),
    }
}

/// How large a video is, without downloading it.
async fn video_size(client: &Client, file: &html::NamedFile, page: &Url) -> Option<Response> {
    let mut r = client.look(file.url.clone(), &as_phone(file.kind, page), AGAIN_LIMIT).await.ok()?.response;
    if r.status == 200 {
        r.sent_bytes = r.header("content-length")?.trim().parse().ok()?;
    }
    Some(r)
}

/// Asks past the cache for files that say they may be kept only briefly. A CDN can go on sending
/// copies from before the site's settings changed. Returns what the fresh copies say.
async fn fresh_copies(client: &Client, stored: Vec<(usize, &Url)>) -> Vec<(usize, u64)> {
    let began = Instant::now();
    let seed = began_at();
    futures_util::stream::iter(stored.into_iter().take(60))
        .map(|(at, url)| async move {
            let mut url = url.clone();
            url.query_pairs_mut().append_pair("ewp-check", &format!("{seed}{at}"));
            let in_time = began.elapsed() < FILES_TIME;
            let r = if in_time { client.look(url, &[], AGAIN_LIMIT).await.ok()?.response } else { return None };
            (r.status == 200 && !cache::from_store(&r)).then(|| Some((at, keep_seconds(&r)?))).flatten()
        })
        .buffer_unordered(4)
        .filter_map(|x| async move { x })
        .collect()
        .await
}

/// A number that no earlier visit used, for addresses that no cache can know.
fn began_at() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis())
}

/// A file that holds the page up is timed again when it took longer than this.
const HOLDS_UP: f64 = 1000.0;
const AGAIN_LIMIT: Limits = Limits { time: Duration::from_secs(10), ..FILE_LIMIT };

/// One try at a file: the answer, if any, and the time a browser would have waited for it.
async fn fetch(client: &Client, file: &html::NamedFile, page: &Url, limits: Limits) -> (Option<Response>, f64) {
    let began = Instant::now();
    match client.follow(file.url.clone(), &as_phone(file.kind, page), limits).await {
        Ok(done) => {
            let r = done.response;
            // A browser is already connected to the page's own server.
            let connect = if r.url.origin() == page.origin() { 0.0 } else { r.connect_ms };
            let ms = done.redirect_ms + connect + r.server_ms + r.body_ms;
            (Some(r), ms)
        }
        Err(_) => (None, began.elapsed().as_secs_f64() * 1000.0),
    }
}

/// A file that holds the page up, after the styles that lead to it.
struct Held {
    chain: Vec<html::NamedFile>,
    ms: f64,
}

/// How deep and how many styles that load other styles are followed.
const IMPORT_DEPTH: usize = 3;
const MOST_IMPORTS: usize = 12;

/// Follows styles that load other styles. Browsers only learn about those once the first one has
/// arrived, so the times add up.
async fn follow_imports(client: &Client, styles: Vec<(&html::NamedFile, &Response, f64)>, page: &Url) -> Vec<Held> {
    let loads = |chain: &[html::NamedFile], r: &Response, ms: f64| -> Vec<(Vec<html::NamedFile>, f64)> {
        let text = r.text();
        let known = |u: &Url| chain.iter().any(|f| f.url == *u);
        html::imports(&text)
            .into_iter()
            .filter_map(|address| r.url.join(address).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https") && !known(u))
            .map(|url| {
                let next = html::NamedFile { url, kind: FileKind::Style, unsure: false };
                (chain.iter().cloned().chain([next]).collect(), ms)
            })
            .collect()
    };
    let mut next: Vec<_> = styles.iter().flat_map(|(file, r, ms)| loads(&[(*file).clone()], r, *ms)).collect();
    let mut held = vec![];
    for _ in 0..IMPORT_DEPTH {
        next.truncate(MOST_IMPORTS - held.len());
        let tries = next.into_iter().map(|(chain, before)| async move {
            let (response, ms) = fetch(client, &chain[chain.len() - 1], page, AGAIN_LIMIT).await;
            (chain, before, response, ms)
        });
        next = vec![];
        for (chain, before, response, ms) in futures_util::future::join_all(tries).await {
            let all = before + ms;
            if let Some(r) = response.filter(|r| r.status == 200) {
                next.extend(loads(&chain, &r, all));
            }
            // When the time went on the style that loads it, that one is to blame.
            if ms >= all / 4.0 {
                held.push(Held { chain, ms: all });
            }
        }
    }
    held
}

/// Times the slowest files that hold the page up twice more, because one slow download proves
/// little, and returns the slowest by its middle time.
async fn slowest_blocking(client: &Client, mut slow: Vec<Held>, page: &Url) -> Option<SlowFile> {
    slow.retain(|h| h.ms > HOLDS_UP);
    slow.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    slow.truncate(3);
    let timed = slow.into_iter().map(|held| async move {
        let mut tries = vec![(held.ms, true)];
        for _ in 0..2 {
            let (mut all, mut arrived) = (0.0, true);
            for file in &held.chain {
                let (response, ms) = fetch(client, file, page, AGAIN_LIMIT).await;
                all += ms;
                arrived &= response.is_some();
            }
            tries.push((all, arrived));
        }
        tries.sort_by(|a, b| a.0.total_cmp(&b.0));
        (held.chain, tries[1])
    });
    let timed = futures_util::future::join_all(timed).await;
    let (chain, (ms, arrived)) = timed.into_iter().max_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
    let (file, before) = chain.split_last()?;
    (ms > HOLDS_UP).then(|| SlowFile {
        name: text::file_name(file.url.path()),
        kind: file.kind,
        from: (owner(&file.url) != owner(page)).then(|| text::clean(file.url.host_str().unwrap_or_default(), 60)),
        through: before.last().map(|f| text::file_name(f.url.path())),
        ms: ms.round(),
        arrived,
    })
}

async fn measure_files(client: &Client, f: &mut FactSet, first: &Followed, parts: &html::PageParts) {
    let source = Source::Address;
    let page_url = &first.response.url;
    let page_owner = owner(page_url);
    let began = Instant::now();
    let total = std::sync::atomic::AtomicU64::new(0);
    let total = &total;

    let mut results: Vec<(usize, Option<Response>, f64)> = futures_util::stream::iter(parts.files.iter().enumerate())
        .map(|(i, file)| async move {
            if began.elapsed() > FILES_TIME || total.load(std::sync::atomic::Ordering::Relaxed) > FILES_BYTES {
                return (i, None, 0.0);
            }
            if file.kind == FileKind::Video {
                return (i, video_size(client, file, page_url).await, 0.0);
            }
            let (got, ms) = fetch(client, file, page_url, FILE_LIMIT).await;
            if let Some(r) = &got {
                total.fetch_add(r.sent_bytes, std::sync::atomic::Ordering::Relaxed);
            }
            // Text is needed below to work out compression. Drop image data right away.
            (
                i,
                got.map(|mut r| {
                    if !is_text(&r) {
                        r.body = vec![];
                    }
                    r
                }),
                ms,
            )
        })
        .buffer_unordered(4)
        .collect()
        .await;
    // Files finish in any order. The page's own order gives the same report every time.
    results.sort_by_key(|r| r.0);

    let mut files = vec![describe(&first.response, FileKind::Page, true, text::file_name(page_url.path()))];
    files[0].name = "The page itself".into();
    let mut skipped = parts.too_many as u64;
    let mut sizes: HashMap<&Url, u64> = HashMap::new();
    let mut small: Option<(&Url, u64)> = None;
    let mut missing = vec![];
    let mut stored = vec![];
    let mut slow = vec![];
    let mut styles = vec![];
    for (i, response, ms) in &results {
        let named = &parts.files[*i];
        // Even a file that isn't there holds the page up until the server has said so.
        let style = parts.blocking_styles.contains(&named.url);
        if style || parts.blocking_scripts.contains(&named.url) {
            slow.push(Held { chain: vec![named.clone()], ms: *ms });
        }
        if let Some(r) = response.as_ref().filter(|r| style && r.status == 200) {
            styles.push((named, r, *ms));
        }
        let r = match response {
            Some(r) if r.status == 200 => r,
            Some(r) if matches!(r.status, 404 | 410) => {
                missing.push(MissingFile { name: text::file_name(named.url.path()), kind: named.kind });
                continue;
            }
            _ => {
                skipped += 1;
                continue;
            }
        };
        let own = owner(&named.url) == page_owner;
        let mut file = describe(r, named.kind, own, text::file_name(named.url.path()));
        file.unsure = named.unsure;
        if own && checks::kept_briefly(&file) && (cache::cdn(r).is_some() || cache::from_store(r)) {
            stored.push((files.len(), &named.url));
        }
        sizes.insert(&named.url, file.bytes);
        let plain_file = matches!(named.kind, FileKind::Style | FileKind::Script);
        if plain_file && own && file.bytes < 60_000 && cache::cdn(r).is_none() && small.is_none_or(|s| file.bytes < s.1)
        {
            small = Some((&named.url, file.bytes));
        }
        files.push(file);
    }
    for (at, seconds) in fresh_copies(client, stored).await {
        files[at].fresh_keep_seconds = Some(seconds);
    }
    f.put(&PLAIN_TEXT_FILES, files.iter().filter(|x| x.own && x.could_save.is_some()).count() as u64, source);
    f.put(&PAGE_BYTES, files.iter().map(|x| x.bytes).sum::<u64>(), source);
    f.put(&FILES_SKIPPED, skipped, source);
    f.put(&FILES, files, source);
    f.put(&MISSING_FILES, missing, source);
    slow.extend(follow_imports(client, styles, page_url).await);
    if let Some(file) = slowest_blocking(client, slow, page_url).await {
        f.put(&SLOW_BLOCKING_FILE, file, source);
    }
    f.put(&BLOCKING_SCRIPTS, parts.blocking_scripts.len() as u64, source);
    f.put(&BLOCKING_STYLES, parts.blocking_styles.len() as u64, source);

    // The first image that is big enough to be the main one. Logos and icons are passed over.
    let main = parts.images.iter().filter(|i| !i.logo).take(8).find(|i| {
        i.width.is_none_or(|w| w >= 300) && sizes.get(&i.url).is_some_and(|b| *b >= 20_000 || i.width.is_some())
    });
    f.put(&MAIN_IMAGE_LATE, main.is_some_and(|i| i.late), source);

    if let Some((url, _)) = small {
        let mut times = vec![];
        for _ in 0..3 {
            if let Ok(done) = client.follow(url.clone(), &[], FILE_LIMIT).await {
                if done.response.status == 200 {
                    times.push(done.response.server_ms);
                }
            }
        }
        times.sort_by(f64::total_cmp);
        if times.len() == 3 {
            f.put(&SMALL_FILE_MS, times[1].round(), source);
        }
    }
}

fn is_text(r: &Response) -> bool {
    let kind = r.header("content-type").unwrap_or_default().to_ascii_lowercase();
    ["text/", "javascript", "json", "xml", "svg"].iter().any(|t| kind.contains(t))
}

fn describe(r: &Response, kind: FileKind, own: bool, name: String) -> PageFile {
    let packed = r.header("content-encoding").is_some_and(|v| !v.trim().is_empty() && !v.contains("identity"));
    let mut could_save = None;
    // Google's rule: text of 1.4 KiB or more that would shrink by at least a tenth.
    if !packed && !r.cut && is_text(r) && r.body.len() >= 1434 {
        let saved = (r.body.len() as u64).saturating_sub(gzip_size(&r.body));
        if saved * 10 >= r.body.len() as u64 {
            could_save = Some(saved);
        }
    }
    PageFile {
        name,
        kind,
        bytes: r.sent_bytes,
        own,
        keep_seconds: keep_seconds(r),
        fresh_keep_seconds: None,
        could_save,
        unsure: false,
    }
}

fn gzip_size(data: &[u8]) -> u64 {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
    let _ = gz.write_all(data);
    gz.finish().map_or(data.len() as u64, |v| v.len() as u64)
}

/// How long browsers may keep a file without asking again.
fn keep_seconds(r: &Response) -> Option<u64> {
    let control = r.header("cache-control").unwrap_or_default().to_ascii_lowercase();
    let parts: Vec<&str> = control.split(',').map(str::trim).collect();
    if parts.iter().any(|p| matches!(*p, "no-store" | "no-cache")) {
        return Some(0);
    }
    if let Some(age) = parts.iter().find_map(|p| p.strip_prefix("max-age=")) {
        return age.trim_matches('"').parse().ok();
    }
    let date = |h: &str| {
        let v = r.header(h)?;
        jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(v.trim()).ok()
    };
    let expires = date("expires")?;
    let now = date("date").unwrap_or_else(jiff::Timestamp::now);
    Some((expires.as_second() - now.as_second()).max(0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_is_read_only_from_a_real_version() {
        let php = |label: &'static str| {
            let mut headers = hyper::header::HeaderMap::new();
            headers.insert("x-powered-by", hyper::header::HeaderValue::from_static(label));
            php_label(&Response { headers, ..Response::empty("https://x.test/") })
        };
        assert_eq!(php("PHP/7.4.33").as_deref(), Some("7.4.33"));
        assert_eq!(php("PleskLin, PHP/8.1.34-ubuntu").as_deref(), Some("8.1.34"));
        assert_eq!((php("PHP/"), php("Express"), php("PHP/x")), (None, None, None));
    }

    #[test]
    fn owners() {
        let o = |s: &str| owner(&Url::parse(s).unwrap());
        assert_eq!(o("https://cdn.shop.co.uk/a"), "shop.co.uk");
        assert_eq!(o("https://shop.co.uk/a"), "shop.co.uk");
        assert_ne!(o("https://fonts.googleapis.com/"), o("https://shop.co.uk/"));
    }

    #[test]
    fn only_labels_on_most_visits_count() {
        let hit = CacheLabel { layer: Layer::Hosting, name: "x".into(), answer: Answer::Hit };
        let miss = CacheLabel { answer: Answer::Miss, ..hit.clone() };
        assert_eq!(usual(&[vec![miss.clone()], vec![hit.clone()], vec![hit.clone()]]), [hit]);
    }
}
