//! Short instructions for each kind of access.

use super::{Exit, Outcome, print_out};

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Topic {
    /// Saving the two Site Health pages from the WordPress dashboard
    SiteHealth,
    /// What each exit code means
    ExitCodes,
}

pub const SITE_HEALTH: &str = "\
Site Health is a page in every WordPress dashboard. everythingwp reads two things from it.

1. Sign in to WordPress and open Tools, then Site Health.
2. Wait until the tests finish and the results stop changing. Then save the page
   (Ctrl+S, or Cmd+S on a Mac) and choose “Webpage, Complete”.
3. Open the Info tab. Wait until the folder and database sizes stop saying “Loading…”.
4. Press “Copy site info to clipboard”. Paste it into a plain text file, for example
   with Notepad, and save it.
5. Run the audit with both files:

   everythingwp audit example.com --status \"Site Health.html\" --info info.txt

Delete both files afterwards. The saved page holds temporary security codes, and the
Info text describes the site in detail. everythingwp reads only the results it needs.";

pub const EXIT_CODES: &str = "\
0  The audit worked. The site can still have problems.
1  Something went wrong on this computer, such as a file that can't be saved.
2  The command was typed wrongly.
3  Something is missing that a person has to give. The message says what.
4  The website or its firewall turned the test away.
5  The page didn't load.";

pub fn run(topic: Topic) -> Outcome {
    print_out(match topic {
        Topic::SiteHealth => SITE_HEALTH,
        Topic::ExitCodes => EXIT_CODES,
    });
    Ok(Exit::Worked)
}
