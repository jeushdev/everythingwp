//! The few security results that Site Health already gives.

use super::{Area, CheckResult, Group, Status, fix};
use crate::facts::*;

/// These are extra to the 25 checks.
pub(super) fn results(f: &FactSet) -> Vec<CheckResult> {
    let results = f.get(&SECURITY).unwrap_or_default();
    let known: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "https_status",
            "Secure connection (HTTPS)",
            "On",
            "Not fully on",
            "Turn on HTTPS everywhere",
            "WordPress says the site doesn't fully use HTTPS, so what visitors type could be read on the way.",
            "Get a certificate from the host, usually free, then change the site address to https in Settings, General.",
        ),
        (
            "insecure_registration",
            "Open sign-ups",
            "New users get no special rights",
            "Anyone can sign up with editor or administrator rights",
            "Stop strangers signing up with special rights",
            "Anyone can create an account and gets rights to change the site.",
            "In Settings, General, set the default role to Subscriber or switch off membership. Then check the Users page for accounts you don't know.",
        ),
        (
            "background_updates",
            "Automatic security updates",
            "Working",
            "WordPress found something in the way",
            "Let WordPress install security updates",
            "WordPress says something stops its automatic security updates.",
            "Open Site Health and read the background updates result. It names what is in the way.",
        ),
    ];
    let mut out = vec![];
    for (test, name, good, bad, title, why, how) in known {
        let Some(r) = results.iter().find(|r| r.test == *test) else { continue };
        let fine = r.status == Health::Good;
        out.push(CheckResult {
            id: format!("security-{}", test.replace('_', "-")),
            area: Area::Security,
            name: (*name).into(),
            page: None,
            status: if fine { Status::Good } else { Status::Problem },
            value: (*if fine { good } else { bad }).into(),
            source: f.source(&SECURITY),
            limit: Some("Site Health's own result".into()),
            note: None,
            unlock: vec![],
            fix: (!fine).then(|| {
                fix(
                    if *test == "background_updates" { Group::Upkeep } else { Group::Security },
                    title,
                    *why,
                    how,
                    "Under an hour",
                )
            }),
        });
    }
    out
}
