//! Commands that work on saved audits: list them, compare two, or make the reports again.

use super::{Exit, Outcome, Stop, can_ask, print_json, print_out};
use crate::audit::{Audit, folder_name};
use crate::compare::{bare, compare};
use crate::config;
use crate::private;
use crate::report::{compare as pages, html, text};
use std::path::{Path, PathBuf};

#[derive(Debug, clap::Args)]
pub struct CompareArgs {
    /// A website, to compare its last two audits. Or two saved audits
    #[arg(required = true, num_args = 1..=2, value_name = "SITE or AUDIT")]
    what: Vec<String>,
    /// Print the result as JSON
    #[arg(long)]
    pub json: bool,
    /// The client's name, shown in the report
    #[arg(long, value_name = "NAME")]
    client: Option<String>,
    /// Don't open the report
    #[arg(long)]
    no_open: bool,
}

#[derive(Debug, clap::Args)]
pub struct ReportArgs {
    /// A saved audit's folder or audit.json file
    audit: PathBuf,
    /// The client's name, shown in the report
    #[arg(long, value_name = "NAME")]
    client: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct ListArgs {
    /// Only this website
    site: Option<String>,
}

/// The saved audits of one site, oldest first. With and without www is the same site.
pub fn of_site(site: &str) -> Result<Vec<PathBuf>, String> {
    let base = config::audits_dir()?;
    let name = folder_name(site);
    let name = bare(&name);
    let mut all: Vec<PathBuf> = [name.to_string(), format!("www.{name}")]
        .iter()
        .filter_map(|n| std::fs::read_dir(base.join(n)).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()).filter(|p| p.join("audit.json").is_file()))
        .collect();
    // Folder names are dates, so they sort by age.
    all.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(all)
}

pub fn site_of(typed: &str) -> Result<String, Stop> {
    super::audit::addresses(&[typed.to_string()])
        .map(|l| l.first().map(|(u, _)| super::audit::site_name(u)).unwrap_or_default())
}

pub fn run_compare(args: CompareArgs) -> Outcome {
    let (a, b) = match args.what.as_slice() {
        [one] => {
            let site = site_of(one)?;
            let all = of_site(&site)?;
            let [.., a, b] = all.as_slice() else {
                return Err(Stop::new(
                    Exit::Needs,
                    format!(
                        "There {} of {site}, and a comparison needs two.",
                        if all.is_empty() { "are no saved audits" } else { "is only one saved audit" }
                    ),
                    format!("Run: everythingwp audit {site}"),
                ));
            };
            (a.clone(), b.clone())
        }
        [a, b] => (PathBuf::from(a), PathBuf::from(b)),
        _ => return Err(Stop::new(Exit::Usage, "Name a website or two saved audits.", "")),
    };
    let load = |p: &Path| {
        Audit::load(p).map_err(|m| Stop::new(Exit::Usage, m, "To see saved audits, run: everythingwp audits"))
    };
    let (x, y) = (load(&a)?, load(&b)?);
    let c = compare(&x, &y).map_err(|m| Stop::new(Exit::Usage, m, ""))?;
    let brand = config::load()?.brand;
    let newest = if x.made.timestamp() <= y.made.timestamp() { &y } else { &x };
    let client = args.client.as_deref().or(newest.client.as_deref());
    let later = if x.made.timestamp() <= y.made.timestamp() { &b } else { &a };
    let dir = if later.is_dir() { later.clone() } else { later.parent().map(Path::to_path_buf).unwrap_or_default() };
    let path = std::path::absolute(dir.join("comparison.html")).map_err(|e| e.to_string())?;
    private::write(&path, &pages::page(&c, &brand, client))?;
    if args.json {
        let mut v = serde_json::to_value(&c).map_err(|e| e.to_string())?;
        v["result"] = if c.comparable { "ok" } else { "not_comparable" }.into();
        v["report"] = path.display().to_string().into();
        print_json(&v);
    } else {
        print_out(&pages::terminal(&c));
        print_out(&format!("Report: {}", path.display()));
        if can_ask(args.no_open) {
            let _ = opener::open(&path);
        }
    }
    Ok(Exit::Worked)
}

pub fn run_report(args: ReportArgs) -> Outcome {
    let a = Audit::load(&args.audit)
        .map_err(|m| Stop::new(Exit::Usage, m, "To see saved audits, run: everythingwp audits"))?;
    let dir = if args.audit.is_dir() {
        args.audit.clone()
    } else {
        args.audit.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let brand = config::load()?.brand;
    let client = args.client.as_deref();
    private::write(&dir.join("report.html"), &html::render(&a, &brand, html::Version::Client, client))?;
    private::write(&dir.join("report-technical.html"), &html::render(&a, &brand, html::Version::Technical, client))?;
    private::write(&dir.join("summary.md"), &text::summary(&a))?;
    print_out(&format!("Made the reports again in {}.", dir.display()));
    Ok(Exit::Worked)
}

pub fn run_list(args: ListArgs) -> Outcome {
    let base = config::audits_dir()?;
    let mut sites: Vec<String> = match &args.site {
        Some(s) => vec![site_of(s)?],
        None => std::fs::read_dir(&base)
            .map(|d| {
                d.flatten()
                    .filter(|e| e.path().is_dir())
                    .map(|e| bare(&e.file_name().to_string_lossy()).to_string())
                    .collect()
            })
            .unwrap_or_default(),
    };
    sites.sort();
    sites.dedup();
    let mut any = false;
    for site in sites {
        for path in of_site(&site)? {
            any = true;
            match Audit::load(&path) {
                Ok(a) => print_out(&format!(
                    "{}  {} {}  {}\n    {}",
                    a.site,
                    a.date(),
                    a.time(),
                    a.diagnosis.headline,
                    path.display()
                )),
                Err(m) => print_out(&m),
            }
        }
    }
    if !any {
        print_out(&format!("There are no saved audits in {}.", base.display()));
    }
    Ok(Exit::Worked)
}
