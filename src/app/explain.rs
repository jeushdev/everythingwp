//! Short instructions for each kind of access.

use super::{Exit, Outcome, print_out};

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Topic {
    /// Saving the two Site Health pages from the WordPress dashboard
    SiteHealth,
    /// Using a WordPress application password
    Login,
    /// Getting a free Google key for the speed test
    GoogleKey,
    /// Running the server script, by hand or over SSH
    Server,
    /// Writing checks of your own in a text file
    CustomChecks,
    /// What each exit code means
    ExitCodes,
}

macro_rules! site_health_steps {
    () => {
        "\
1. Sign in to WordPress and open Tools, then Site Health.
2. Wait until the tests finish and the results stop changing. Then save the page
   (Ctrl+S, or Cmd+S on a Mac) and choose “Webpage, Complete”.
3. Open the Info tab. Wait until the folder and database sizes stop saying “Loading…”.
4. Press “Copy site info to clipboard”. Paste it into a plain text file, for example
   with Notepad, and save it."
    };
}

pub const SITE_HEALTH_STEPS: &str = site_health_steps!();

pub const SITE_HEALTH: &str = concat!(
    "\
Site Health is a page in every WordPress dashboard. everythingwp reads two things from it.

",
    site_health_steps!(),
    "
5. Run the audit with both files:

   everythingwp audit example.com --status \"Site Health.html\" --info info.txt

Delete both files afterwards. The saved page holds temporary security codes, and the
Info text describes the site in detail. everythingwp reads only the results it needs."
);

pub const LOGIN: &str = "\
An application password is a separate password that WordPress makes for one program. It
saves copying the Site Health pages, but shows less: no memory limit, and few of
WordPress's own warnings. Security plugins such as Wordfence can switch it off.

Run this yourself, because it asks for the password:

   everythingwp login example.com

It opens WordPress's own approval page, reads the facts, deletes the password from the
website and forgets it. Only the facts are saved. The site must use HTTPS.

Add --save to keep the password in this computer's password store for later audits. It can
do everything its user can do, so save it only on a computer you trust.";

pub const GOOGLE_KEY: &str = "\
Google's speed test needs a key. It's free.

1. Open https://console.cloud.google.com/apis/credentials and sign in. Make a project if
   Google asks for one.
2. In the API library, switch on “PageSpeed Insights API” and “Chrome UX Report API”.
3. Go back to Credentials and choose Create credentials, API key.
4. Edit the key. Under API restrictions choose “Restrict key” and tick only those two.
5. Save it here by running: everythingwp key set

With a key, Google receives the address of each page you audit.";

pub const EXIT_CODES: &str = "\
0  The audit worked. The site can still have problems.
1  Something went wrong on this computer, such as a file that can't be saved.
2  The command was typed wrongly.
3  Something is missing that a person has to give. The message says what.
4  The website or its firewall turned the test away.
5  The page didn't load.";

pub const SERVER: &str = "\
The server script adds the server's load and memory, free disk space, repeated PHP errors,
and old data in the database. You need a way to run commands on the hosting. If you don't have
one, skip this. The other kinds of access answer most checks.

If you use SSH, use the name you type after ssh:

   everythingwp audit example.com --ssh myclient

If you use a terminal inside the hosting panel, such as cPanel's:

1. Save the script on your computer: everythingwp server-script --to everythingwp-server.sh
2. Read it if you like. It's plain text. Then upload it with the panel's file manager.
3. In the panel's terminal, run: sh everythingwp-server.sh > server.txt
4. Download server.txt. Then delete both files from the server.
5. Run: everythingwp audit example.com --server server.txt

The script only reads. It never loads WordPress's plugins or theme, and it prints counts and
sizes, never passwords or log text. If the server holds several WordPress sites, it lists
their folders. Name the right one with --ssh-folder FOLDER, or after the script's name.";

pub const CUSTOM_CHECKS: &str = "\
You can add checks of your own in a text file. A check names one fact, a limit, and the
words for your report. It can't run code, open files or change the site.

[[check]]
id = \"plugin-count\"                 # small letters, numbers and hyphens
name = \"Number of plugins\"          # shown in the report
fact = \"wordpress.plugins_active\"   # one name from the list below
problem_when = \"over\"               # over, under, is, is_not or older_than
limit = 30
title = \"Review the plugin list\"    # the advice when it's a problem
why = \"The site runs {value}.\"      # {value} becomes what was found
how = \"Remove what nobody uses.\"

You can also add: unit = \"plugins\", effort = \"One hour\", limit_from = \"our agency's rule\",
and group = \"worth_fixing\", \"security\" or \"upkeep\".

Use the file with: everythingwp audit example.com --checks my-checks.toml

Facts you can use:";

fn custom_checks() -> String {
    let mut out = CUSTOM_CHECKS.to_string();
    for (id, kind, about) in crate::custom::usable_facts() {
        out.push_str(&format!("\n  {id:<32} {about} ({kind})"));
    }
    out
}

pub fn run(topic: Topic) -> Outcome {
    print_out(match topic {
        Topic::SiteHealth => SITE_HEALTH,
        Topic::Login => LOGIN,
        Topic::GoogleKey => GOOGLE_KEY,
        Topic::Server => SERVER,
        Topic::CustomChecks => {
            return Ok({
                print_out(&custom_checks());
                Exit::Worked
            });
        }
        Topic::ExitCodes => EXIT_CODES,
    });
    Ok(Exit::Worked)
}
