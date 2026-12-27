//! PHP and the server behind the site.

use super::{Group, MB, Out, Status, fix};
use crate::facts::*;
use crate::text::{bytes, capital, count, version_parts};
use jiff::civil::Date;

/// The last day each PHP branch gets security fixes, from php.net on 25 December 2026.
const PHP_ENDS: &[(u32, u32, i16)] =
    &[(8, 1, 2025), (8, 2, 2026), (8, 3, 2027), (8, 4, 2028), (8, 5, 2029), (8, 6, 2030)];

/// Whether a PHP version still gets security fixes. None when we can't read the version.
pub fn php_supported(version: &str, today: Date) -> Option<bool> {
    let v = version_parts(version);
    let (major, minor) = (*v.first()?, *v.get(1)?);
    if (major, minor) < (8, 1) {
        return Some(false);
    }
    let end = PHP_ENDS.iter().find(|p| (p.0, p.1) == (major, minor)).map(|p| Date::constant(p.2, 12, 31));
    Some(end.is_none_or(|e| today <= e))
}

pub(super) fn php(f: &FactSet, today: Date) -> Option<Out> {
    let full = f.get(&PHP_VERSION)?;
    let v = version_parts(&full);
    let supported = php_supported(&full, today)?;
    let short = format!("{}.{}", v[0], v[1]);
    let out = if !supported {
        Out::new(Status::Problem, format!("{short}, no longer supported")).fix(fix(
            Group::Upkeep,
            "Move to a newer version of PHP",
            format!("The site runs on PHP {short}, which no longer gets security fixes. WordPress's hosting team recommends 8.4 or newer."),
            "Test the theme and plugins on a staging copy first, then switch the version in the hosting panel.",
            "About an hour, plus testing",
        ))
    } else if (v[0], v[1]) < (8, 4) {
        Out::new(Status::Info, format!("{short}, still supported. 8.4 or newer is recommended"))
    } else {
        Out::new(Status::Good, short)
    };
    Some(out.from(f, &PHP_VERSION))
}

pub(super) fn opcache(f: &FactSet) -> Option<Out> {
    let on = f.get(&OPCACHE)?;
    let out = if on {
        Out::new(Status::Good, "On")
    } else {
        Out::new(Status::Problem, "Off").fix(fix(
            Group::WorthFixing,
            "Turn on the PHP code cache",
            "PHP reads and prepares all its code again for every page. The code cache, called OPcache, avoids that.",
            "Turn on OPcache in the hosting panel's PHP settings, or ask the host to do it.",
            "Under half an hour",
        ))
    };
    Some(out.from(f, &OPCACHE))
}

pub(super) fn load(f: &FactSet) -> Option<Out> {
    let load = f.get(&LOAD_PER_CORE);
    let free = f.get(&MEMORY_FREE_PERCENT);
    let mut parts = vec![];
    if let Some(l) = load {
        parts.push(format!("load {l:.1} per core"));
    }
    if let Some(m) = free {
        parts.push(format!("{m:.0}% of memory free"));
    }
    if parts.is_empty() {
        return None;
    }
    let busy = load.is_some_and(|l| l >= 1.0) || free.is_some_and(|m| m < 10.0);
    let out = Out::new(if busy { Status::Problem } else { Status::Good }, capital(&parts.join(", ")));
    let out = if busy {
        out.fix(fix(
            Group::WorthFixing,
            "Ask the host about the busy server",
            "The server had little processor time or memory to spare when we looked. Other sites on it may be part of the reason.",
            "Send the host these numbers and the time of the audit, and ask what is using the server.",
            "Under an hour, then waiting for the host",
        ))
    } else {
        out
    };
    let key_is_load = load.is_some();
    Some(if key_is_load { out.from(f, &LOAD_PER_CORE) } else { out.from(f, &MEMORY_FREE_PERCENT) })
}

pub(super) fn disk(f: &FactSet) -> Option<Out> {
    let how = |why: &str| {
        fix(
            Group::Upkeep,
            "Free up disk space",
            why,
            "Delete old backups, logs and unused uploads, or ask the host for more space. A full disk can break updates, uploads and the database.",
            "About an hour",
        )
    };
    if let Some(free) = f.get(&DISK_FREE_BYTES) {
        let out =
            Out::new(if free < 100 * MB { Status::Problem } else { Status::Good }, format!("{} free", bytes(free)));
        return Some(
            if free < 100 * MB { out.fix(how(&format!("Only {} is left.", bytes(free)))) } else { out }
                .from(f, &DISK_FREE_BYTES),
        );
    }
    let out = match f.get(&DISK_STATUS)? {
        Health::Good => Out::new(Status::Good, "At least 100 MB free"),
        Health::Recommended => Out::new(Status::Problem, "Below 100 MB free, or WordPress couldn't tell")
            .fix(how("WordPress warns that disk space may be short.")),
        Health::Critical => Out::new(Status::Problem, "Below 20 MB free").fix(how("Less than 20 MB is left.")),
    };
    Some(out.from(f, &DISK_STATUS))
}

pub(super) fn errors(f: &FactSet) -> Option<Out> {
    let total = f.get(&PHP_ERRORS)? as usize;
    let most = f.get(&PHP_ERRORS_REPEATED).unwrap_or(0) as usize;
    let out = if total == 0 {
        Out::new(Status::Good, "None found")
    } else if most > 1 {
        Out::new(
            Status::Problem,
            format!("{}, the most common one {most} times", count(total, "recent line", "recent lines")),
        )
        .fix(fix(
            Group::Upkeep,
            "Look into repeated PHP errors",
            "The same error keeps appearing in the server's PHP log, so part of the site may be broken.",
            "Open the PHP error log in the hosting panel and look for the plugin or theme named in the repeated lines.",
            "One to two hours",
        ))
    } else {
        Out::new(Status::Info, count(total, "recent line, none repeated", "recent lines, none repeated"))
    };
    Some(out.from(f, &PHP_ERRORS))
}
