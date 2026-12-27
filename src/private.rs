//! Files and folders that only the person who made them can read. Audits list a site's plugins and
//! versions, and other people can have accounts on the same computer. On Windows the user's own
//! folders are private already.

use std::io::Write;
use std::path::Path;

/// Makes a folder and any missing ones above it. Folders that exist stay as they are.
pub fn folder(path: &Path) -> Result<(), String> {
    builder(true).create(path).map_err(|e| format!("Couldn't create {}: {e}", path.display()))
}

/// Makes one new folder, and fails when it exists.
pub fn new_folder(path: &Path) -> std::io::Result<()> {
    builder(false).create(path)
}

fn builder(all: bool) -> std::fs::DirBuilder {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(all);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// Tries to save something in a folder, so that a problem shows before the work and not after it.
pub fn check(folder: &Path) -> Result<(), String> {
    let path = folder.join(format!(".everythingwp-{}", std::process::id()));
    write(&path, "")?;
    let _ = std::fs::remove_file(&path);
    Ok(())
}
