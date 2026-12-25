//! The commands people and agents run.

pub mod audit;
pub mod brand;
pub mod explain;
pub mod guided;
pub mod login;
pub mod saved;
pub mod server;
pub mod skill;

use crate::report::json::stopped;
use std::io::{IsTerminal, Write};

/// How a command ended, as an exit code. Agents rely on these, so they never change meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Worked = 0,
    /// Something went wrong on this computer.
    Error = 1,
    /// The command was typed wrongly. The command line library uses 2 as well.
    Usage = 2,
    /// Something is missing that only a person can give.
    Needs = 3,
    /// The website turned the test away.
    Blocked = 4,
    /// The page didn't load.
    PageFailed = 5,
}

#[derive(Debug)]
pub struct Stop {
    pub exit: Exit,
    pub message: String,
    pub next: String,
}

impl Stop {
    pub fn new(exit: Exit, message: impl Into<String>, next: impl Into<String>) -> Self {
        Stop { exit, message: message.into(), next: next.into() }
    }
    fn word(&self) -> &'static str {
        match self.exit {
            Exit::Needs => "needs",
            Exit::Blocked => "blocked",
            Exit::PageFailed => "failed",
            Exit::Usage => "usage",
            _ => "error",
        }
    }
    pub fn show(&self, json: bool) {
        if json {
            print_json(&stopped(self.word(), &self.message, &self.next));
        }
        eprintln!("{}", self.message);
        if !self.next.is_empty() {
            eprintln!("{}", self.next);
        }
    }
}

/// Plain messages mean something went wrong on this computer.
impl From<String> for Stop {
    fn from(message: String) -> Self {
        Stop::new(Exit::Error, message, "")
    }
}

pub type Outcome = Result<Exit, Stop>;

pub fn print_json(v: &serde_json::Value) {
    print_out(&serde_json::to_string_pretty(v).unwrap_or_default());
}

/// Prints a line, ignoring a reader that has gone away, such as `| head`.
pub fn print_out(s: &str) {
    let _ = writeln!(std::io::stdout(), "{s}");
}

/// Questions are only asked when a person is at a terminal.
pub fn can_ask(no_questions: bool) -> bool {
    !no_questions && std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Asks on the terminal. None when the person closes the input.
pub fn ask(question: &str) -> Option<String> {
    eprint!("{question} ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

pub fn yes(question: &str) -> bool {
    loop {
        match ask(&format!("{question} (yes/no)")).as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("y" | "yes") => return true,
            Some("n" | "no") | None => return false,
            _ => eprintln!("Type yes or no."),
        }
    }
}

pub fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())
}

pub fn write(path: &std::path::Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}
