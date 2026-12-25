//! Before and after. Speed varies between runs, so small differences are never called a change.

use crate::audit::Audit;
use crate::checks::{CheckResult, Status};
use crate::facts::*;
use crate::text::{count, seconds_long};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Better,
    Worse,
    Same,
    /// Checked in only one of the two audits.
    NewlyChecked,
    NoLongerChecked,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Change::Better => "Better",
            Change::Worse => "Worse",
            Change::Same => "No clear change",
            Change::NewlyChecked => "Checked for the first time",
            Change::NoLongerChecked => "Not checked this time",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub check: String,
    pub name: String,
    pub page: Option<String>,
    pub change: Change,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Speed {
    pub page: String,
    pub what: &'static str,
    pub change: Change,
    pub before_ms: f64,
    pub after_ms: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub site: String,
    pub before: String,
    pub after: String,
    pub headline: String,
    pub cause_before: String,
    pub cause_after: String,
    pub speed: Vec<Speed>,
    pub lines: Vec<Line>,
    pub notes: Vec<String>,
}

impl Comparison {
    pub fn all(&self, c: Change) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(move |l| l.change == c)
    }
    pub fn number(&self, c: Change) -> usize {
        self.all(c).count() + self.speed.iter().filter(|s| s.change == c).count()
    }
}

fn bare(site: &str) -> &str {
    site.trim_start_matches("www.")
}

fn key(url: &str) -> String {
    let u = url.trim_start_matches("https://").trim_start_matches("http://");
    bare(u).trim_end_matches('/').to_string()
}

pub fn compare(a: &Audit, b: &Audit) -> Result<Comparison, String> {
    let (a, b) = if a.made.timestamp() <= b.made.timestamp() { (a, b) } else { (b, a) };
    if bare(&a.site) != bare(&b.site) {
        return Err(format!(
            "These audits are of different websites, {} and {}, so they can't be compared.",
            a.site, b.site
        ));
    }
    let pairs: Vec<(usize, usize)> = a
        .facts
        .pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| Some((i, b.facts.pages.iter().position(|q| key(&q.url) == key(&p.url))?)))
        .collect();
    if pairs.is_empty() {
        return Err(
            "These audits tested different pages, so they can't be compared. Audit the same address both times.".into(),
        );
    }
    let many = pairs.len() > 1;
    let mut notes = vec![];
    if pairs.len() < a.facts.pages.len() || pairs.len() < b.facts.pages.len() {
        notes.push("Only pages tested both times are compared.".to_string());
    }
    if a.from != b.from {
        notes.push(format!(
            "The audits were made from different places ({} and {}), which can change the times.",
            a.from, b.from
        ));
    }
    if a.proxied != b.proxied {
        notes.push("One audit went through a proxy and the other didn't, which can change the times.".into());
    }
    if a.version != b.version {
        notes.push("The audits were made with different versions of everythingwp, so a check may have changed.".into());
    }

    let mut speed = vec![];
    let mut lines = vec![];
    for (i, j) in &pairs {
        let (p, q) = (&a.facts.pages[*i], &b.facts.pages[*j]);
        let page = b.page_label(*j);
        for (what, k, own) in [("Normal visit", &TIMING, false), ("Visit that skips any cache", &TIMING_UNCACHED, true)]
        {
            if let (Some(x), Some(y)) = (p.facts.get(k), q.facts.get(k)) {
                speed.push(timing(&x, &y, own, page.clone(), what));
            }
        }
        for r in a.results.iter().filter(|r| r.page == Some(*i)) {
            let after = b.results.iter().find(|s| s.id == r.id && s.page == Some(*j));
            lines.extend(line(r, after, &p.facts, &q.facts, many.then(|| page.clone())));
        }
        fold_page_size(&mut lines, many.then_some(page.as_str()));
    }
    for r in a.results.iter().filter(|r| r.page.is_none()) {
        let after = b.results.iter().find(|s| s.id == r.id && s.page.is_none());
        lines.extend(line(r, after, &a.facts.site, &b.facts.site, None));
    }
    // Checks that only the later audit has, such as security results or a new custom check.
    for r in b.results.iter().filter(|r| r.status != Status::NotChecked) {
        let known = |s: &&CheckResult| s.id == r.id && s.page.is_none() == r.page.is_none();
        let compared = r.page.is_none_or(|j| pairs.iter().any(|p| p.1 == j));
        if compared && !a.results.iter().any(|s| known(&s)) {
            lines.push(Line {
                check: r.id.clone(),
                name: r.name.clone(),
                page: r.page.filter(|_| many).map(|j| b.page_label(j)),
                change: Change::NewlyChecked,
                before: "Not checked".into(),
                after: r.value.clone(),
            });
        }
    }

    let mut c = Comparison {
        site: b.site.clone(),
        before: format!("{} at {}", a.date(), a.time()),
        after: format!("{} at {}", b.date(), b.time()),
        headline: String::new(),
        cause_before: a.diagnosis.headline.clone(),
        cause_after: b.diagnosis.headline.clone(),
        speed,
        lines,
        notes,
    };
    c.headline = headline(&c);
    Ok(c)
}

fn headline(c: &Comparison) -> String {
    let (better, worse) = (c.number(Change::Better), c.number(Change::Worse));
    let things = |n: usize, what: &str| format!("{} got {what}", count(n, "thing", "things"));
    match (better, worse) {
        (0, 0) => "Nothing clearly changed".into(),
        (n, 0) => format!("{} and nothing got worse", things(n, "better")),
        (0, n) => format!("{} and nothing got better", things(n, "worse")),
        (n, m) => format!("{} and {}", things(n, "better"), things(m, "worse")),
    }
}

/// A speed change is clear only when it is large enough to matter and the two sets of
/// visits don't overlap.
fn timing(x: &Timing, y: &Timing, page_only: bool, page: String, what: &'static str) -> Speed {
    let f = if page_only { Sample::page_ms } else { Sample::whole_ms };
    let (before_ms, after_ms) = (x.middle(f), y.middle(f));
    let ((xl, xh), (yl, yh)) = (x.range(f), y.range(f));
    let big = (before_ms - after_ms).abs() > (before_ms.max(after_ms) * 0.2).max(200.0);
    let change = if big && yh < xl {
        Change::Better
    } else if big && xh < yl {
        Change::Worse
    } else {
        Change::Same
    };
    Speed { page, what, change, before_ms: before_ms.round(), after_ms: after_ms.round() }
}

/// Numbers where less is better, for checks that can improve without passing.
fn amount(id: &str, f: &FactSet) -> Option<f64> {
    let files =
        |test: fn(&PageFile) -> bool| f.get(&FILES).map(|v: Vec<PageFile>| v.iter().filter(|x| test(x)).count() as f64);
    match id {
        "images" => files(|x| x.kind == FileKind::Image && x.bytes > 300 * 1024),
        "compression" => files(|x| x.own && x.could_save.is_some()),
        "browser-cache" => files(|x| x.own && x.kind != FileKind::Page && x.keep_seconds.unwrap_or(0) < 30 * 86_400),
        "page-size" => f.get(&PAGE_BYTES).map(|b| b as f64),
        "blocking-files" => Some((f.get(&BLOCKING_SCRIPTS)? + f.get(&BLOCKING_STYLES)?) as f64),
        "redirects" => f.get(&REDIRECTS).map(|n| n as f64),
        "plugins" => Some((f.get(&PLUGINS_OUTDATED)? + f.get(&PLUGINS_INACTIVE)?) as f64),
        "autoloaded-options" => f.get(&AUTOLOAD_BYTES).map(|n| n as f64),
        "google-score" => f.get(&GOOGLE_SCORE).map(|n| 100.0 - n as f64),
        _ => None,
    }
}

fn line(r: &CheckResult, after: Option<&CheckResult>, f: &FactSet, g: &FactSet, page: Option<String>) -> Option<Line> {
    // Server response is judged by the timings themselves.
    if r.id == "server-response" {
        return None;
    }
    let blank = Status::NotChecked;
    let now = after.map_or(blank, |s| s.status);
    let change = match (r.status, now) {
        (Status::NotChecked, Status::NotChecked) => return None,
        (Status::NotChecked, _) => Change::NewlyChecked,
        (_, Status::NotChecked) => Change::NoLongerChecked,
        (x, y) => {
            let step = rank(x).cmp(&rank(y));
            let (m, n) = (amount(&r.id, f), amount(&r.id, g));
            // Sizes and scores wobble from run to run.
            let wobble = match (r.id.as_str(), m, n) {
                ("page-size" | "autoloaded-options", Some(m), Some(n)) => (m - n).abs() < m.max(n) * 0.1,
                ("google-score", Some(m), Some(n)) => (m - n).abs() < 10.0,
                _ => false,
            };
            if wobble || (x == Status::Good && y == Status::Good) {
                Change::Same
            } else if step.is_gt() {
                Change::Better
            } else if step.is_lt() {
                Change::Worse
            } else {
                match (m, n) {
                    (Some(m), Some(n)) if n < m => Change::Better,
                    (Some(m), Some(n)) if n > m => Change::Worse,
                    _ => Change::Same,
                }
            }
        }
    };
    Some(Line {
        check: r.id.clone(),
        name: r.name.clone(),
        page,
        change,
        before: if r.status == blank { "Not checked".into() } else { r.value.clone() },
        after: after.filter(|s| s.status != blank).map_or("Not checked".into(), |s| s.value.clone()),
    })
}

fn rank(s: Status) -> u8 {
    match s {
        Status::Problem => 2,
        Status::Info => 1,
        Status::Good | Status::NotChecked => 0,
    }
}

/// Smaller images make a smaller page. That is one improvement, not two.
fn fold_page_size(lines: &mut Vec<Line>, page: Option<&str>) {
    let find = |lines: &[Line], id: &str| lines.iter().position(|l| l.check == id && l.page.as_deref() == page);
    let (Some(i), Some(s)) = (find(lines, "images"), find(lines, "page-size")) else { return };
    if lines[i].change == lines[s].change && matches!(lines[i].change, Change::Better | Change::Worse) {
        let size = lines.remove(s);
        let i = if s < i { i - 1 } else { i };
        lines[i].before = format!("{}. Page and files: {}", lines[i].before, size.before);
        lines[i].after = format!("{}. Page and files: {}", lines[i].after, size.after);
    }
}

pub fn speed_sentence(s: &Speed) -> String {
    let (b, a) = (seconds_long(s.before_ms), seconds_long(s.after_ms));
    if s.change == Change::Same && a == b { format!("{a} both times") } else { format!("{b} before, {a} now") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing_of(ms: &[f64]) -> Timing {
        Timing { samples: ms.iter().map(|m| Sample { server_ms: *m, ..Default::default() }).collect() }
    }

    fn audit(ms: &[f64], images: usize, at: &str) -> Audit {
        let mut f = FactSet::default();
        let photo = PageFile {
            name: "a".into(),
            kind: FileKind::Image,
            bytes: 700 << 10,
            own: true,
            keep_seconds: Some(99_999_999),
            could_save: None,
        };
        f.put(&TIMING, timing_of(ms), Source::Address);
        f.put(&FILES, vec![photo; images], Source::Address);
        f.put(&PAGE_BYTES, 50_000 + images as u64 * (700 << 10), Source::Address);
        let page = PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts: f };
        let facts = Facts { pages: vec![page], ..Default::default() };
        let mut a = Audit::new("x.test".into(), Some("Manila".into()), facts, vec![], vec![]);
        a.made = at.parse().unwrap();
        a
    }
    const DAY1: &str = "2026-12-01T10:00:00+08:00[Asia/Manila]";
    const DAY2: &str = "2026-12-02T10:00:00+08:00[Asia/Manila]";

    #[test]
    fn normal_wobble_is_not_a_change() {
        let c = compare(&audit(&[700.0, 790.0, 900.0], 2, DAY1), &audit(&[720.0, 830.0, 880.0], 2, DAY2)).unwrap();
        assert_eq!(c.headline, "Nothing clearly changed");
    }

    #[test]
    fn one_fix_is_one_improvement_in_either_order() {
        let (old, new) = (audit(&[200.0; 3], 3, DAY1), audit(&[210.0; 3], 0, DAY2));
        for c in [compare(&old, &new).unwrap(), compare(&new, &old).unwrap()] {
            assert_eq!((c.number(Change::Better), c.number(Change::Worse)), (1, 0), "{:?}", c.lines);
        }
        let c = compare(&old, &audit(&[200.0; 3], 1, DAY2)).unwrap();
        assert_eq!(c.number(Change::Better), 1, "fewer large images is better even if some remain");
    }

    #[test]
    fn a_real_speed_up_is_seen() {
        let c = compare(&audit(&[2400.0, 2500.0, 2600.0], 0, DAY1), &audit(&[180.0, 200.0, 220.0], 0, DAY2)).unwrap();
        assert_eq!(c.speed[0].change, Change::Better);
    }

    #[test]
    fn different_sites_are_refused() {
        let mut other = audit(&[200.0; 3], 0, DAY2);
        other.site = "y.test".into();
        assert!(compare(&audit(&[200.0; 3], 0, DAY1), &other).is_err());
    }
}
