//! Gives people the server script, to read and to run themselves.

use super::{Exit, Outcome, print_out, write};
use crate::collect::server::SCRIPT;
use std::path::PathBuf;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Save it in a file instead of printing it
    #[arg(long, value_name = "FILE")]
    to: Option<PathBuf>,
}

pub fn run(args: Args) -> Outcome {
    let script = SCRIPT.replace("\r\n", "\n");
    match &args.to {
        Some(path) => {
            write(path, &script)?;
            print_out(&format!(
                "Saved the script in {}. For the steps, run: everythingwp explain server",
                path.display()
            ));
        }
        None => print_out(script.trim_end()),
    }
    Ok(Exit::Worked)
}
