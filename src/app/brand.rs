//! Your name, logo and colour on reports. Set once, used every time.

use super::{Exit, Outcome, Stop, print_out};
use crate::config;
use crate::text::clean;
use std::path::PathBuf;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Your business name
    #[arg(long)]
    name: Option<String>,
    /// How clients reach you, such as an email address
    #[arg(long)]
    contact: Option<String>,
    /// Your colour, such as #1a6b54
    #[arg(long)]
    color: Option<String>,
    /// A PNG, JPEG, WebP or SVG file under 500 KB
    #[arg(long, value_name = "FILE")]
    logo: Option<PathBuf>,
    /// Go back to an unbranded report
    #[arg(long)]
    clear: bool,
}

pub fn run(args: Args) -> Outcome {
    let usage = |m: String| Stop::new(Exit::Usage, m, "");
    let mut c = config::load()?;
    if args.clear {
        c.brand = config::Brand::default();
    }
    if let Some(n) = &args.name {
        c.brand.name = Some(clean(n, 80));
    }
    if let Some(n) = &args.contact {
        c.brand.contact = Some(clean(n, 120));
    }
    if let Some(text) = &args.color {
        let color = config::color(text).map_err(usage)?;
        if let Some(w) = config::color_warning(color) {
            eprintln!("Warning: {w}");
        }
        c.brand.color = Some(config::hex(color));
    }
    if let Some(path) = &args.logo {
        c.brand.logo = Some(config::logo(path).map_err(usage)?);
    }
    let changed =
        args.clear || args.name.is_some() || args.contact.is_some() || args.color.is_some() || args.logo.is_some();
    if changed {
        let path = config::save(&c)?;
        eprintln!("Saved in {}.", path.display());
    }
    let b = &c.brand;
    let show = |v: &Option<String>| v.clone().unwrap_or("not set".into());
    print_out(&format!(
        "Name:    {}\nContact: {}\nColour:  {}\nLogo:    {}\n\nSettings folder: {}",
        show(&b.name),
        show(&b.contact),
        show(&b.color),
        if b.logo.is_some() { "set" } else { "not set" },
        config::config_dir()?.display()
    ));
    Ok(Exit::Worked)
}
