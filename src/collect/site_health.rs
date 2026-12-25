//! Reads the two Site Health pages a person saves from the WordPress dashboard:
//! the Info text from its copy button, and the saved Status page.

use crate::facts::*;
use crate::text::clean;
use base64::Engine;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use url::Url;

const SOURCE: Source = Source::Dashboard;
/// Tests that WordPress adds only after the page has loaded, and that we use.
const LATE_TESTS: &[&str] = &["page_cache", "background_updates", "https_status"];

#[derive(Debug, Default)]
pub struct Read {
    pub facts: FactSet,
    /// The site's host name, when the page shows it. Used to check the files belong together.
    pub host: Option<String>,
    /// Things the person should know, such as a page copied too early.
    pub warnings: Vec<String>,
    /// The page as text, only for comparing versions. Never saved: it holds security codes.
    page: String,
}

/// Turns a saved file into text. Windows Notepad may save UTF-16.
pub fn decode(raw: &[u8]) -> String {
    let wide = |rest: &[u8], little: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| if little { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    let text = match raw {
        [0xFF, 0xFE, rest @ ..] => wide(rest, true),
        [0xFE, 0xFF, rest @ ..] => wide(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(raw).into_owned(),
    };
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Reads the Info text. WordPress writes its field names in English in every language.
pub fn read_info(raw: &[u8]) -> Result<Read, String> {
    let text = decode(raw);
    let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("### ").and_then(|l| l.strip_suffix(" ###")) {
            // "wp-plugins-active (23)"
            let name = name.split(" (").next().unwrap_or(name).to_string();
            sections.entry(name.clone()).or_default();
            current = Some(name);
        } else if let (Some(name), Some((k, v))) = (&current, split_row(line)) {
            if let Some(rows) = sections.get_mut(name) {
                rows.push((k.to_string(), v.trim().to_string()));
            }
        }
    }
    if !sections.contains_key("wp-core") || !sections.contains_key("wp-server") {
        return Err("This doesn't look like the Site Health Info text. In WordPress, open Tools, Site Health, Info, \
                    press “Copy site info to clipboard”, and save what it copied."
            .into());
    }
    // The agent skill's browser code adds the site's name, which WordPress leaves out.
    let first = text.lines().next().unwrap_or_default().trim();
    let host = first.strip_prefix("everythingwp-site: ").map(|h| clean(h, 100).to_ascii_lowercase());
    let mut read = Read { host, ..Default::default() };
    let field = |section: &str, key: &str| {
        sections.get(section)?.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).filter(|v| v != "undefined")
    };
    let f = &mut read.facts;

    if let Some(v) = field("wp-core", "version") {
        f.put(&WP_VERSION, version(&v), SOURCE);
    }
    if let Some(v) = field("wp-core", "multisite").and_then(|v| yes_no(&v)) {
        f.put(&MULTISITE, v, SOURCE);
    }
    if let Some(v) = field("wp-server", "php_version") {
        f.put(&PHP_VERSION, version(&v), SOURCE);
    }
    if let Some(v) = field("wp-server", "memory_limit").and_then(|v| php_bytes(&v)) {
        f.put(&MEMORY_LIMIT, v, SOURCE);
    }
    if let Some(v) = field("wp-server", "opcode_cache").and_then(|v| yes_no(&v)) {
        f.put(&OPCACHE, v, SOURCE);
    }
    if let Some(v) = field("wp-constants", "WP_DEBUG").and_then(|v| yes_no(&v)) {
        f.put(&DEBUG, v, SOURCE);
    }
    if let Some(v) = field("wp-constants", "WP_DEBUG_DISPLAY").and_then(|v| yes_no(&v)) {
        f.put(&DEBUG_DISPLAY, v, SOURCE);
    }

    let sizes = sections.get("wp-paths-sizes");
    match field("wp-paths-sizes", "database_size") {
        Some(v) => match exact_bytes(&v) {
            Some(b) => f.put(&DB_BYTES, b, SOURCE),
            None => f.miss(&DB_BYTES, "The Info text was copied before WordPress had worked out the size."),
        },
        None => {
            f.miss(&DB_BYTES, "The Info text doesn't give a size. WordPress may not have been able to work it out.")
        }
    }
    if sizes.is_some_and(|s| s.iter().any(|(_, v)| v == "loading...")) {
        read.warnings.push(
            "The Info text was copied before the folder and database sizes had loaded. Wait until they appear, then copy it again."
                .into(),
        );
    }

    let f = &mut read.facts;
    let group = |name: &str, active: bool| -> Vec<Extension> {
        sections.get(name).map(|rows| rows.iter().map(|(k, v)| extension(k, v, active)).collect()).unwrap_or_default()
    };
    let mut plugins = group("wp-plugins-active", true);
    plugins.extend(group("wp-plugins-inactive", false));
    f.put(&PLUGINS_ACTIVE, plugins.iter().filter(|p| p.active).count() as u64, SOURCE);
    f.put(&PLUGINS_INACTIVE, plugins.iter().filter(|p| !p.active).count() as u64, SOURCE);
    f.put(&PLUGINS_OUTDATED, plugins.iter().filter(|p| p.update.is_some()).count() as u64, SOURCE);
    f.put(&PLUGINS, plugins, SOURCE);

    let mut themes: Vec<Extension> = vec![];
    for name in ["wp-active-theme", "wp-parent-theme"] {
        if let Some(title) = field(name, "name") {
            let v = field(name, "version").unwrap_or_default();
            themes.push(extension(&title, &format!("version: {v}"), true));
        }
    }
    themes.extend(group("wp-themes-inactive", false));
    f.put(&THEMES_INACTIVE, themes.iter().filter(|t| !t.active).count() as u64, SOURCE);
    f.put(&THEMES_OUTDATED, themes.iter().filter(|t| t.update.is_some()).count() as u64, SOURCE);
    f.put(&THEMES, themes, SOURCE);
    Ok(read)
}

/// Plugin names can hold a colon themselves, so look for what WordPress writes after the name.
fn split_row(line: &str) -> Option<(&str, &str)> {
    let at = [": version: ", ": author: "].iter().filter_map(|m| line.find(m)).min().or_else(|| line.find(": "))?;
    Some((&line[..at], &line[at + 2..]))
}

fn version(v: &str) -> String {
    clean(v.split_whitespace().next().unwrap_or(""), 30)
}

fn yes_no(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" | "" => Some(false),
        // WP_DEBUG_LOG and its relatives can hold a file path, which also means on.
        _ => None,
    }
}

/// PHP's own way of writing sizes: 256M, 1G, 268435456, or -1 for no limit (0 here).
pub fn php_bytes(v: &str) -> Option<u64> {
    let v = v.trim();
    if v == "-1" {
        return Some(0);
    }
    let digits: String = v.chars().take_while(char::is_ascii_digit).collect();
    let n: u64 = digits.parse().ok()?;
    let unit = match v[digits.len()..].trim().to_ascii_uppercase().as_str() {
        "" | "B" => 1,
        "K" | "KB" => 1 << 10,
        "M" | "MB" => 1 << 20,
        "G" | "GB" => 1 << 30,
        _ => return None,
    };
    n.checked_mul(unit)
}

/// "656.00 KB (671744 bytes)": the number of bytes is exact and the same in every language.
fn exact_bytes(v: &str) -> Option<u64> {
    let inside = v.rsplit_once('(')?.1;
    let digits: String = inside.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// "version: 1.0, author: Someone (latest version: 2.0), Auto-updates disabled"
fn extension(name: &str, details: &str, active: bool) -> Extension {
    let after = |mark: &str| {
        let rest = details.split_once(mark)?.1;
        let v: String = rest.chars().take_while(|c| !matches!(c, ',' | ')' | ' ')).collect();
        (!v.is_empty() && !v.starts_with('(')).then(|| clean(&v, 30))
    };
    let first = if details.starts_with("version: ") { after("version: ") } else { after(", version: ") };
    Extension { name: clean(name, 80), version: first, update: after("(latest version: "), active }
}

/// Reads the saved Status page, or the short list that an agent's browser made from it.
pub fn read_status(raw: &[u8]) -> Result<Read, String> {
    let mut text = decode(raw);
    if text.trim_start().starts_with('{') {
        return read_list(&text);
    }
    let head: String = text.chars().take(4000).collect::<String>().to_ascii_lowercase();
    if head.contains("multipart/related") || head.contains("content-type: multipart") {
        text = web_archive(&text)
            .ok_or("This web archive file couldn't be read. Save the page as “Webpage, Complete” instead.")?;
    }
    let mut found: HashMap<String, Health> = HashMap::new();
    let mut autoload = None;
    let mut read = Read { host: saved_from(&head), ..Default::default() };
    let mut any = false;

    if let Some(data) = site_health_data(&text) {
        any = true;
        let status = &data["site_status"];
        for t in items(&status["direct"]) {
            if let (Some(name), Some(result)) = (t["test"].as_str(), t["status"].as_str().and_then(health)) {
                if name == "autoloaded_options" {
                    autoload = t["description"].as_str().and_then(rounded_size);
                }
                found.insert(name.into(), result);
            }
        }
        // Later tests are listed by address, which tells us which site this is.
        let listed = items(&status["async"])
            .filter_map(|t| Url::parse(t["test"].as_str()?).ok()?.host_str().map(str::to_ascii_lowercase))
            .next();
        read.host = listed.or(read.host);
    }

    let doc = Html::parse_document(&text);
    let panels =
        Selector::parse("[aria-controls^='health-check-accordion-block-'], [id^='health-check-accordion-block-']")
            .expect("fixed selector");
    for panel in doc.select(&panels) {
        // A single-file save leaves out the closed panels, but keeps the buttons that name them.
        let id = panel.value().attr("aria-controls").or(panel.value().attr("id"));
        let Some(name) = id.and_then(|i| i.strip_prefix("health-check-accordion-block-")) else {
            continue;
        };
        let section = panel.ancestors().filter_map(ElementRef::wrap).find_map(|a| match a.value().attr("id")? {
            "health-check-issues-critical" => Some(Health::Critical),
            "health-check-issues-recommended" => Some(Health::Recommended),
            "health-check-issues-good" => Some(Health::Good),
            _ => None,
        });
        if let Some(result) = section {
            any = true;
            if name == "autoloaded_options" && autoload.is_none() && panel.value().name() != "button" {
                autoload = rounded_size(&panel.inner_html());
            }
            found.entry(name.into()).or_insert(result);
        }
    }
    if !any || found.is_empty() {
        return Err(if text.contains("user_login") && text.contains("wp-submit") {
            "This is the WordPress login page, not Site Health. Sign in first, then save the page again.".into()
        } else {
            "This doesn't look like the Site Health Status page. In WordPress, open Tools, Site Health, wait until the \
             tests finish, and save the page as “Webpage, Complete”."
                .into()
        });
    }
    fill(&mut read, &found, autoload);
    read.page = text;
    Ok(read)
}

/// Browsers write the page's address at the top of a file they save.
fn saved_from(head: &str) -> Option<String> {
    let at = ["saved from url=", "snapshot-content-location:"].iter().find_map(|m| head.split_once(m))?.1;
    let at = &at[at.find("http")?..];
    let end = at.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(at.len());
    Url::parse(&at[..end]).ok()?.host_str().map(str::to_string)
}

fn items(v: &Value) -> Box<dyn Iterator<Item = &Value> + '_> {
    match v {
        Value::Array(a) => Box::new(a.iter()),
        Value::Object(o) => Box::new(o.values()),
        _ => Box::new(std::iter::empty()),
    }
}

/// The results WordPress leaves in the page as data. The security codes beside them are
/// never copied out.
fn site_health_data(text: &str) -> Option<Value> {
    for (at, _) in text.match_indices("SiteHealth") {
        let rest = text[at + "SiteHealth".len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let mut stream = serde_json::Deserializer::from_str(rest.trim_start()).into_iter::<Value>();
        if let Some(Ok(v)) = stream.next() {
            if v.get("site_status").is_some() {
                return Some(v);
            }
        }
    }
    None
}

fn health(s: &str) -> Option<Health> {
    match s {
        "good" => Some(Health::Good),
        "recommended" => Some(Health::Recommended),
        "critical" => Some(Health::Critical),
        _ => None,
    }
}

/// The size WordPress puts in its sentence about autoloaded options, such as "(size: 2 MB)".
/// Units are written differently in some languages. When unsure we leave the size out.
fn rounded_size(html: &str) -> Option<u64> {
    let text: String = html.replace("&nbsp;", " ").replace("&#160;", " ").replace(['\u{a0}', '\u{202f}'], " ");
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>'))
        .filter(|w| !w.is_empty())
        .collect();
    words.windows(2).find_map(|w| {
        let unit: u64 = match w[1].trim_end_matches([',', '.', ';']).to_lowercase().as_str() {
            "kb" | "ko" | "кб" | "kib" => 1 << 10,
            "mb" | "mo" | "мб" | "mib" => 1 << 20,
            "gb" | "go" | "гб" => 1 << 30,
            _ => return None,
        };
        let n: f64 = w[0].replace(',', ".").parse().ok()?;
        Some((n * unit as f64) as u64)
    })
}

/// The short list from the agent skill's fixed browser code.
fn read_list(text: &str) -> Result<Read, String> {
    let bad = || "This list of Site Health results couldn't be read. Run the skill's browser code again.".to_string();
    let v: Value = serde_json::from_str(text.trim()).map_err(|_| bad())?;
    let tests = v["tests"].as_object().ok_or_else(bad)?;
    let found: HashMap<String, Health> =
        tests.iter().filter_map(|(k, s)| Some((k.clone(), health(s.as_str()?)?))).collect();
    if found.is_empty() {
        return Err(bad());
    }
    let mut read = Read { host: v["host"].as_str().map(|h| clean(h, 100).to_ascii_lowercase()), ..Default::default() };
    fill(&mut read, &found, v["autoload"].as_str().and_then(rounded_size));
    Ok(read)
}

fn fill(read: &mut Read, found: &HashMap<String, Health>, autoload: Option<u64>) {
    let f = &mut read.facts;
    let get = |name: &str| found.get(name).copied();
    if let Some(s) = get("wordpress_version") {
        f.put(&WP_LATEST, s == Health::Good, SOURCE);
    }
    let pairs = [
        ("plugin_version", &PLUGINS_STATUS),
        ("theme_version", &THEMES_STATUS),
        ("is_in_debug_mode", &DEBUG_STATUS),
        ("scheduled_events", &CRON_STATUS),
        ("autoloaded_options", &AUTOLOAD_STATUS),
        ("persistent_object_cache", &OBJECT_CACHE_STATUS),
        ("available_updates_disk_space", &DISK_STATUS),
        ("page_cache", &CACHE_STATUS),
    ];
    for (name, key) in pairs {
        if let Some(s) = get(name) {
            f.put(key, s, SOURCE);
        }
    }
    if let Some(b) = autoload.filter(|_| get("autoloaded_options").is_some()) {
        f.put(&AUTOLOAD_BYTES, b, SOURCE);
    }
    if let Some(s) = get("opcode_cache") {
        f.put(&OPCACHE, s == Health::Good, SOURCE);
    }
    if get("persistent_object_cache").is_none() {
        f.miss(
            &OBJECT_CACHE_STATUS,
            "The saved Status page doesn't hold this result. WordPress shows it only on live sites.",
        );
    }
    let security: Vec<SecurityResult> = ["https_status", "insecure_registration", "background_updates"]
        .iter()
        .filter_map(|t| Some(SecurityResult { test: (*t).into(), status: get(t)? }))
        .collect();
    f.put(&SECURITY, security, SOURCE);
    let missing: Vec<String> = LATE_TESTS.iter().filter(|t| get(t).is_none()).map(|t| (*t).to_string()).collect();
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(|m| m.replace('_', " ")).collect();
        read.warnings.push(format!(
            "The Status page doesn't hold these results: {}. They appear after the page loads, so wait for the tests to finish and save it as “Webpage, Complete”. A staging site may not show all of them.",
            crate::text::list(&names)
        ));
    }
    f.put(&STATUS_MISSING, missing, SOURCE);
}

/// The web page inside a "Webpage, Single File" (.mhtml) save.
fn web_archive(text: &str) -> Option<String> {
    let mark = text.split("boundary=").nth(1)?;
    let mark = mark.trim_start_matches('"').split(['"', '\n', ';']).next()?.trim();
    text.split(&format!("--{mark}")).skip(1).find_map(|part| {
        let (head, body) = part.trim_start_matches('\n').split_once("\n\n")?;
        let head = head.to_ascii_lowercase();
        if !head.contains("text/html") {
            return None;
        }
        let page = if head.contains("quoted-printable") {
            quoted_printable(body)
        } else if head.contains("base64") {
            let packed: String = body.split_whitespace().collect();
            String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(packed).ok()?).into_owned()
        } else {
            body.to_string()
        };
        page.contains("health-check-").then_some(page)
    })
}

fn quoted_printable(body: &str) -> String {
    let joined = body.replace("=\n", "");
    let bytes = joined.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'=').then(|| bytes.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// True when both files show the same PHP and WordPress versions, so the Info text can
/// safely be taken to belong to the site the Status page names.
pub fn belong_together(info: &Read, status: &Read) -> bool {
    if info.host.is_some() {
        return info.host == status.host;
    }
    let (Some(php), Some(wp)) = (info.facts.get(&PHP_VERSION), info.facts.get(&WP_VERSION)) else { return false };
    status.page.contains(&format!("({php})")) && status.page.contains(&format!("ver={wp}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "`\n### wp-core ###\n\nversion: 7.2\nmultisite: false\n\n### wp-paths-sizes ###\n\ndatabase_size: 656,00 KB (671744 bytes)\n\n### wp-active-theme ###\n\nname: Shop (shop)\nversion: 1.0 (latest version: 1.2)\n\n### wp-plugins-active (2) ###\n\nForms: Pro: version: 1.0, author: A, B (latest version: 2.0), Auto-updates disabled\nOdd: author: (undefined), version: (undefined)\n\n### wp-plugins-inactive (1) ###\n\nOld: version: 3, author: C, Auto-updates disabled\n\n### wp-server ###\n\nphp_version: 8.1.2 64bit\nmemory_limit: 128M\nopcode_cache: false\n\n### wp-constants ###\n\nWP_DEBUG: true\n\n`";

    #[test]
    fn info_text_is_read_whatever_the_line_endings() {
        let windows = INFO.replace('\n', "\r\n");
        let mut wide = vec![0xFF, 0xFE];
        wide.extend(windows.encode_utf16().flat_map(u16::to_le_bytes));
        for raw in [INFO.as_bytes().to_vec(), windows.clone().into_bytes(), wide] {
            let r = read_info(&raw).unwrap();
            let f = &r.facts;
            assert_eq!(f.get(&PHP_VERSION).as_deref(), Some("8.1.2"));
            assert_eq!(f.get(&DB_BYTES), Some(671_744));
            assert_eq!(f.get(&MEMORY_LIMIT), Some(128 << 20));
            assert_eq!(
                (f.get(&PLUGINS_ACTIVE), f.get(&PLUGINS_INACTIVE), f.get(&PLUGINS_OUTDATED)),
                (Some(2), Some(1), Some(1))
            );
            assert_eq!(f.get(&THEMES_OUTDATED), Some(1));
            assert_eq!((f.get(&DEBUG), f.get(&OPCACHE)), (Some(true), Some(false)));
            assert!(r.warnings.is_empty());
            assert_eq!(f.get(&PLUGINS).unwrap()[0].name, "Forms: Pro");
        }
    }

    #[test]
    fn an_early_copy_is_noticed() {
        let r = read_info(INFO.replace("656,00 KB (671744 bytes)", "loading...").as_bytes()).unwrap();
        assert_eq!(r.facts.get(&DB_BYTES), None);
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn junk_gives_a_clear_error() {
        for junk in
            [&b""[..], b"hello", b"\xff\xfe\x00", b"{", b"{\"tests\":[]}", b"<html></html>", b"\x00\x01\x02\xff"]
        {
            assert!(read_info(junk).is_err());
            assert!(read_status(junk).is_err());
        }
    }

    #[test]
    fn late_results_come_from_the_page_and_codes_are_left_behind() {
        let page = r#"<script>var SiteHealth = {"nonce":{"site_status":"SECRET1"},"site_status":{"direct":[
            {"test":"autoloaded_options","status":"critical","description":"<p>1 234 options (Gr\u00f6\u00dfe: 2&nbsp;MB)</p>"}],
            "async":[{"test":"https:\/\/x.test\/wp-json\/a"}]}};</script>
            <div id="health-check-issues-recommended"><div><div id="health-check-accordion-block-page_cache"></div></div></div>"#;
        let r = read_status(page.as_bytes()).unwrap();
        assert_eq!(r.facts.get(&AUTOLOAD_BYTES), Some(2 << 20));
        assert_eq!(r.facts.get(&CACHE_STATUS), Some(Health::Recommended));
        assert_eq!(r.host.as_deref(), Some("x.test"));
        assert!(r.warnings[0].contains("https status"));
        assert!(!serde_json::to_string(&r.facts).unwrap().contains("SECRET"));
    }

    #[test]
    fn php_sizes() {
        assert_eq!(php_bytes("1G"), Some(1 << 30));
        assert_eq!(php_bytes("-1"), Some(0));
        assert_eq!(php_bytes("99999999999999999999G"), None);
        assert_eq!(php_bytes("lots"), None);
    }
}
