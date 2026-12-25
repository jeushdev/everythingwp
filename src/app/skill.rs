//! The instruction file that teaches AI agents to use this program.

use super::{Exit, Outcome, Stop, print_out, write};
use std::path::PathBuf;

const FILES: [(&str, &str); 3] = [
    ("SKILL.md", include_str!("../../skills/everythingwp/SKILL.md")),
    ("scripts/status.js", include_str!("../../skills/everythingwp/scripts/status.js")),
    ("scripts/info.js", include_str!("../../skills/everythingwp/scripts/info.js")),
];

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Save the skill for Claude Code, in .claude/skills in your home folder
    #[arg(long, conflicts_with = "to")]
    claude: bool,
    /// Save the skill in another agent's skills folder
    #[arg(long, value_name = "FOLDER")]
    to: Option<PathBuf>,
}

pub fn run(args: Args) -> Outcome {
    let skills = if args.claude {
        etcetera::home_dir()
            .map_err(|_| Stop::new(Exit::Error, "Couldn't find your home folder.", "Use --to and name a folder."))?
            .join(".claude")
            .join("skills")
    } else if let Some(to) = args.to {
        to
    } else {
        print_out(FILES[0].1);
        eprintln!("To save it for Claude Code, run: everythingwp skill --claude");
        return Ok(Exit::Worked);
    };
    let dir = skills.join("everythingwp");
    std::fs::create_dir_all(dir.join("scripts")).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    for (name, text) in FILES {
        write(&dir.join(name), text)?;
    }
    print_out(&format!(
        "Saved the skill in {}.\nStart a new chat with your agent, then say: audit example.com with everythingwp",
        dir.display()
    ));
    Ok(Exit::Worked)
}
