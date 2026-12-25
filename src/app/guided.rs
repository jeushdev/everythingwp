//! What happens when someone runs everythingwp with nothing after it: a few questions, an
//! audit, and the report in their browser.

use super::{Exit, Outcome, Stop, ask, audit, can_ask, explain, login, yes};
use crate::net::guard;
use crate::secrets;
use std::path::PathBuf;

pub fn run() -> Outcome {
    if !can_ask(false) {
        return Err(Stop::new(
            Exit::Usage,
            "Without a terminal, everythingwp can't ask questions, so name the website.",
            "Try: everythingwp audit example.com --json",
        ));
    }
    let done = questions();
    // Opened by a double click, the window would close before anyone could read it.
    if let Err(stop) = &done {
        stop.show(false);
    }
    ask("\nPress Enter to finish.");
    Ok(done.unwrap_or_else(|s| s.exit))
}

fn questions() -> Outcome {
    eprintln!("everythingwp finds out why a WordPress site is slow. It changes nothing on the site.");
    eprintln!("Press Enter to skip a question you don't need, or Ctrl+C to stop.\n");
    let left = || Stop::new(Exit::Needs, "No website address was given.", "");

    let mut args = audit::Args::default();
    let first = loop {
        let typed = ask("Website address, such as example.com:").ok_or_else(left)?;
        match audit::addresses(std::slice::from_ref(&typed)) {
            Ok(_) if !typed.is_empty() => break typed,
            Ok(_) => {}
            Err(stop) => stop.show(false),
        }
    };
    if inside_network(&first) {
        args.allow_private = yes("That address is inside your own network. Is it a site you're testing locally?");
    }
    loop {
        let more = ask("Other pages to test, such as /cart/ /shop/ (up to four, Enter for none):").unwrap_or_default();
        let mut all = vec![first.clone()];
        all.extend(more.split([' ', ',']).filter(|s| !s.is_empty()).map(String::from));
        match audit::addresses(&all) {
            Ok(_) if all.len() <= audit::MOST_PAGES => {
                args.addresses = all;
                break;
            }
            Ok(_) => eprintln!("That's too many. Five pages is the most for one audit."),
            Err(stop) => stop.show(false),
        }
    }

    eprintln!("\nWhat else can you open for this site?");
    eprintln!("  1  Nothing more. Test the address only");
    eprintln!("  2  The WordPress dashboard. You save two pages, and nothing is typed on the site");
    eprintln!("  3  A WordPress administrator login, with a password made for this one use");
    eprintln!("  4  The hosting server, over SSH");
    loop {
        match ask("Type 1, 2, 3 or 4 (Enter for 1):").as_deref() {
            None | Some("" | "1") => break,
            Some("2") => {
                dashboard(&mut args)?;
                break;
            }
            Some("3") => {
                match login::collect(&login::Args::once(&first, args.allow_private)) {
                    Ok(path) => args.facts = Some(path),
                    Err(stop) => {
                        stop.show(false);
                        if !yes("\nCarry on with the address only?") {
                            return Ok(Exit::Needs);
                        }
                    }
                }
                break;
            }
            Some("4") => {
                args.ssh =
                    ask("The name you type after ssh, such as myclient or user@example.com:").filter(|s| !s.is_empty());
                if args.ssh.is_some() {
                    args.ssh_folder = ask("The folder that holds WordPress on the server (Enter to look for it):")
                        .filter(|s| !s.is_empty());
                }
                break;
            }
            Some(_) => {}
        }
    }

    if secrets::google_key().is_none() {
        eprintln!("\nGoogle's speed test is left out, because no key is saved. It's free, and");
        eprintln!("this shows how to get one: everythingwp explain google-key");
    } else {
        args.design = yes("\nAdd a design section, such as hard-to-read text and small buttons?");
    }
    args.client = ask("\nThe client's name for the report (Enter to leave it out):").filter(|s| !s.is_empty());
    eprintln!();
    audit::run(args)
}

/// Only a local site needs permission, so most people never see that question.
fn inside_network(typed: &str) -> bool {
    use std::net::ToSocketAddrs;
    let Ok((url, _)) = guard::parse_typed(typed) else { return false };
    let place =
        (url.host_str().unwrap_or_default().trim_matches(['[', ']']), url.port_or_known_default().unwrap_or(80));
    place.to_socket_addrs().is_ok_and(|mut found| found.any(|a| !guard::is_public(a.ip())))
}

/// The two Site Health files, or as many as the person has.
fn dashboard(args: &mut audit::Args) -> Result<(), Stop> {
    eprintln!("\n{}\n", explain::SITE_HEALTH_STEPS);
    eprintln!("When you have the files, drag each one into this window, or type where it is.");
    args.status = file("The saved Status page (Enter to skip):");
    args.info = file("The Info text (Enter to skip):");
    if args.status.is_none() && args.info.is_none() {
        eprintln!("No files, so only the address will be tested.");
    }
    Ok(())
}

fn file(question: &str) -> Option<PathBuf> {
    loop {
        let typed = ask(question)?;
        if typed.is_empty() {
            return None;
        }
        let path = dragged(&typed);
        if path.is_file() {
            return Some(path);
        }
        eprintln!("There's no file at {}.", path.display());
    }
}

/// Terminals write a dragged file in their own ways: in quotes, after an &, or with a
/// backslash before each space.
fn dragged(typed: &str) -> PathBuf {
    let t = typed.trim().trim_start_matches("& ").trim();
    let quoted = |q: char| t.strip_prefix(q).and_then(|t| t.strip_suffix(q));
    if let Some(inner) = quoted('"').or_else(|| quoted('\'')) {
        return PathBuf::from(inner);
    }
    if cfg!(windows) {
        return PathBuf::from(t);
    }
    let mut out = String::new();
    let mut letters = t.chars();
    while let Some(c) = letters.next() {
        out.extend(if c == '\\' { letters.next() } else { Some(c) });
    }
    match out.strip_prefix("~/") {
        Some(rest) => etcetera::home_dir().map(|h| h.join(rest)).unwrap_or_else(|_| PathBuf::from(&out)),
        None => PathBuf::from(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragged_files_are_understood() {
        assert_eq!(dragged("& 'C:/My files/a.html'"), PathBuf::from("C:/My files/a.html"));
        assert_eq!(dragged("\"/tmp/Site Health.html\""), PathBuf::from("/tmp/Site Health.html"));
        #[cfg(unix)]
        assert_eq!(dragged("/tmp/Site\\ Health\\ \\(1\\).html "), PathBuf::from("/tmp/Site Health (1).html"));
    }
}
