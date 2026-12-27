//! What the database holds.

use super::{Group, Out, Status, fix};
use crate::facts::*;
use crate::text::{bytes, count};

pub(super) fn size(f: &FactSet) -> Option<Out> {
    let size = f.get(&DB_BYTES)?;
    Some(Out::new(Status::Info, format!("About {}, the database's own estimate", bytes(size))).from(f, &DB_BYTES))
}

pub fn autoload_is_high(f: &FactSet) -> Option<bool> {
    match (f.get(&AUTOLOAD_STATUS), f.get(&AUTOLOAD_BYTES)) {
        (Some(s), _) => Some(s != Health::Good),
        (None, Some(b)) => Some(b > 800_000),
        _ => None,
    }
}

pub(super) fn autoload(f: &FactSet) -> Option<Out> {
    let high = autoload_is_high(f)?;
    let size = f.get(&AUTOLOAD_BYTES).map(bytes);
    let about = size.as_ref().map(|s| format!("About {s}"));
    let out = if high {
        Out::new(Status::Problem, about.unwrap_or("More than WordPress advises".into())).fix(fix(
            Group::WorthFixing,
            "Cut down the settings loaded on every page",
            format!(
                "{} of settings load each time WordPress builds a page. WordPress warns at 0.8 MB.",
                size.map_or("A large amount".into(), |s| format!("About {s}"))
            ),
            AUTOLOAD_HOW,
            "Two to three hours",
        ))
    } else {
        Out::new(Status::Good, about.unwrap_or("Within WordPress's limit".into()))
    };
    let out = out.note("Site Health calls these autoloaded options, and rounds the size.");
    Some(if f.source(&AUTOLOAD_STATUS).is_some() {
        out.from(f, &AUTOLOAD_STATUS)
    } else {
        out.from(f, &AUTOLOAD_BYTES)
    })
}

pub const AUTOLOAD_HOW: &str = "Site Health reports these settings as autoloaded options. Back up first, find the largest entries and check which plugin owns each one before changing it.";

pub(super) fn object_cache(f: &FactSet) -> Option<Out> {
    if let Some(on) = f.get(&OBJECT_CACHE) {
        return Some(
            Out::new(if on { Status::Good } else { Status::Info }, if on { "In use" } else { "Not in use" })
                .from(f, &OBJECT_CACHE),
        );
    }
    let out = match f.get(&OBJECT_CACHE_STATUS)? {
        Health::Good => Out::new(Status::Good, "In use, or not needed for a site this size"),
        _ => Out::new(Status::Info, "WordPress suggests one"),
    };
    Some(
        out.note("WordPress suggests one once a site has about 1,000 posts or comments, so this is only a weak clue.")
            .from(f, &OBJECT_CACHE_STATUS),
    )
}

pub(super) fn leftovers(f: &FactSet) -> Option<Out> {
    let revisions = f.get(&REVISIONS)?;
    let expired = f.get(&EXPIRED).unwrap_or(0);
    Some(
        Out::new(
            Status::Info,
            format!(
                "{} and {} of temporary data",
                count(revisions as usize, "old revision", "old revisions"),
                count(expired as usize, "expired entry", "expired entries")
            ),
        )
        .from(f, &REVISIONS),
    )
}
