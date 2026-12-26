use clap::{Parser, Subcommand};
use everythingwp::app;
use std::process::ExitCode;

/// Finds out why a WordPress site is slow and writes a report you can hand to a client.
///
/// Run it with nothing after it to be asked a few questions. Nothing on the site is changed.
/// everythingwp isn't affiliated with WordPress.
#[derive(Parser)]
#[command(version, max_term_width = 100)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Audit a website, or up to five of its pages
    Audit(Box<app::audit::Args>),
    /// Collect facts with a WordPress application password. Run this yourself
    Login(app::login::Args),
    /// Save or delete a Google key for the speed test. Run this yourself
    Key {
        #[command(subcommand)]
        command: app::login::KeyCommand,
    },
    /// Compare two audits of the same site, before and after
    Compare(app::saved::CompareArgs),
    /// List saved audits
    Audits(app::saved::ListArgs),
    /// Make a saved audit's reports again, for example after changing your brand
    Report(app::saved::ReportArgs),
    /// Put your name, logo and colour on reports
    Brand(app::brand::Args),
    /// Teach an AI agent to use everythingwp
    Skill(app::skill::Args),
    /// Print the script that collects facts on the hosting server
    ServerScript(app::server::Args),
    /// Show how to get each kind of access
    Explain {
        /// What to explain
        topic: app::explain::Topic,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = match &cli.command {
        Some(Command::Audit(a)) => a.json,
        Some(Command::Compare(a)) => a.json,
        _ => false,
    };
    let outcome = match cli.command {
        Some(Command::Audit(a)) => app::audit::run(*a),
        Some(Command::Login(a)) => app::login::run(a),
        Some(Command::Key { command }) => app::login::run_key(command),
        Some(Command::Compare(a)) => app::saved::run_compare(a),
        Some(Command::Audits(a)) => app::saved::run_list(a),
        Some(Command::Report(a)) => app::saved::run_report(a),
        Some(Command::Brand(a)) => app::brand::run(a),
        Some(Command::Skill(a)) => app::skill::run(a),
        Some(Command::ServerScript(a)) => app::server::run(a),
        Some(Command::Explain { topic }) => app::explain::run(topic),
        None => app::guided::run(),
    };
    let exit = outcome.unwrap_or_else(|stop| {
        stop.show(json);
        stop.exit
    });
    ExitCode::from(exit as u8)
}
