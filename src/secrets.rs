//! Passwords and keys in the computer's own password store. Nothing is saved unless the
//! person asks for it, and a secret never goes into a file, a report or a message.

use keyring_core::{Entry, Error};
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
use apple_native_keyring_store::keychain::Store;
#[cfg(windows)]
use windows_native_keyring_store::Store;
#[cfg(all(unix, not(target_os = "macos")))]
use zbus_secret_service_keyring_store::Store;

const SERVICE: &str = "everythingwp";
pub const GOOGLE: &str = "google-key";

fn entry(name: &str) -> Result<Entry, String> {
    static OPENED: OnceLock<bool> = OnceLock::new();
    if !*OPENED.get_or_init(|| Store::new().map(|s| keyring_core::set_default_store(s)).is_ok()) {
        return Err(no_store());
    }
    Entry::new(SERVICE, name).map_err(|_| no_store())
}

fn no_store() -> String {
    "This computer's password store can't be used. On Linux it needs a running keyring, such as GNOME Keyring or KWallet.".into()
}

pub fn save(name: &str, secret: &str) -> Result<(), String> {
    entry(name)?.set_password(secret).map_err(|_| no_store())
}

pub fn read(name: &str) -> Option<String> {
    entry(name).ok()?.get_password().ok()
}

/// False when there was nothing to delete.
pub fn delete(name: &str) -> Result<bool, String> {
    match entry(name)?.delete_credential() {
        Ok(()) => Ok(true),
        Err(Error::NoEntry) => Ok(false),
        Err(_) => Err(no_store()),
    }
}

/// The Google key, from the environment or the password store.
pub fn google_key() -> Option<String> {
    std::env::var("EVERYTHINGWP_GOOGLE_KEY")
        .ok()
        .or_else(|| read(GOOGLE))
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// Asks without showing what is typed.
pub fn ask_hidden(question: &str) -> Option<String> {
    eprint!("{question} ");
    let _ = std::io::Write::flush(&mut std::io::stderr());
    rpassword::read_password().ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}
