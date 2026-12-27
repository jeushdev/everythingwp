//! Runs the whole program, the way a person does, against small web servers on this computer.

mod answers;
mod commands;
mod hostile;
#[cfg(unix)]
mod login;
mod site;
#[cfg(unix)]
mod terminal;
