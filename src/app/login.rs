//! Commands a person runs themselves, because they ask for a password or key.

use super::{Exit, Outcome, Stop, ask, audit, can_ask, print_out, runtime, write, yes};
use crate::audit::folder_name;
use crate::collect::wp_login::{self, Login};
use crate::facts::FactSet;
use crate::net::{Client, guard};
use crate::text::read_file;
use crate::{config, secrets};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// The website address
    address: String,
    /// Keep the application password in this computer's password store for later audits
    #[arg(long, conflicts_with = "forget")]
    save: bool,
    /// Delete the saved password for this site from this computer
    #[arg(long)]
    forget: bool,
    /// Save the facts in a file you choose
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    /// Allow the address you typed to be inside a private network
    #[arg(long)]
    allow_private: bool,
}

const REVOKE: &str = "To cancel it, open Users, Profile, Application Passwords in WordPress and revoke “everythingwp”.";

impl Args {
    /// For the guided questions: use the password once, then delete it.
    pub fn once(address: &str, allow_private: bool) -> Args {
        Args { address: address.into(), save: false, forget: false, out: None, allow_private }
    }
}

/// Facts collected earlier, for an audit to use. It never holds a password.
#[derive(Serialize, Deserialize)]
pub struct Collected {
    pub format: u32,
    pub site: String,
    pub made: Timestamp,
    pub facts: FactSet,
}

impl Collected {
    pub fn load(path: &Path) -> Result<Collected, String> {
        let raw = read_file(path, 20 << 20)?;
        serde_json::from_slice::<Collected>(&raw)
            .ok()
            .filter(|c| c.format == 1)
            .ok_or_else(|| format!("{} isn't a facts file made by everythingwp.", path.display()))
    }
}

pub fn run(args: Args) -> Outcome {
    let (url, _) = guard::parse_typed(&args.address).map_err(|m| Stop::new(Exit::Usage, m, ""))?;
    let site = audit::site_name(&url);
    let slot = format!("site:{site}");
    if args.forget {
        let gone = secrets::delete(&slot)?;
        print_out(if gone {
            "Deleted the saved password from this computer. To cancel it on the website too, open Users, Profile, Application Passwords in WordPress."
        } else {
            "There was no saved password for this site."
        });
        return Ok(Exit::Worked);
    }
    let shown = collect(&args)?;
    print_out(&format!(
        "Saved the facts, without the password, in {}\n\nNow run: everythingwp audit {site} --facts \"{}\"{}",
        shown.display(),
        shown.display(),
        if args.allow_private { " --allow-private" } else { "" }
    ));
    Ok(Exit::Worked)
}

/// Signs in once, saves the facts and says where they are.
pub fn collect(args: &Args) -> Result<PathBuf, Stop> {
    let (url, _) = guard::parse_typed(&args.address).map_err(|m| Stop::new(Exit::Usage, m, ""))?;
    let site = audit::site_name(&url);
    let slot = format!("site:{site}");
    let saved = secrets::read(&slot).and_then(|s| {
        let (user, password) = s.split_once('\n')?;
        Some(Login { user: user.into(), password: password.into() })
    });
    if saved.is_none() && !can_ask(false) {
        return Err(Stop::new(
            Exit::Needs,
            "This command asks for a password, so a person has to run it in their own terminal.",
            format!("Ask them to run: everythingwp login {site}"),
        ));
    }
    let mut named = guard::Named::default();
    if args.allow_private {
        named.add(&url);
    }
    let client = Client::new(named)?;
    let rt = runtime()?;
    let needs = |m: String| Stop::new(Exit::Needs, m, "");
    eprintln!("Looking for WordPress at {site}…");
    let door = rt.block_on(wp_login::find(&client, url)).map_err(needs)?;

    let was_saved = saved.is_some();
    let login = match saved {
        Some(l) => l,
        None => {
            eprintln!("\nYour browser will open a WordPress page named “Authorize Application”.");
            eprintln!("Sign in as an administrator, approve everythingwp, and copy the password it shows.");
            eprintln!("If the page doesn't open, use this address:\n{}\n", door.approve);
            let _ = opener::open_browser(door.approve.as_str());
            let user = ask("Your WordPress username:")
                .filter(|u| !u.is_empty())
                .ok_or_else(|| needs("No username was given.".into()))?;
            let password = secrets::ask_hidden("The application password (nothing shows while you paste):")
                .ok_or_else(|| needs("No password was given.".into()))?;
            Login { user, password }
        }
    };
    eprintln!("Collecting facts…");
    let facts = match rt.block_on(wp_login::collect(&client, &door, &login)) {
        Ok(f) => f,
        Err(m) => {
            let next = if was_saved {
                format!("To remove the saved password, run: everythingwp login {site} --forget")
            } else {
                format!("If you made an application password for this, it may still work. {REVOKE}")
            };
            return Err(Stop::new(Exit::Needs, m, next));
        }
    };

    let mut keep = was_saved;
    if args.save && !was_saved {
        eprintln!("\nAn application password can do everything its user can do on the website.");
        eprintln!("Once it's saved, programs and AI agents that run as you on this computer may be able to read it.");
        if yes("Save it anyway?") {
            match secrets::save(&slot, &format!("{}\n{}", login.user, login.password)) {
                Ok(()) => keep = true,
                Err(m) => eprintln!("{m} The password wasn't saved."),
            }
        }
    }
    if keep {
        eprintln!(
            "The password stays in this computer's password store. To remove it, run: everythingwp login {site} --forget"
        );
    } else if rt.block_on(wp_login::forget(&client, &door, &login)) {
        eprintln!("The application password was deleted from the website and forgotten here.");
    } else {
        eprintln!("The password was forgotten here, but it couldn't be deleted from the website. {REVOKE}");
    }

    if facts.facts.is_empty() {
        return Err(needs(
            "This WordPress user can't see anything the audit needs, so nothing was saved. Use an administrator's username and application password.".into(),
        ));
    }

    let path = match &args.out {
        Some(p) => p.clone(),
        None => {
            let dir = config::audits_dir()?.join(folder_name(&site));
            std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
            dir.join("facts.json")
        }
    };
    let collected = Collected { format: 1, site: site.clone(), made: Timestamp::now(), facts };
    write(&path, &serde_json::to_string_pretty(&collected).map_err(|e| e.to_string())?)?;
    Ok(std::path::absolute(&path).unwrap_or(path))
}

#[derive(Debug, clap::Subcommand)]
pub enum KeyCommand {
    /// Save a Google key in this computer's password store
    Set,
    /// Delete the saved Google key
    Forget,
    /// Say whether a key is saved, without showing it
    Status,
}

pub fn run_key(command: KeyCommand) -> Outcome {
    match command {
        KeyCommand::Set => {
            if !can_ask(false) {
                return Err(Stop::new(
                    Exit::Needs,
                    "This command asks for a key, so a person has to run it in their own terminal.",
                    "Ask them to run: everythingwp key set",
                ));
            }
            eprintln!("{}\n", super::explain::GOOGLE_KEY);
            eprintln!(
                "Programs that run as you on this computer, including AI agents, may be able to read a saved key."
            );
            eprintln!("That's why limiting it to the two services matters.\n");
            let key = secrets::ask_hidden("Paste the key (nothing shows while you paste):")
                .ok_or_else(|| Stop::new(Exit::Needs, "No key was given.", ""))?;
            if key.len() < 20 || !key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
                return Err(Stop::new(Exit::Usage, "That doesn't look like a Google key, so it wasn't saved.", ""));
            }
            secrets::save(secrets::GOOGLE, &key)?;
            print_out("Saved. Audits now include Google's speed test. To leave it out once, add --no-google.");
        }
        KeyCommand::Forget => {
            let gone = secrets::delete(secrets::GOOGLE)?;
            print_out(if gone { "Deleted the key from this computer." } else { "No key was saved." });
        }
        KeyCommand::Status => print_out(if secrets::google_key().is_some() {
            "A Google key is ready to use."
        } else {
            "No Google key is saved."
        }),
    }
    Ok(Exit::Worked)
}
