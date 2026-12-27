//! Reports read results. They don't work anything out themselves.

pub mod compare;
pub mod html;
pub mod json;
pub mod text;

use crate::audit::Audit;
use crate::cause::Kind;
use crate::checks::{Access, Area, CheckResult, Status};
use std::collections::BTreeMap;

/// Checks that didn't run, grouped by what would unlock them. Checks that couldn't run for
/// another reason, such as a blocked visit, are grouped under that reason.
pub struct NotChecked<'a> {
    pub why: String,
    pub unlock: Vec<Access>,
    pub checks: Vec<&'a CheckResult>,
}

pub fn not_checked(a: &Audit) -> Vec<NotChecked<'_>> {
    let mut groups: BTreeMap<(Vec<Access>, String), Vec<&CheckResult>> = BTreeMap::new();
    let wordpress = a.facts.wordpress();
    for r in a.results.iter().filter(|r| r.status == Status::NotChecked) {
        // A check that ran on one page and not another still belongs here.
        let group = if !wordpress && r.page.is_none() {
            (vec![], "This looks inside WordPress, and we saw no sign of WordPress here.".to_string())
        } else {
            (r.unlock.clone(), r.value.clone())
        };
        let group = groups.entry(group).or_default();
        if !group.iter().any(|x| x.id == r.id && x.page == r.page) {
            group.push(r);
        }
    }
    groups.into_iter().map(|((unlock, why), checks)| NotChecked { why, unlock, checks }).collect()
}

/// The next useful kind of access, and how many more checks it would answer.
pub fn unlocks(a: &Audit) -> Vec<(Access, usize)> {
    let mut out: Vec<(Access, usize)> = [Access::Dashboard, Access::Login, Access::GoogleKey, Access::Server]
        .into_iter()
        .map(|access| {
            let mut ids: Vec<&str> =
                a.results.iter().filter(|r| r.unlock.contains(&access)).map(|r| r.id.as_str()).collect();
            ids.sort_unstable();
            ids.dedup();
            (access, ids.len())
        })
        .filter(|(_, n)| *n > 0)
        .collect();
    // There's no dashboard to open on a site that isn't WordPress, and the server script looks for one.
    if !a.facts.wordpress() {
        out.retain(|(a, _)| *a == Access::GoogleKey);
    }
    out.sort_by_key(|(access, n)| (std::cmp::Reverse(*n), *access));
    // The login gives a part of what the dashboard gives, so don't offer both.
    if out.iter().any(|(a, _)| *a == Access::Dashboard) {
        out.retain(|(a, _)| *a != Access::Login);
    }
    // The dashboard needs no hosting access, so offer it before the server.
    out.sort_by_key(|(access, _)| *access);
    out
}

/// Nothing is urgent on a site without a clear speed problem.
pub fn fixes_title(kind: Kind) -> &'static str {
    if matches!(kind, Kind::NoSpeedProblem | Kind::LargeFiles) { "Worth improving" } else { "Fix these first" }
}

pub fn status_word(s: Status) -> &'static str {
    match s {
        Status::Problem => "Needs attention",
        Status::Info => "Information",
        Status::Good => "Fine",
        Status::NotChecked => "Not checked",
    }
}

/// How much of the site was looked at, said near the top of a report.
pub fn short_tally(a: &Audit) -> String {
    let t = a.tally;
    let missed = t.total.saturating_sub(t.ran);
    match missed {
        0 => format!("All {} checks ran.", t.total),
        n => {
            if !a.facts.wordpress() {
                return format!(
                    "This is based on {} of our {} checks. Most of the other {n} look inside WordPress, which we saw no sign of here.",
                    t.ran, t.total
                );
            }
            let google = a.results.iter().any(|r| r.unlock.contains(&Access::GoogleKey));
            let need = if google { "more access to the site or a free Google key" } else { "more access to the site" };
            format!(
                "This is based on {} of our {} checks. The other {n} need {need}, and are listed under “What we didn’t check”.",
                t.ran, t.total
            )
        }
    }
}

pub fn tally_sentence(a: &Audit) -> String {
    let t = a.tally;
    let is = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    // Security, design and people's own checks aren't among the 25, so say when they found more.
    let more = a
        .results
        .iter()
        .filter(|r| matches!(r.area, Area::Security | Area::Design | Area::Custom) && r.status == Status::Problem)
        .count();
    let more = match more {
        0 => String::new(),
        n => format!(
            " Outside those {}, {}.",
            t.total,
            is(n, "more result needs attention", "more results need attention")
        ),
    };
    format!(
        "{} of {} checks ran. {}, {} and {}.{more}",
        t.ran,
        t.total,
        is(t.problems, "needs attention", "need attention"),
        is(t.good, "is fine", "are fine"),
        is(t.info, "is for information", "are for information")
    )
}
