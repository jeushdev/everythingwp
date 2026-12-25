//! Checks that people write themselves, in a text file. A check names one fact, one limit and
//! the words for the report. It can't run anything, open a file or reach the network.

use crate::checks::{Area, CheckResult, Fix, Group, Status};
use crate::facts::*;
use crate::text::{bytes, clean, read_file, seconds, version_parts};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

const MOST_CHECKS: usize = 100;
const LARGEST_FILE: u64 = 256 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    check: Vec<Written>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    id: String,
    name: String,
    fact: String,
    problem_when: Rule,
    limit: toml::Value,
    /// Who set the limit, such as "Our agency's rule".
    limit_from: Option<String>,
    /// A word for the number, such as "plugins".
    unit: Option<String>,
    #[serde(default)]
    group: Kind,
    title: String,
    why: String,
    how: String,
    effort: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Rule {
    Over,
    Under,
    Is,
    IsNot,
    OlderThan,
}

/// A custom check can never claim to be the cause of a slow site.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    WorthFixing,
    Security,
    Upkeep,
}

#[derive(Clone, Debug, PartialEq)]
enum Limit {
    Number(f64),
    YesNo(bool),
    Words(String),
}

/// A checked and ready custom check.
#[derive(Debug)]
pub struct Check {
    text: Written,
    fact: &'static str,
    limit: Limit,
}

/// Facts a custom check can use: name, kind of value, and meaning. Lists and tables are left out.
pub fn usable_facts() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    ALL.iter().filter_map(|(id, kind, about)| {
        let kind = match *kind {
            "u64" | "f64" if id.ends_with("bytes") || *id == MEMORY_LIMIT.id => "size",
            "u64" | "f64" => "number",
            "bool" => "true or false",
            "Health" => "good, recommended or critical",
            // The address is already in the report and its text comes from the person.
            "String" if id.ends_with("version") => "version",
            _ => return None,
        };
        Some((*id, kind, *about))
    })
}

pub fn load(path: &Path) -> Result<Vec<Check>, String> {
    let shown = clean(&path.display().to_string(), 200);
    let raw = read_file(path, LARGEST_FILE)?;
    let text = String::from_utf8(raw).map_err(|_| format!("{shown} isn't plain text. Save it as UTF-8."))?;
    read(&text).map_err(|e| format!("{shown}: {e}"))
}

pub fn read(text: &str) -> Result<Vec<Check>, String> {
    let file: File = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
        let line = e.span().map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
        let what = clean(e.message(), 300);
        match line {
            Some(n) => format!("line {n}: {what}."),
            None => format!("{what}."),
        }
    })?;
    if file.check.is_empty() {
        return Err("it holds no checks. Each one starts with a line that says [[check]].".into());
    }
    if file.check.len() > MOST_CHECKS {
        return Err(format!("it holds {} checks, and {MOST_CHECKS} is the most.", file.check.len()));
    }
    let mut ids = std::collections::HashSet::new();
    let mut out = vec![];
    for (i, w) in file.check.into_iter().enumerate() {
        let at = format!("check {} (“{}”)", i + 1, clean(&w.id, 60));
        if !ids.insert(w.id.clone()) {
            return Err(format!("{at}: two checks have this id. Give each its own."));
        }
        out.push(ready(w).map_err(|e| format!("{at}: {e}"))?);
    }
    Ok(out)
}

fn ready(w: Written) -> Result<Check, String> {
    if w.id.is_empty()
        || w.id.len() > 60
        || !w.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("the id may only hold small letters, numbers and hyphens, up to 60.".into());
    }
    for (what, text, most) in [
        ("name", Some(&w.name), 80),
        ("title", Some(&w.title), 100),
        ("why", Some(&w.why), 500),
        ("how", Some(&w.how), 500),
        ("effort", w.effort.as_ref(), 60),
        ("unit", w.unit.as_ref(), 30),
        ("limit_from", w.limit_from.as_ref(), 80),
    ] {
        let Some(text) = text else { continue };
        if text.trim().is_empty() {
            return Err(format!("“{what}” is empty."));
        }
        if text.chars().count() > most {
            return Err(format!("“{what}” is longer than {most} letters."));
        }
    }
    let Some((fact, kind, _)) = usable_facts().find(|f| f.0 == w.fact) else {
        let near = usable_facts().map(|f| f.0).min_by_key(|id| distance(id, &w.fact)).unwrap_or_default();
        return Err(format!(
            "there's no fact called “{}”. The nearest is “{near}”. To see them all, run: everythingwp explain custom-checks",
            clean(&w.fact, 60)
        ));
    };
    let wrong = |need: &str| format!("the limit for “{fact}” must be {need}.");
    let limit = match (kind, &w.limit) {
        ("size", toml::Value::String(s)) => Limit::Number(size(s).ok_or_else(|| wrong("a size such as \"300 KB\""))?),
        ("size" | "number", toml::Value::Integer(n)) => Limit::Number(*n as f64),
        ("size" | "number", toml::Value::Float(n)) if n.is_finite() => Limit::Number(*n),
        ("size", _) => return Err(wrong("a size such as \"300 KB\"")),
        ("number", _) => return Err(wrong("a number without quotes")),
        ("true or false", toml::Value::Boolean(b)) => Limit::YesNo(*b),
        ("true or false", _) => return Err(wrong("true or false, without quotes")),
        ("version", toml::Value::String(s)) if !version_parts(s).is_empty() => Limit::Words(s.clone()),
        ("version", _) => return Err(wrong("a version in quotes, such as \"8.3\"")),
        (_, toml::Value::String(s)) if ["good", "recommended", "critical"].contains(&s.as_str()) => {
            Limit::Words(s.clone())
        }
        _ => return Err(wrong("\"good\", \"recommended\" or \"critical\"")),
    };
    let fits = match kind {
        "size" | "number" => matches!(w.problem_when, Rule::Over | Rule::Under | Rule::Is | Rule::IsNot),
        "version" => matches!(w.problem_when, Rule::OlderThan | Rule::Is),
        _ => matches!(w.problem_when, Rule::Is | Rule::IsNot),
    };
    if !fits {
        let can = match kind {
            "size" | "number" => "over, under, is or is_not",
            "version" => "older_than or is",
            _ => "is or is_not",
        };
        return Err(format!("“problem_when” must be {can} for “{fact}”."));
    }
    Ok(Check { text: w, fact, limit })
}

/// "1.5 MB" in bytes.
fn size(s: &str) -> Option<f64> {
    let s = s.trim().to_ascii_uppercase();
    let (n, times) = [("GB", 1u64 << 30), ("MB", 1 << 20), ("KB", 1 << 10)]
        .iter()
        .find_map(|(unit, times)| s.strip_suffix(unit).map(|n| (n, *times)))?;
    n.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).map(|n| n * times as f64)
}

/// How many letters differ between two names, to suggest the one that was meant.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().take(80).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (corner + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// An id used in more than one file.
pub fn repeated(checks: &[Check]) -> Option<&str> {
    let mut seen = std::collections::HashSet::new();
    checks.iter().map(|c| c.text.id.as_str()).find(|id| !seen.insert(*id))
}

pub fn run(checks: &[Check], facts: &Facts) -> Vec<CheckResult> {
    let mut out = vec![];
    for c in checks {
        if c.fact.starts_with("page.") {
            for (i, p) in facts.pages.iter().enumerate() {
                let why = match &p.visit {
                    Visit::Blocked(why) => Some(format!("Blocked. {why}")),
                    Visit::Failed(why) => Some(format!("The page didn't load. {why}")),
                    Visit::Loaded => None,
                };
                out.push(c.judge(&p.facts, Some(i), why));
            }
        } else {
            out.push(c.judge(&facts.site, None, None));
        }
    }
    out
}

impl Check {
    fn judge(&self, f: &FactSet, page: Option<usize>, unread: Option<String>) -> CheckResult {
        let w = &self.text;
        let fact = f.facts.get(self.fact);
        let found = fact.and_then(|x| self.read(&x.value));
        let (status, value) = match &found {
            Some(v) if self.is_problem(v) => (Status::Problem, self.show(v)),
            Some(v) => (Status::Good, self.show(v)),
            None => {
                let why = unread.or_else(|| f.missing.get(self.fact).cloned());
                (Status::NotChecked, why.unwrap_or_else(|| "This audit didn't collect the fact it needs.".into()))
            }
        };
        // The person's own words, with the measured value where they asked for it.
        let say = |text: &str| clean(&text.replace("{value}", &value), 700);
        let rule = match w.problem_when {
            Rule::Over => "Problem when over",
            Rule::Under => "Problem when under",
            Rule::Is => "Problem when",
            Rule::IsNot => "Problem when not",
            Rule::OlderThan => "Problem when older than",
        };
        let from = w.limit_from.as_deref().unwrap_or("your own check file");
        CheckResult {
            id: format!("custom-{}", w.id),
            area: Area::Custom,
            name: clean(&w.name, 80),
            page,
            status,
            limit: Some(format!("{rule} {} ({})", self.show(&self.limit), clean(from, 80))),
            source: found.is_some().then(|| fact.map(|x| x.source)).flatten(),
            note: None,
            unlock: vec![],
            fix: (status == Status::Problem).then(|| Fix {
                group: match w.group {
                    Kind::WorthFixing => Group::WorthFixing,
                    Kind::Security => Group::Security,
                    Kind::Upkeep => Group::Upkeep,
                },
                title: say(&w.title),
                why: say(&w.why),
                how: say(&w.how),
                effort: clean(w.effort.as_deref().unwrap_or("Not estimated"), 60),
            }),
            value,
        }
    }

    fn read(&self, v: &Value) -> Option<Limit> {
        match &self.limit {
            // WordPress writes "no limit" for memory as 0.
            Limit::Number(_) if self.fact == MEMORY_LIMIT.id && v.as_u64() == Some(0) => {
                Some(Limit::Number(f64::INFINITY))
            }
            Limit::Number(_) => v.as_f64().map(Limit::Number),
            Limit::YesNo(_) => v.as_bool().map(Limit::YesNo),
            // A hacked site could write anything as its version, so only the number is kept.
            Limit::Words(_) if self.fact.ends_with("version") => {
                let parts: Vec<String> = version_parts(v.as_str()?).iter().map(u32::to_string).collect();
                (!parts.is_empty()).then(|| Limit::Words(parts.join(".")))
            }
            Limit::Words(_) => v.as_str().map(|s| Limit::Words(clean(s, 20))),
        }
    }

    fn is_problem(&self, found: &Limit) -> bool {
        match (self.text.problem_when, found, &self.limit) {
            (Rule::Over, Limit::Number(a), Limit::Number(b)) => a > b,
            (Rule::Under, Limit::Number(a), Limit::Number(b)) => a < b,
            (Rule::OlderThan, Limit::Words(a), Limit::Words(b)) => version_parts(a) < version_parts(b),
            (Rule::Is, a, b) => a == b,
            (Rule::IsNot, a, b) => a != b,
            _ => false,
        }
    }

    fn show(&self, v: &Limit) -> String {
        match v {
            Limit::Number(n) if n.is_infinite() => "no limit".into(),
            Limit::Number(n) if self.fact.ends_with("bytes") || self.fact == MEMORY_LIMIT.id => bytes(*n as u64),
            Limit::Number(n) if self.fact.ends_with("_ms") => seconds(*n),
            Limit::Number(n) => {
                let n = if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}") };
                self.text.unit.as_deref().map_or(n.clone(), |u| format!("{n} {}", clean(u, 30)))
            }
            Limit::YesNo(true) => "yes".into(),
            Limit::YesNo(false) => "no".into(),
            Limit::Words(s) => s.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = include_str!("../examples/custom-checks.toml");

    fn error(from: &str, to: &str) -> String {
        assert!(GOOD.contains(from), "{from}");
        read(&GOOD.replacen(from, to, 1)).unwrap_err()
    }

    #[test]
    fn the_example_file_works() {
        let checks = read(GOOD).unwrap();
        let mut site = FactSet::default();
        site.put(&PLUGINS_ACTIVE, 41, Source::Dashboard);
        site.put(&PHP_VERSION, "8.1.2".into(), Source::Dashboard);
        let mut f = FactSet::default();
        f.put(&PAGE_BYTES, 3 << 20, Source::Address);
        let page = PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts: f };
        let out = run(&checks, &Facts { site, pages: vec![page] });
        let of = |id: &str| out.iter().find(|r| r.id == id).unwrap();
        assert_eq!(of("custom-plugin-count").status, Status::Problem);
        assert!(of("custom-plugin-count").fix.as_ref().unwrap().why.contains("41 plugins"));
        assert_eq!(of("custom-php-version").status, Status::Problem);
        assert_eq!((of("custom-page-size").status, of("custom-page-size").value.as_str()), (Status::Problem, "3 MB"));
        assert_eq!(of("custom-debug-off").status, Status::NotChecked);
    }

    #[test]
    fn a_broken_file_says_where_and_what() {
        assert!(error("wordpress.plugins_active", "wordpress.plugin_active").contains("“wordpress.plugins_active”"));
        assert!(error("limit = 30", "limit = \"30\"").contains("a number without quotes"));
        assert!(error("limit = 30", "limit = ").contains("line "));
        assert!(error("limit = 30", "limit = 30\ncommand = \"rm\"").contains("unknown field `command`"));
        assert!(
            error("problem_when = \"over\"", "problem_when = \"older_than\"").contains("over, under, is or is_not")
        );
        assert!(error("id = \"php-version\"", "id = \"plugin-count\"").contains("two checks"));
        assert!(error("id = \"php-version\"", "id = \"../x\"").contains("small letters"));
        assert!(read("").unwrap_err().contains("no checks"));
        assert!(read("\u{feff}").unwrap_err().contains("no checks"));
        assert!(read("é = [\n\u{1b}").is_err());
    }

    #[test]
    fn no_memory_limit_is_never_too_low() {
        let text = GOOD
            .replacen("wordpress.plugins_active", "wordpress.memory_limit", 1)
            .replacen("limit = 30", "limit = \"256 MB\"", 1)
            .replacen("over", "under", 1);
        let checks = read(&text).unwrap();
        let mut site = FactSet::default();
        site.put(&MEMORY_LIMIT, 0, Source::Dashboard);
        assert_eq!(run(&checks[..1], &Facts { site, pages: vec![] })[0].status, Status::Good);
    }
}
