//! WordPress itself, its plugins and themes, and its settings.

use super::{Fix, Group, MB, Out, Status, fix};
use crate::facts::*;
use crate::text::{capital, count, number_word};

pub(super) fn version(f: &FactSet) -> Option<Out> {
    let v = f.get(&WP_VERSION)?;
    let out = match f.get(&WP_LATEST) {
        Some(true) => Out::new(Status::Good, format!("{v}, the latest")),
        Some(false) => Out::new(Status::Problem, format!("{v}, an update is waiting")).fix(fix(
            Group::Upkeep,
            "Update WordPress",
            format!("The site runs WordPress {v} and a newer version is out. Updates fix security holes."),
            "Back up first, then update from the dashboard and check the main pages.",
            "Under an hour",
        )),
        None => Out::new(Status::Info, format!("{v}. This access doesn't say whether it's the latest")),
    };
    Some(out.from(f, &WP_VERSION))
}

pub(super) fn plugins(f: &FactSet) -> Option<Out> {
    let status = f.get(&PLUGINS_STATUS);
    let (active, inactive) = (f.get(&PLUGINS_ACTIVE), f.get(&PLUGINS_INACTIVE));
    let old = f.get(&PLUGINS_OUTDATED);
    let Some(active) = active else {
        // Only the Status page was saved: it gives a result without numbers.
        return Some(
            match status? {
                Health::Good => Out::new(Status::Good, "Up to date, none unused"),
                Health::Recommended => {
                    Out::new(Status::Problem, "Unused plugins are installed").fix(unused_plugins(None))
                }
                Health::Critical => Out::new(Status::Problem, "Updates are waiting").fix(old_plugins(None, 0)),
            }
            .from(f, &PLUGINS_STATUS),
        );
    };
    let inactive = inactive.unwrap_or(0);
    let multisite = f.get(&MULTISITE) == Some(true);
    let mut parts = vec![format!("{active} active")];
    if let Some(n) = old.filter(|n| *n > 0) {
        parts.push(format!("{n} with updates waiting"));
    }
    if inactive > 0 {
        parts.push(format!("{inactive} inactive"));
    }
    let value = parts.join(", ");
    let out = if let Some(n) = old.filter(|n| *n > 0) {
        Out::new(Status::Problem, value).fix(old_plugins(Some(n), inactive))
    } else if status == Some(Health::Critical) {
        Out::new(Status::Problem, format!("{value}. WordPress says updates are waiting"))
            .fix(old_plugins(None, inactive))
    } else if inactive > 0 && !multisite {
        Out::new(Status::Problem, value).fix(unused_plugins(Some(inactive)))
    } else if old.is_none() && status.is_none() {
        Out::new(Status::Info, format!("{value}. This access doesn't say whether they're up to date"))
    } else {
        Out::new(Status::Good, value)
    };
    Some(out.from(f, &PLUGINS_ACTIVE))
}

fn old_plugins(n: Option<u64>, inactive: u64) -> Fix {
    let plural = |n: u64| if n == 1 { "plugin" } else { "plugins" };
    let mut title =
        n.map_or("Update the plugins".into(), |n| format!("Update {} {}", number_word(n as usize), plural(n)));
    let mut why = match n {
        Some(1) => "One plugin has an update waiting.".into(),
        Some(n) => format!("{} plugins have updates waiting.", capital(&number_word(n as usize))),
        None => "WordPress says plugins have updates waiting.".to_string(),
    };
    why.push_str(" Updates often fix security holes.");
    if inactive > 0 {
        title.push_str(&format!(" and remove {}", number_word(inactive as usize)));
        why.push_str(&format!(
            " {} switched off but still installed.",
            if inactive == 1 { "One is".into() } else { format!("{} are", capital(&number_word(inactive as usize))) }
        ));
    }
    fix(
        Group::Upkeep,
        &title,
        why,
        "Back up first. Update one plugin at a time and check the site after each one.",
        "Under an hour",
    )
}

fn unused_plugins(n: Option<u64>) -> Fix {
    let title = match n {
        Some(1) => "Remove one unused plugin".to_string(),
        Some(n) => format!("Remove {} unused plugins", number_word(n as usize)),
        None => "Remove unused plugins".into(),
    };
    fix(
        Group::Upkeep,
        &title,
        "Plugins that are switched off don't slow the site down, but their files can still be attacked.",
        "Check that nobody needs them, back up, then delete them from the Plugins page.",
        "Under half an hour",
    )
}

pub(super) fn themes(f: &FactSet) -> Option<Out> {
    let status = f.get(&THEMES_STATUS);
    let old = f.get(&THEMES_OUTDATED).filter(|n| *n > 0);
    let inactive = f.get(&THEMES_INACTIVE);
    if status.is_none() && inactive.is_none() {
        return None;
    }
    let update = || {
        fix(
            Group::Upkeep,
            "Update the theme",
            "A theme has an update waiting. Updates fix faults and security holes.",
            "Back up first. If someone changed the theme's own files, ask them before updating, because the changes would be lost.",
            "Under an hour",
        )
    };
    let multisite = f.get(&MULTISITE) == Some(true);
    let out = match (old, inactive) {
        (Some(n), _) => Out::new(Status::Problem, format!("{} waiting", count(n as usize, "update", "updates"))).fix(update()),
        _ if status == Some(Health::Critical) => Out::new(Status::Problem, "An update is waiting").fix(update()),
        (None, Some(n)) if n > 1 && !multisite => Out::new(Status::Problem, format!("{n} unused copies")).fix(fix(
            Group::Upkeep,
            "Remove unused themes",
            format!("{} themes are installed but not used. Their files can still be attacked.", capital(&number_word(n as usize))),
            "Keep the active theme, its parent if it has one, and one default WordPress theme as a spare. Delete the rest.",
            "Under half an hour",
        )),
        _ if f.get(&THEMES_OUTDATED).is_none() && status.is_none() => {
            Out::new(Status::Info, "This access doesn't say whether it's up to date")
        }
        _ => Out::new(Status::Good, "Up to date"),
    };
    Some(if inactive.is_some() { out.from(f, &THEMES_INACTIVE) } else { out.from(f, &THEMES_STATUS) })
}

/// Shops and page builders, which need more memory. Matched on names, for this decision only.
fn heavy_site(f: &FactSet) -> bool {
    const HEAVY: [&str; 9] = [
        "woocommerce",
        "elementor",
        "divi",
        "wpbakery",
        "beaver builder",
        "bricks",
        "oxygen",
        "avada",
        "easy digital downloads",
    ];
    let names = [f.get(&PLUGINS), f.get(&THEMES)].into_iter().flatten().flatten().filter(|e| e.active);
    names.into_iter().any(|e| {
        let n = e.name.to_ascii_lowercase();
        HEAVY.iter().any(|h| n.contains(h))
    })
}

pub(super) fn memory(f: &FactSet) -> Option<Out> {
    let limit = f.get(&MEMORY_LIMIT)?;
    let heavy = heavy_site(f);
    let need = if heavy { 512 } else { 256 };
    let out = if limit == 0 {
        Out::new(Status::Good, "No limit")
    } else if limit >= need * MB {
        Out::new(Status::Good, format!("{} MB", limit / MB))
    } else {
        Out::new(Status::Problem, format!("{} MB, {need} MB is advised", limit / MB)).fix(fix(
            Group::Upkeep,
            "Raise the memory limit",
            format!(
                "PHP may use {} MB for one page. {need} MB is advised for {}, and too little can cause blank pages or failed updates.",
                limit / MB,
                if heavy { "shops and page builders" } else { "WordPress" }
            ),
            "Change memory_limit in the hosting panel's PHP settings, or ask the host.",
            "Under half an hour",
        ))
    };
    Some(out.note("This is PHP's limit, not WordPress's own smaller setting.").from(f, &MEMORY_LIMIT))
}

pub(super) fn debug(f: &FactSet) -> Option<Out> {
    let status = f.get(&DEBUG_STATUS);
    let on = f.get(&DEBUG);
    let is_on = on.unwrap_or(status.is_some_and(|s| s != Health::Good));
    if on.is_none() && status.is_none() {
        return None;
    }
    let shown = status == Some(Health::Critical) || (is_on && f.get(&DEBUG_DISPLAY) == Some(true));
    let out = if !is_on {
        Out::new(Status::Good, "Off")
    } else {
        Out::new(Status::Problem, if shown { "On, and errors may be shown to visitors" } else { "On" }).fix(fix(
            if shown { Group::Security } else { Group::Upkeep },
            "Turn off debug mode",
            if shown {
                "Debug mode is on and may show visitors error messages with private details about the site."
            } else {
                "Debug mode is meant for building a site, not for a live one."
            },
            "Set WP_DEBUG to false in wp-config.php, or use the hosting panel's WordPress tools.",
            "A few minutes",
        ))
    };
    Some(if on.is_some() { out.from(f, &DEBUG) } else { out.from(f, &DEBUG_STATUS) })
}

pub(super) fn scheduled(f: &FactSet) -> Option<Out> {
    let late = f.get(&CRON_LATE);
    let status = f.get(&CRON_STATUS);
    let how = fix(
        Group::Upkeep,
        "Get scheduled tasks running on time",
        "Some scheduled tasks are late. They handle jobs such as backups, scheduled posts and update checks.",
        "WordPress only runs these when someone visits. Ask the host to run them with a real cron job every 5 to 15 minutes.",
        "Under an hour",
    );
    let out = match (status, late) {
        (Some(Health::Critical), _) => Out::new(Status::Info, "WordPress couldn't check them"),
        (Some(Health::Recommended), _) => Out::new(Status::Problem, "At least one is late or failed").fix(how),
        (Some(Health::Good), _) => Out::new(Status::Good, "On time"),
        (None, Some(0)) => Out::new(Status::Good, "On time"),
        (None, Some(n)) => {
            Out::new(Status::Problem, format!("{} over an hour late", count(n as usize, "task", "tasks"))).fix(how)
        }
        (None, None) => return None,
    };
    Some(if status.is_some() { out.from(f, &CRON_STATUS) } else { out.from(f, &CRON_LATE) })
}
