//! The before-and-after report.

use super::html::{brand_top, footer, shell};
use crate::compare::{Change, Comparison, Line, speed_sentence};
use crate::config::Brand;
use crate::text::{clean, seconds_long};
use maud::{Markup, html};
use std::fmt::Write;

pub fn page(c: &Comparison, brand: &Brand, client: Option<&str>) -> String {
    let who = client.map_or_else(|| c.site.clone(), |n| clean(n, 80));
    let most = c.speed.iter().flat_map(|s| [s.before_ms, s.after_ms]).fold(800.0, f64::max);
    let bar = |name: &str, ms: f64, goal: bool| {
        html! { div.row {
            div { span { (name) } span { (seconds_long(ms)) } }
            div class=(if goal { "track goal" } else { "track" }) aria-hidden="true" { i style=(format!("width:{:.1}%", ms / most * 100.0)) {} }
        } }
    };
    let body = html! {
        header.band {
            (brand_top(brand, &html! { "Before and after for " (who) br; (c.site) }))
            h1 { (c.headline) }
            p.lead { "Before: " (c.before) ". After: " (c.after) "." }
            @if c.cause_before != c.cause_after {
                p { "Main finding before: " (c.cause_before) "." }
                p { "Main finding now: " (c.cause_after) "." }
            } @else { p { "The main finding is the same both times: " (c.cause_after) "." } }
        }
        main {
            @if !c.speed.is_empty() {
                section.band.plane {
                    h2 { "How long visitors wait for the first response" }
                    @for s in &c.speed {
                        h3 { (s.page) ": " (s.what.to_lowercase()) }
                        (bar("Before", s.before_ms, false))
                        (bar("Now", s.after_ms, true))
                        p { strong { (s.change.label()) } }
                    }
                    p.note { "Speed varies between visits, so only large and steady differences are called a change. The good limit for a normal visit is 0.8 seconds." }
                }
            }
            @if c.comparable || !c.lines.is_empty() { section.band {
                h2 { "What changed" }
                @let changed: Vec<&Line> = c.all(Change::Better).chain(c.all(Change::Worse)).collect();
                @if changed.is_empty() { p { "No check gave a clearly different result." } } @else { (table(&changed)) }
            } }
            @let other: Vec<&Line> = c.all(Change::NewlyChecked).chain(c.all(Change::NoLongerChecked)).collect();
            @if !other.is_empty() { section.band { h2 { "Checked only once" } (table(&other)) } }
            @if c.comparable || !c.lines.is_empty() { section.band.plane {
                h2 { "What stayed the same" }
                @let same: Vec<&Line> = c.all(Change::Same).collect();
                @if same.is_empty() { p { "Nothing." } } @else { (table(&same)) }
            } }
            @if !c.notes.is_empty() { section.band { h2 { "Keep in mind" } ul { @for n in &c.notes { li { (n) } } } } }
        }
        (footer(brand))
    };
    shell(&format!("Before and after for {who}"), brand, &body)
}

fn table(lines: &[&Line]) -> Markup {
    html! {
        div.scroll { table {
            thead { tr { th scope="col" { "Check" } th scope="col" { "Before" } th scope="col" { "Now" } th scope="col" { "Change" } } }
            tbody { @for l in lines { tr {
                td { (l.name) @if let Some(p) = &l.page { " (" (p) ")" } }
                td { (l.before) } td { (l.after) }
                td.bad[l.change == Change::Worse] { (l.change.label()) }
            } } }
        } }
    }
}

pub fn terminal(c: &Comparison) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "\n{}\n\nBefore: {}\nNow:    {}\n", c.headline, c.before, c.after);
    for x in &c.speed {
        let _ = writeln!(s, "{}: {}, {} ({})", x.change.label(), x.page, x.what.to_lowercase(), speed_sentence(x));
    }
    for change in [Change::Better, Change::Worse, Change::NewlyChecked, Change::NoLongerChecked] {
        for l in c.all(change) {
            let page = l.page.as_ref().map_or(String::new(), |p| format!(" on {p}"));
            let _ = writeln!(s, "{}: {}{page}. Before: {}. Now: {}.", change.label(), l.name, l.before, l.after);
        }
    }
    for n in &c.notes {
        let _ = writeln!(s, "Note: {n}");
    }
    s
}
