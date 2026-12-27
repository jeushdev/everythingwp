//! `everythingwp audit`: collect facts, run the checks, save the results.

use super::login::Collected;
use super::{Exit, Outcome, Stop, can_ask, print_json, runtime, yes};
use crate::audit::{Audit, new_folder};
use crate::collect::{address, google, server, site_health};
use crate::config;
use crate::facts::{FINAL_URL, FactSet, Facts, GOOGLE, PAGE_CUT, PHP_VERSION, Source, Visit, WORDPRESS_SEEN};
use crate::net::{Client, guard};
use crate::private;
use crate::report::{html, json, text};
use crate::{custom, design, secrets};
use std::path::{Path, PathBuf};
use url::Url;

pub const MOST_PAGES: usize = 5;

#[derive(Debug, Default, clap::Args)]
pub struct Args {
    /// The website address. Add up to four more pages of the same site, such as /cart/
    #[arg(required = true, num_args = 1..=MOST_PAGES, value_name = "ADDRESS")]
    pub addresses: Vec<String>,
    /// The text copied from Site Health's Info tab
    #[arg(long, value_name = "FILE", help_heading = "WordPress dashboard")]
    pub info: Option<PathBuf>,
    /// The saved Site Health Status page
    #[arg(long, value_name = "FILE", help_heading = "WordPress dashboard")]
    pub status: Option<PathBuf>,
    /// Confirm that the Site Health files came from this website
    #[arg(long, help_heading = "WordPress dashboard")]
    pub same_site: bool,
    /// Facts saved earlier by `everythingwp login`
    #[arg(long, value_name = "FILE", help_heading = "Other access")]
    pub facts: Option<PathBuf>,
    /// What the server script printed, saved in a file
    #[arg(long, value_name = "FILE", help_heading = "Hosting server", conflicts_with = "ssh")]
    pub server: Option<PathBuf>,
    /// Run the server script over SSH. Use the name you type after ssh
    #[arg(long, value_name = "NAME", help_heading = "Hosting server")]
    pub ssh: Option<String>,
    /// The folder on the server that holds this WordPress, if there are several
    #[arg(long, value_name = "FOLDER", help_heading = "Hosting server", requires = "ssh")]
    pub ssh_folder: Option<String>,
    /// Leave out Google's speed test even when a key is saved
    #[arg(long, help_heading = "Other access")]
    pub no_google: bool,
    /// Ask Google to test as a desktop computer instead of a phone
    #[arg(long, help_heading = "Other access")]
    pub desktop: bool,
    /// Add a design section: hard-to-read text, small buttons, phones and jumping content. Needs a Google key
    #[arg(long, help_heading = "Other access")]
    pub design: bool,
    /// Add checks of your own from a text file. See `everythingwp explain custom-checks`
    #[arg(long, value_name = "FILE", help_heading = "Other access")]
    pub checks: Vec<PathBuf>,
    /// Print a short result as JSON, for agents and scripts
    #[arg(long, help_heading = "Output")]
    pub json: bool,
    /// Never ask a question. Stop with a message if something is missing
    #[arg(long, help_heading = "Output")]
    pub no_questions: bool,
    /// Save this audit in a folder you choose
    #[arg(long, value_name = "FOLDER", help_heading = "Output")]
    pub out: Option<PathBuf>,
    /// The client's name, shown in the report
    #[arg(long, value_name = "NAME", help_heading = "Output")]
    pub client: Option<String>,
    /// Where you're testing from, shown in the report, such as "Manila, home connection"
    #[arg(long, value_name = "PLACE", help_heading = "Output")]
    pub from: Option<String>,
    /// Open the report when the audit is done
    #[arg(long, help_heading = "Output", conflicts_with = "no_open")]
    pub open: bool,
    /// Don't open the report
    #[arg(long, help_heading = "Output")]
    pub no_open: bool,
    /// Allow the address you typed to be inside a private network, for testing a local site
    #[arg(long)]
    pub allow_private: bool,
}

/// Reads the typed addresses. Later ones may be just a path.
pub fn addresses(typed: &[String]) -> Result<Vec<(Url, bool)>, Stop> {
    let bad = |m: String| Stop::new(Exit::Usage, m, "");
    let mut out: Vec<(Url, bool)> = vec![];
    for t in typed {
        let next = match out.first() {
            Some((first, added)) if t.starts_with('/') && !t.starts_with("//") => {
                let mut u =
                    first.join(t).map_err(|_| bad(format!("“{}” isn't a page address.", crate::text::clean(t, 80))))?;
                u.set_fragment(None);
                (u, *added)
            }
            _ => guard::parse_typed(t).map_err(bad)?,
        };
        if let Some((first, _)) = out.first() {
            if first.host_str() != next.0.host_str() || first.port() != next.0.port() {
                return Err(bad("One audit covers one website. Run a separate audit for each site.".into()));
            }
        }
        if !out.iter().any(|(u, _)| *u == next.0) {
            out.push(next);
        }
    }
    Ok(out)
}

pub fn site_name(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.into(),
    }
}

fn read(path: &Path) -> Result<Vec<u8>, Stop> {
    crate::text::read_file(path, 50 << 20).map_err(|m| Stop::new(Exit::Usage, m, ""))
}

fn same_host(a: &str, b: &str) -> bool {
    a.trim_start_matches("www.").eq_ignore_ascii_case(b.trim_start_matches("www."))
}

/// Reads the Site Health files and makes sure they belong to the site being audited.
fn dashboard(args: &Args, site: &Url, asking: bool) -> Result<(FactSet, Vec<String>), Stop> {
    let mut facts = FactSet::default();
    let mut warnings = vec![];
    if args.info.is_none() && args.status.is_none() {
        return Ok((facts, warnings));
    }
    let host = site.host_str().unwrap_or_default();
    let info = args.info.as_deref().map(read).transpose()?;
    let status = args.status.as_deref().map(read).transpose()?;
    let bad_file = |p: &Option<PathBuf>, m: String| {
        let name = p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        Stop::new(Exit::Needs, format!("{name}: {m}"), "For the steps, run: everythingwp explain site-health")
    };
    let read_info = info.as_deref().map(site_health::read_info).transpose().map_err(|m| bad_file(&args.info, m))?;
    let read_status =
        status.as_deref().map(site_health::read_status).transpose().map_err(|m| bad_file(&args.status, m))?;

    // Every address the files name must be this site.
    let named = [read_info.as_ref(), read_status.as_ref()].into_iter().flatten().filter_map(|r| r.host.as_deref());
    if let Some(found) = named.into_iter().find(|h| !same_host(h, host)).filter(|_| !args.same_site) {
        let found = crate::text::clean(found, 80);
        let q = format!("The Site Health files came from {found}, not {host}. Do both belong to the same website?");
        if !(asking && yes(&q)) {
            return Err(Stop::new(
                Exit::Needs,
                format!("The Site Health files came from {found}, not {host}."),
                "Save the pages from the right site. If it's the same website under another address, add --same-site.",
            ));
        }
    }
    let proven = match (&read_info, &read_status) {
        (Some(i), Some(s)) => s.host.is_some() && site_health::belong_together(i, s),
        (Some(one), None) | (None, Some(one)) => one.host.is_some(),
        _ => true,
    };
    if !proven && !args.same_site {
        let q = format!("WordPress leaves the address out of these files. Did they come from {host}?");
        if !(asking && yes(&q)) {
            return Err(Stop::new(
                Exit::Needs,
                format!(
                    "These Site Health files don't show which website they came from, so please confirm they belong to {host}."
                ),
                "If they do, add --same-site.",
            ));
        }
    }
    for read in [read_info, read_status].into_iter().flatten() {
        facts.merge(read.facts);
        warnings.extend(read.warnings);
    }
    Ok((facts, warnings))
}

/// Adds what the server script found, from a file or over SSH.
fn hosting(args: &Args, site: &Url, asking: bool, facts: &mut FactSet, warnings: &mut Vec<String>) -> Result<(), Stop> {
    let next = "For the steps, run: everythingwp explain server";
    let needs = |m: String| Stop::new(Exit::Needs, m, next);
    let text = if let Some(path) = &args.server {
        let raw = read(path)?;
        site_health::decode(&raw)
    } else if let Some(name) = &args.ssh {
        eprintln!("Running the server script over SSH. It only reads…");
        server::over_ssh(name, args.ssh_folder.as_deref(), asking).map_err(needs)?
    } else {
        return Ok(());
    };
    let got = server::read(&text).map_err(needs)?;
    let host = site.host_str().unwrap_or_default();
    if let Some(found) = got.host.as_deref().filter(|h| !same_host(h, host) && !args.same_site) {
        let found = crate::text::clean(found, 80);
        if !(asking
            && yes(&format!("The server's WordPress calls itself {found}, not {host}. Is it the same website?")))
        {
            return Err(Stop::new(
                Exit::Needs,
                format!("The server's WordPress calls itself {found}, not {host}."),
                "If it's the same website under another address, add --same-site.",
            ));
        }
    }
    if got.host.is_none() {
        warnings.push(format!(
            "The server facts don't say which website they belong to. We took your word that it's {host}."
        ));
    }
    facts.merge(got.facts);
    warnings.extend(got.warnings);
    Ok(())
}

/// Adds facts that the login command saved earlier.
fn collected(path: &Path, site: &Url, facts: &mut FactSet, warnings: &mut Vec<String>) -> Result<(), Stop> {
    let c = Collected::load(path).map_err(|m| Stop::new(Exit::Usage, m, ""))?;
    let name = site_name(site);
    if !same_host(&c.site, &name) {
        return Err(Stop::new(
            Exit::Usage,
            format!("The facts file is about {}, not {name}.", crate::text::clean(&c.site, 80)),
            "",
        ));
    }
    let days = jiff::Timestamp::now().duration_since(c.made).as_hours() / 24;
    if days >= 7 {
        warnings.push(format!("The WordPress login facts are {days} days old, so some may have changed."));
    }
    facts.merge(c.facts);
    Ok(())
}

/// Google tests the pages that loaded, one after another. It takes up to a minute for each.
async fn google_test(args: &Args, key: Option<&str>, facts: &mut Facts) {
    // Google's services are never private, so nothing the person allowed for the site applies.
    let Ok(client) = google::client() else { return };
    for page in &mut facts.pages {
        if page.visit != Visit::Loaded {
            continue;
        }
        let Some(key) = key else {
            if args.no_google {
                page.facts.miss(&GOOGLE, "Left out because --no-google was used.");
            }
            continue;
        };
        let Some(url) = page.facts.get(&FINAL_URL).and_then(|u| Url::parse(&u).ok()) else { continue };
        if args.allow_private && std::env::var_os("EVERYTHINGWP_TEST_GOOGLE").is_none() {
            page.facts.miss(&GOOGLE, "Google can't reach a private address.");
            continue;
        }
        eprintln!("  Waiting for Google's speed test, up to a minute…");
        google::collect(&client, key, &url, args.desktop, &mut page.facts).await;
    }
}

pub fn run(args: Args) -> Outcome {
    let asking = can_ask(args.no_questions || args.json);
    let list = addresses(&args.addresses)?;
    let (first, _) =
        list.first().cloned().ok_or_else(|| Stop::new(Exit::Usage, "No website address was given.", ""))?;
    // A mistake in a check file should stop the audit before it spends time on the site.
    let mut own_checks = vec![];
    for path in &args.checks {
        own_checks
            .extend(custom::load(path).map_err(|m| Stop::new(Exit::Usage, m, "Fix the file, then run it again."))?);
    }
    if let Some(id) = custom::repeated(&own_checks) {
        return Err(Stop::new(
            Exit::Usage,
            format!("Two of your check files use the id “{id}”."),
            "Give each check its own id.",
        ));
    }
    let place = place(&args)?;
    let (mut site_facts, mut warnings) = dashboard(&args, &first, asking)?;
    if let Some(path) = &args.facts {
        collected(path, &first, &mut site_facts, &mut warnings)?;
    }

    hosting(&args, &first, asking, &mut site_facts, &mut warnings)?;

    let mut named = guard::Named::default();
    if args.allow_private {
        for (url, added) in &list {
            named.add(url);
            if *added {
                // The plain http address is tried when https doesn't answer.
                let mut plain = url.clone();
                let _ = plain.set_scheme("http");
                named.add(&plain);
            }
        }
    }
    let client = Client::new(named)?;
    // The password store runs its own event loop on Linux, so it is read before ours starts.
    let key = if args.no_google { None } else { secrets::google_key() };
    let mut facts = Facts { site: site_facts, pages: vec![] };
    let say = |s: &str| eprintln!("  {s}…");
    runtime()?.block_on(async {
        for (url, added) in list {
            eprintln!("Looking at {}", crate::text::clean(url.as_str(), 100));
            facts.pages.push(address::collect(&client, url, added, &say).await);
        }
        google_test(&args, key.as_deref(), &mut facts).await;
    });

    // Every page comes from the same PHP. What an inside source said counts for more.
    if facts.site.get(&PHP_VERSION).is_none()
        && let Some(php) = facts.pages.iter().find_map(|p| p.facts.get(&PHP_VERSION))
    {
        facts.site.put(&PHP_VERSION, php, Source::Address);
    }
    for page in &mut facts.pages {
        if !args.allow_private
            && let Visit::Failed(why) = &mut page.visit
            && why.contains("inside a private network")
            && !why.contains("redirected")
        {
            why.push_str(" To test a site on your own network, add --allow-private.");
        }
    }
    let inside = facts.site.source(&PHP_VERSION).is_some_and(|s| s >= Source::Dashboard);
    if !inside && facts.pages.iter().any(|p| p.facts.get(&WORDPRESS_SEEN) == Some(false)) {
        warnings.push("We saw no sign of WordPress in what the site sent. Some sites hide it. If this isn't WordPress, the advice about plugins and WordPress settings doesn't fit.".into());
    }
    if facts.pages.iter().any(|p| p.facts.get(&PAGE_CUT) == Some(true)) {
        warnings.push(
            "A page was longer than 6 MB, so only its start was read. Files named after that weren't counted.".into(),
        );
    }

    let mut own_results = custom::run(&own_checks, &facts);
    if args.design {
        own_results.extend(design::run(&facts));
    }
    let used_files = args.info.is_some() || args.status.is_some();
    let mut audit = Audit::new(site_name(&first), args.from.clone(), facts, own_results, warnings);
    audit.proxied = client.proxied();
    audit.client = args.client.as_deref().map(|c| crate::text::clean(c, 80)).filter(|c| !c.is_empty());
    finish(&audit, &args, &place, asking)?;
    if used_files && !args.json {
        eprintln!(
            "\nDelete the saved Site Health files when you no longer need them. The Status page holds temporary security codes."
        );
    }
    Ok(if audit.blocked() {
        Exit::Blocked
    } else if audit.failed() {
        Exit::PageFailed
    } else {
        Exit::Worked
    })
}

/// Where the audit goes and how it looks.
struct Place {
    brand: config::Brand,
    /// The chosen folder, or none for a new one under the site's name.
    out: Option<PathBuf>,
    base: PathBuf,
}

/// Checks that the results can be saved, before any time is spent on the site.
fn place(args: &Args) -> Result<Place, Stop> {
    let brand = config::load()?.brand;
    let base = match &args.out {
        Some(d) => {
            if d.join("audit.json").exists() {
                return Err(Stop::new(
                    Exit::Usage,
                    format!("{} already holds an audit.", d.display()),
                    "Choose another folder so nothing is overwritten.",
                ));
            }
            d.clone()
        }
        None => config::audits_dir()?,
    };
    private::folder(&base)?;
    private::check(&base)?;
    Ok(Place { brand, out: args.out.clone(), base })
}

fn finish(audit: &Audit, args: &Args, place: &Place, asking: bool) -> Result<(), Stop> {
    let brand = &place.brand;
    let dir = match &place.out {
        Some(d) => d.clone(),
        None => new_folder(&place.base, audit)?,
    };
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    let (report, technical) = (dir.join("report.html"), dir.join("report-technical.html"));
    let (details, summary) = (dir.join("audit.json"), dir.join("summary.md"));
    private::write(&details, &serde_json::to_string_pretty(audit).map_err(|e| e.to_string())?)?;
    private::write(&report, &html::render(audit, brand, html::Version::Client, None))?;
    private::write(&technical, &html::render(audit, brand, html::Version::Technical, None))?;
    private::write(&summary, &text::summary(audit))?;
    if args.json {
        let files = json::Files { report: &report, technical: &technical, details: &details, summary: &summary };
        print_json(&json::result(audit, Some(&files)));
    } else {
        super::print_out(&text::terminal(audit));
        super::print_out(&format!(
            "Report:    {}\nTechnical: {}\nFor an AI chat, paste this file: {}",
            report.display(),
            technical.display(),
            summary.display()
        ));
        super::print_out(&format!("\nNext: {}", text::next_step(audit)));
    }
    if args.open || (asking && !args.no_open) {
        if opener::open(&report).is_err() {
            eprintln!("The report couldn't be opened by itself. Open the file above in your browser.");
        }
    }
    Ok(())
}
