//! The result in the terminal, and the summary people can paste into an AI chat.

use super::{fixes_title, not_checked, status_word, tally_sentence, unlocks};
use crate::audit::Audit;
use crate::cause::{SERVER_LIMIT, against};
use crate::checks::Status;
use crate::facts::*;
use crate::text::seconds;
use std::fmt::Write;

pub fn terminal(a: &Audit) -> String {
    let d = &a.diagnosis;
    let mut s = String::new();
    let _ = writeln!(s, "\n{}\n", d.headline);
    let _ = writeln!(s, "{}", wrap(&d.summary, 90, ""));
    if a.facts.pages.len() > 1 {
        let _ = writeln!(s, "This is about: {}", a.page_label(d.page));
    }
    if let Some(sure) = d.sure {
        let _ = writeln!(s, "How sure we are: {}", sure.label().to_lowercase());
    }
    if !d.fixes.is_empty() {
        let _ = writeln!(s, "\n{}", fixes_title(d.kind));
        for (i, f) in d.fixes.iter().enumerate() {
            let _ = writeln!(
                s,
                "  {}. {} ({}, {})",
                i + 1,
                f.title,
                f.group.label().to_lowercase(),
                f.effort.to_lowercase()
            );
        }
    }
    let _ = writeln!(s, "\n{}", tally_sentence(a));
    for w in &a.warnings {
        let _ = writeln!(s, "{}", wrap(&format!("Note: {w}"), 90, "  "));
    }
    s
}

pub fn wrap(text: &str, width: usize, indent: &str) -> String {
    let mut out = String::new();
    let mut line = 0;
    for word in text.split_whitespace() {
        let n = word.chars().count();
        if line > 0 && line + 1 + n > width {
            out.push('\n');
            out.push_str(indent);
            line = indent.len();
        } else if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(word);
        line += n;
    }
    out
}

/// A cleaned-up summary for an AI chat. It holds only our own words and numbers, so
/// nothing a hacked site wrote can reach the chat.
pub fn summary(a: &Audit) -> String {
    let d = &a.diagnosis;
    let mut s = String::new();
    let _ = writeln!(s, "# WordPress audit of {}, {}\n", a.site, a.date());
    let _ = writeln!(
        s,
        "Made with everythingwp {}, measured from {}. Please explain the results in plain language and help me fix them one at a time. Ask before suggesting anything that changes the site.\n",
        a.version, a.from
    );
    let _ = writeln!(s, "## Most likely cause\n\n{}. {}", d.headline, d.summary);
    if let Some(sure) = d.sure {
        let _ = writeln!(s, "\nHow sure: {}.", sure.label().to_lowercase());
    }
    if !d.fixes.is_empty() {
        let _ = writeln!(s, "\n## Fix first\n");
        for (i, f) in d.fixes.iter().enumerate() {
            let _ = writeln!(s, "{}. {} ({}). {} {}", i + 1, f.title, f.group.label().to_lowercase(), f.why, f.how);
        }
    }
    let _ = writeln!(s, "\n## Timing\n");
    for (i, p) in a.facts.pages.iter().enumerate() {
        let name = if i == 0 { "First page".into() } else { format!("Page {}", i + 1) };
        match p.facts.get(&TIMING) {
            Some(t) => {
                let (low, high) = t.range(Sample::whole_ms);
                let mut skip = "not measured".to_string();
                if let Some(u) = p.facts.uncached() {
                    skip = format!(
                        "{}, with {} of it the server's own answer (middle of {} visits",
                        seconds(u.middle(Sample::page_ms)),
                        against(u.middle(|s| s.server_ms), SERVER_LIMIT),
                        u.samples.len()
                    );
                    skip.push_str(&match p.facts.get(&FIRST_BUILD) {
                        Some(first) => {
                            format!(", without the very first one, which took {})", seconds(first.page_ms()))
                        }
                        None => ")".into(),
                    });
                }
                let _ = writeln!(
                    s,
                    "- {name}: normal visit {} (from {} to {}). Skipping the cache: {skip}. Good is 0.8 s for the whole wait and 0.6 s for the server's own answer.",
                    seconds(t.middle(Sample::whole_ms)),
                    seconds(low),
                    seconds(high)
                );
            }
            None => {
                let _ = writeln!(s, "- {name}: not measured");
            }
        }
    }
    let _ = writeln!(s, "\n## All results\n\n{}\n", tally_sentence(a));
    for r in a.results.iter().filter(|r| r.status != Status::NotChecked) {
        let page = r.page.filter(|_| a.facts.pages.len() > 1).map_or(String::new(), |p| format!(" (page {})", p + 1));
        let _ = writeln!(s, "- {}{page}: {} [{}]", r.name, r.value, status_word(r.status).to_lowercase());
    }
    let groups = not_checked(a);
    if !groups.is_empty() {
        let _ = writeln!(s, "\n## Not checked\n");
        for g in groups {
            let names: Vec<&str> = g.checks.iter().map(|c| c.name.as_str()).collect();
            let _ = writeln!(s, "- {}: {}", names.join(", "), g.why);
        }
    }
    s
}

/// What to do next, in one or two sentences.
pub fn next_step(a: &Audit) -> String {
    if a.blocked() {
        return "Ask whoever runs the site's firewall to let the test through, or run the audit from another connection.".into();
    }
    if a.failed() {
        return "Check the address in a browser, then run the audit again.".into();
    }
    match unlocks(a).first() {
        Some((access, n)) => {
            format!("For {}, add {}.", crate::text::count(*n, "more check", "more checks"), access.label())
        }
        None => "Fix the first item, then run the audit again to compare.".into(),
    }
}
