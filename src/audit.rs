//! One saved audit: the facts, the results and where they were measured.

use crate::cause::{Diagnosis, Kind, diagnose};
use crate::checks::{self, CheckResult, Tally, tally};
use crate::facts::Facts;
use crate::private;
use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Raised whenever saved audits change shape.
pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Audit {
    pub format: u32,
    pub version: String,
    /// The site's name, such as example.com.
    pub site: String,
    pub made: ZonedDateTime,
    /// Where the visits came from, in the person's words or by time zone.
    pub from: String,
    /// The client's name for the reports, when one was given.
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub proxied: bool,
    /// Things that limited this audit, in our own words.
    #[serde(default)]
    pub warnings: Vec<String>,
    pub tally: Tally,
    pub diagnosis: Diagnosis,
    pub results: Vec<CheckResult>,
    pub facts: Facts,
}

impl Audit {
    pub fn new(
        site: String,
        from: Option<String>,
        facts: Facts,
        extra: Vec<CheckResult>,
        warnings: Vec<String>,
    ) -> Self {
        let made = ZonedDateTime::now();
        let today = made.date();
        let mut results = checks::run(&facts, today);
        results.extend(extra);
        let diagnosis = diagnose(&facts, &results, today);
        let from = from.map(|f| crate::text::clean(&f, 80)).filter(|f| !f.is_empty()).unwrap_or_else(|| {
            match made.time_zone().iana_name() {
                Some(name) if name != "UTC" && name != "Etc/UTC" => {
                    format!("a computer in the {} time zone", name.replace('_', " "))
                }
                _ => "this computer".into(),
            }
        });
        Audit {
            format: FORMAT,
            version: env!("CARGO_PKG_VERSION").into(),
            site,
            made,
            from,
            client: None,
            proxied: false,
            warnings,
            tally: tally(&results),
            diagnosis,
            results,
            facts,
        }
    }

    pub fn blocked(&self) -> bool {
        self.diagnosis.kind == Kind::Blocked
    }

    pub fn failed(&self) -> bool {
        self.diagnosis.kind == Kind::Failed
    }

    pub fn date(&self) -> String {
        self.made.strftime("%-d %B %Y").to_string()
    }

    pub fn time(&self) -> String {
        self.made.strftime("%H:%M").to_string()
    }

    /// A page's short name for people: "/", "/cart/".
    pub fn page_label(&self, i: usize) -> String {
        let url = self.facts.pages.get(i).map(|p| p.url.as_str()).unwrap_or_default();
        match url::Url::parse(url) {
            Ok(u) if u.path() == "/" && u.query().is_none() => "Home page".into(),
            Ok(u) => crate::text::clean(&u[url::Position::BeforePath..url::Position::AfterQuery], 60),
            Err(_) => "Page".into(),
        }
    }

    pub fn load(path: &Path) -> Result<Audit, String> {
        let shown = path.display();
        let file = if path.is_dir() { path.join("audit.json") } else { path.to_path_buf() };
        let raw = if file.is_file() {
            crate::text::read_file(&file, 100 << 20)?
        } else {
            return Err(format!("There's no saved audit at {shown}."));
        };
        let value: serde_json::Value =
            serde_json::from_slice(&raw).map_err(|_| format!("{shown} isn't a saved audit."))?;
        match value["format"].as_u64() {
            Some(n) if n > u64::from(FORMAT) => {
                Err(format!("{shown} was made by a newer everythingwp. Update the program to open it."))
            }
            Some(_) => serde_json::from_value(value).map_err(|_| format!("{shown} is damaged and can't be read.")),
            None => Err(format!("{shown} isn't a saved audit.")),
        }
    }
}

/// A site's name turned into a safe folder name.
pub fn folder_name(site: &str) -> String {
    let s: String = site
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') { c } else { '-' })
        .take(100)
        .collect();
    let s = s.trim_matches(['.', '-']).to_string();
    if s.is_empty() { "site".into() } else { s }
}

/// Makes a new folder for an audit, never reusing one that exists.
pub fn new_folder(base: &Path, audit: &Audit) -> Result<PathBuf, String> {
    let site = base.join(folder_name(&audit.site));
    private::folder(&site)?;
    let stamp = audit.made.strftime("%Y-%m-%d-%H%M%S").to_string();
    for n in 1..100 {
        let dir = site.join(if n == 1 { stamp.clone() } else { format!("{stamp}-{n}") });
        match private::new_folder(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Couldn't create {}: {e}", dir.display())),
        }
    }
    Err("Couldn't create a folder for this audit.".into())
}
