//! The report: one HTML file that works offline, prints well and runs no scripts.

use super::{fixes_title, not_checked, short_tally, status_word, tally_sentence};
use crate::audit::Audit;
use crate::cause::{Kind, SERVER_LIMIT, WAIT_LIMIT, against};
use crate::checks::{Area, CheckResult, Status};
use crate::collect::images;
use crate::config::{self, Brand};
use crate::facts::*;
use crate::text::{bytes, clean, count, duration, seconds, seconds_long};
use maud::{DOCTYPE, Html, html};

const STYLE: &str = include_str!("style.css");
/// Nothing may load from anywhere and no script may run, whatever ends up in the page.
const POLICY: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// Hides technical detail.
    Client,
    /// Shows everything.
    Technical,
}

pub fn shell(title: &str, brand: &Brand, body: &Html) -> String {
    let hi = brand.color.as_deref().and_then(|c| config::color(c).ok()).unwrap_or([0xff, 0xe6, 0x00]);
    let colors = format!(":root{{--hi:{};--on:{}}}", config::hex(hi), config::hex(config::text_on(hi)));
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta http-equiv="Content-Security-Policy" content=(POLICY);
                meta name="viewport" content="width=device-width,initial-scale=1";
                meta name="robots" content="noindex";
                title { (title) }
                style { (Html::from_already_escaped(colors)) (Html::from_already_escaped(STYLE.into())) }
            }
            body { (body) }
        }
    }
    .into_string()
}

pub fn brand_top(brand: &Brand, right: &Html) -> Html {
    let name = brand.name.as_deref().map(|n| clean(n, 80));
    html! {
        div.top {
            div {
                @if let Some(logo) = brand.logo.as_deref().filter(|l| config::safe_logo(l)) {
                    img src=(logo) alt=(name.clone().unwrap_or("Logo".into()));
                }
                @if let Some(n) = &name { strong { (n) } }
            }
            span { (right) }
        }
    }
}

pub fn footer(brand: &Brand) -> Html {
    let by: Vec<String> = [&brand.name, &brand.contact].into_iter().flatten().map(|s| clean(s, 120)).collect();
    html! {
        footer.band { p.note {
            @if !by.is_empty() { "Prepared by " (by.join(", ")) ". " }
            "Made with everythingwp, which isn’t affiliated with WordPress."
        } }
    }
}

pub fn render(a: &Audit, brand: &Brand, version: Version, client_name: Option<&str>) -> String {
    let who = client_name.or(a.client.as_deref()).map_or_else(|| a.site.clone(), |n| clean(n, 80));
    let d = &a.diagnosis;
    let many = a.facts.pages.len() > 1;
    let body = html! {
        header.band {
            (brand_top(brand, &html! { "Website speed report for " (who) br; (a.site) ", " (a.date()) " at " (a.time()) }))
            h1 { (d.headline) }
            p.lead { (d.summary) }
            @if many { p { "This is about the page “" (a.page_label(d.page)) "”, the slowest or most affected of the " (a.facts.pages.len()) " we tested." } }
            @if !matches!(d.kind, Kind::Blocked | Kind::Failed) { p { (short_tally(a)) } }
            @if let Some(s) = d.sure { p.note { "How sure we are: " (s.label().to_lowercase()) "." } }
        }
        main {
            @for (i, page) in a.facts.pages.iter().enumerate() { (timing(a, i, page)) }
            section.band {
                h2 { (fixes_title(d.kind)) }
                @if d.fixes.is_empty() {
                    p { @if matches!(d.kind, Kind::Blocked | Kind::Failed) { "Nothing to suggest, because the page couldn’t be tested." } @else { "Nothing needs fixing in what we could check." } }
                }
                @for (i, f) in d.fixes.iter().enumerate() {
                    article.fix.first[i == 0] {
                        b { (i + 1) }
                        div {
                            h3 { (f.title) }
                            p { (f.why) }
                            details open[version == Version::Technical] { summary { "How to fix it" } p { (f.how) } }
                        }
                        aside { (f.group.label()) br; (f.effort) }
                    }
                }
                @if d.more > 0 { p.note { (count(d.more, "more item is", "more items are")) " listed under “All results”." } }
            }
            section.band.plane {
                h2 { "All results" }
                p { (tally_sentence(a)) }
                (results(a, version))
                @if a.facts.pages.iter().any(|p| p.facts.get(&FILES).is_some()) {
                    p.note { "Images and page size are measured as " (images::SCREEN) " would load them, with the whole page scrolled into view. Videos that wait for a click, embeds, fonts and other files that styles or scripts load aren’t counted, so the real total can be larger. Phones may load estimated images smaller, or not at all." }
                }
                (compared(a))
            }
            @if version == Version::Technical { (technical(a)) }
            section.band {
                h2 { "What we didn’t check" }
                (missing(a))
                p style="margin-top:22px" { "The audit only read from the website and changed nothing on it." }
            }
        }
        (footer(brand))
    };
    shell(&format!("Website speed report for {who}"), brand, &body)
}

fn timing(a: &Audit, i: usize, page: &PageFacts) -> Html {
    let many = a.facts.pages.len() > 1;
    let Some(t) = page.facts.get(&TIMING) else {
        return html! { @if many {
            section.band.plane { h2 { (a.page_label(i)) } p { @match &page.visit {
                Visit::Blocked(w) | Visit::Failed(w) => (w),
                Visit::Loaded => "This page couldn’t be timed.",
            } } }
        } };
    };
    let whole = t.middle(Sample::whole_ms);
    let skipped = page.facts.uncached();
    let skip = skipped.as_ref().map(|t| t.middle(Sample::page_ms));
    let most = whole.max(skip.unwrap_or(0.0)).max(800.0);
    let bar = |name: &str, ms: f64, goal: bool| {
        html! { div.row {
            div { span { (name) } span { (if goal { seconds_long(ms) } else { against(ms, WAIT_LIMIT) }) } }
            div class=(if goal { "track goal" } else { "track" }) aria-hidden="true" { i style=(format!("width:{:.1}%", ms / most * 100.0)) {} }
        } }
    };
    let (low, high) = t.range(Sample::whole_ms);
    let connect = t.middle(|s| s.connect_ms);
    html! {
        section.band.plane {
            h2 { "How long visitors wait for the first response" @if many { ": " (a.page_label(i)) } }
            (bar("Normal visit", whole, false))
            @if let Some(s) = skip { (bar("Visit that skips any cache", s, false)) }
            (bar("Good", 800.0, true))
            p.note {
                "Normal visit is the middle of " (t.samples.len()) " requests from " (a.from) ". Normal visits "
                @if seconds(low) == seconds(high) { "all took " @if low >= 100.0 { "about " } (seconds_long(low)) } @else { "ranged from " (seconds_long(low)) " to " (seconds_long(high)) }
                ". Connecting took " (seconds_long(connect))
                " and the server’s own answer took " (seconds_long(t.middle(|s| s.server_ms))) "; 0.6 seconds or less is good for that part."
                @let rest = t.middle(|s| s.body_ms);
                @if rest >= 100.0 { " The rest of the page took another " (seconds_long(rest)) " to arrive." }
                @if let Some(u) = &skipped { " On visits that skip the cache, that part took " (against(u.middle(|s| s.server_ms), SERVER_LIMIT)) ", the middle of " (u.samples.len()) "." }
                @if let Some(first) = page.facts.get(&FIRST_BUILD).filter(|_| skipped.is_some()) {
                    " On the very first of those visits the whole wait was " (seconds_long(first.page_ms())) ", which isn’t counted."
                }
                @if a.proxied { " The visits went through a proxy, so connection times are not reliable." }
            }
        }
    }
}

fn results(a: &Audit, version: Version) -> Html {
    let pages = a.facts.pages.len();
    let ran = |r: &&CheckResult| r.status != Status::NotChecked;
    let mut groups: Vec<(Option<String>, Vec<&CheckResult>)> = vec![];
    let extra = |r: &&CheckResult| matches!(r.area, Area::Security | Area::Custom | Area::Design);
    if pages > 1 {
        for i in 0..pages {
            groups.push((
                Some(a.page_label(i)),
                a.results.iter().filter(|r| r.page == Some(i)).filter(|r| !extra(r)).filter(ran).collect(),
            ));
        }
        groups.push((
            Some("The whole site".into()),
            a.results.iter().filter(|r| r.page.is_none()).filter(|r| !extra(r)).filter(ran).collect(),
        ));
    } else {
        groups.push((None, a.results.iter().filter(|r| !extra(r)).filter(ran).collect()));
    }
    for (area, name) in [
        (Area::Security, "Security results from WordPress"),
        (Area::Design, "Design"),
        (Area::Custom, "Your own checks"),
    ] {
        groups.push((Some(name.into()), a.results.iter().filter(|r| r.area == area).filter(ran).collect()));
    }
    let tech = version == Version::Technical;
    html! {
        @for (name, mut rows) in groups {
            @if !rows.is_empty() {
                @let () = rows.sort_by_key(|r| match r.status { Status::Problem => 0, Status::Info => 1, _ => 2 });
                div.scroll { table.wide[tech] {
                    @if let Some(n) = name { caption { (n) } }
                    thead { tr { th scope="col" { "Check" } th scope="col" { "What we found" } @if tech { th scope="col" { "Limit" } th scope="col" { "Source" } } th scope="col" { "Result" } } }
                    tbody { @for r in rows { tr {
                        td { (r.name) @if matches!(r.area, Area::Custom | Area::Design) && pages > 1 { @if let Some(p) = r.page { ", " (a.page_label(p)) } } }
                        td { (r.value) @if tech { @if let Some(n) = &r.note { br; span.note { (n) } } } }
                        @if tech { td { (r.limit.as_deref().unwrap_or("None")) } td { (r.source.map_or("", Source::label)) } }
                        td.bad[r.status == Status::Problem] { (status_word(r.status)) }
                    } } }
                } }
            }
        }
    }
}

/// How the site compares with others. Only used when Google measured the numbers.
fn compared(a: &Audit) -> Html {
    let Some(page) = a.facts.pages.first() else { return html! {} };
    let weight = page.facts.get(&GOOGLE).filter(|g| g.mobile).and_then(|g| g.total_bytes);
    let visitors = page.facts.get(&VISITORS);
    let none = page.facts.get(&NO_VISITOR_DATA) == Some(true);
    html! {
        @if let Some(w) = weight {
            p { "Google’s test counted " (bytes(w)) " for this page on mobile. The middle WordPress page weighed about 2.9 MB in the 2025 Web Almanac." }
        }
        @if let Some(v) = visitors { (visitor_data(&v)) }
        @if none { p { "Google has no visitor data for this site. That’s normal for smaller sites." } }
    }
}

fn visitor_data(v: &VisitorData) -> Html {
    let row = |name: &str, value: Option<String>, good: bool, limit: &str| {
        html! { @if let Some(x) = value { tr { td { (name) } td { (x) } td { (limit) } td.bad[!good] { (if good { "Good" } else { "Needs attention" }) } } } }
    };
    html! {
        div.scroll { table {
            caption { "What real visitors get on phones, from Google, " (if v.page_level { "for this page" } else { "for the whole site" }) }
            thead { tr { th scope="col" { "Measure" } th scope="col" { "For 75% of visits" } th scope="col" { "Good" } th scope="col" { "Result" } } }
            tbody {
                (row("Main content shows within", v.main_content_ms.map(seconds), v.main_content_ms.is_some_and(|x| x <= 2500.0), "2.5 s"))
                (row("Page reacts to a tap within", v.reaction_ms.map(|x| format!("{x:.0} ms")), v.reaction_ms.is_some_and(|x| x <= 200.0), "200 ms"))
                (row("Layout shift", v.shift.map(|x| format!("{x:.2}")), v.shift.is_some_and(|x| x <= 0.1), "0.1"))
            }
        } }
        p { "In the 2025 Web Almanac, 45% of WordPress sites passed all three of these on mobile." }
    }
}

fn technical(a: &Audit) -> Html {
    let plugins = a.facts.site.get(&PLUGINS).unwrap_or_default();
    html! {
        section.band {
            h2 { "Technical detail" }
            @for (i, page) in a.facts.pages.iter().enumerate() {
                h3 { (a.page_label(i)) }
                @if let Some(u) = page.facts.get(&FINAL_URL) { p { "Final address: " (u) } }
                @if let Some(c) = page.facts.get(&CACHE) {
                    p {
                        "Cache labels: "
                        @if c.labels.is_empty() { "none" }
                        @for (n, l) in c.labels.iter().enumerate() { @if n > 0 { ", " } (l.name) " " (match l.answer { Answer::Hit => "sent a stored copy", Answer::Miss => "didn’t have a copy", Answer::Skipped => "was skipped" }) }
                        ". CDN: " (c.cdn.as_deref().unwrap_or("none seen")) "."
                        @if c.skip_failed { " The visit meant to skip the cache was answered from it, so the time without a cache is unknown." }
                    }
                }
                @if let Some(ms) = page.facts.get(&SMALL_FILE_MS) { p { "One small file from the same site took " (seconds(ms)) ". This is only a hint about the hosting." } }
                @if let Some(s) = page.facts.get(&SERVER_TIMING) { p { "The site’s own Server-Timing label (text from the site): " code { (s) } } }
                @if let Some(g) = page.facts.get(&GOOGLE) { (google(&g)) }
                @if let Some(mut files) = page.facts.get(&FILES) {
                    @let () = files.sort_by_key(|f| std::cmp::Reverse(f.bytes));
                    details { summary { "The " (files.len().min(25)) " largest of " (count(files.len(), "file", "files")) }
                        div.scroll { table {
                            thead { tr { th scope="col" { "File (name from the site)" } th scope="col" { "Kind" } th scope="col" { "Size" } th scope="col" { "Browser may keep it" } th scope="col" { "Owner" } } }
                            tbody { @for f in files.iter().take(25) { tr {
                                td { (f.name) }
                                td { (match f.kind { FileKind::Page => "Page", FileKind::Style => "Style", FileKind::Script => "Script", FileKind::Image => "Image", FileKind::Font => "Font", FileKind::Video => "Video", FileKind::Other => "Other" }) }
                                td { (bytes(f.bytes)) @if let Some(s) = f.could_save { ", " (bytes(s)) " less if compressed" } }
                                td { (keep(f.keep_seconds)) }
                                td { (if f.own { "This site" } else { "Another company" }) }
                            } } }
                        } }
                    }
                }
            }
            @if !plugins.is_empty() {
                details { summary { "Plugins (names from the site)" }
                    div.scroll { table {
                        thead { tr { th scope="col" { "Plugin" } th scope="col" { "Version" } th scope="col" { "Update" } th scope="col" { "In use" } } }
                        tbody { @for p in &plugins { tr {
                            td { (p.name) } td { (p.version.as_deref().unwrap_or("Not given")) } td { (p.update.as_deref().unwrap_or("None listed")) } td { (if p.active { "Yes" } else { "No" }) }
                        } } }
                    } }
                }
            }
        }
    }
}

fn google(g: &GoogleTest) -> Html {
    let device = if g.mobile { "mobile" } else { "desktop" };
    let line = |name: &str, v: Option<String>| html! { @if let Some(v) = v { li { (name) ": " (v) } } };
    html! {
        p { "Google’s speed test on " (device) ", one run in a lab:" }
        ul {
            (line("Main content shows", g.main_content_ms.map(seconds)))
            (line("First content shows", g.first_paint_ms.map(seconds)))
            (line("Layout shift", g.shift.map(|x| format!("{x:.2}"))))
            (line("Total Blocking Time, a lab stand-in that isn’t a visitor’s reaction time", g.blocking_ms.map(|x| format!("{x:.0} ms"))))
            (line("Full page weight", g.total_bytes.map(bytes)))
        }
        @if let Some(p) = g.parts { p { "Main content time by part: server " (seconds(p.server)) ", waiting to start " (seconds(p.load_delay)) ", download " (seconds(p.load)) ", drawing " (seconds(p.render_delay)) "." @if g.main_content_ms.is_some_and(|m| p.total() < m * 0.7) { " Google timed these on its own fast connection. The total above is its estimate for a slow phone." } } }
        p { "A single test can’t show whether 75% of visits are good. Only visitor data can." }
    }
}

fn keep(s: Option<u64>) -> String {
    match s {
        None => "Not said".into(),
        Some(0) => "No".into(),
        Some(s) => duration(s),
    }
}

fn missing(a: &Audit) -> Html {
    let groups = not_checked(a);
    let many = a.facts.pages.len() > 1;
    html! {
        @if groups.is_empty() && a.warnings.is_empty() { p { "Every check ran." } }
        ul {
            @for g in &groups {
                @let names: Vec<String> = g.checks.iter().map(|c| match c.page { Some(p) if many => format!("{} ({})", c.name, a.page_label(p)), _ => c.name.clone() }).collect();
                li { strong { (names.join(", ")) "." } " " (g.why) }
            }
            @if a.facts.pages.iter().all(|p| p.facts.get(&GOOGLE).is_none()) {
                li { strong { "Image sizes on screen, and files that scripts load later." } " We download files without running the page, so Google’s speed test or a browser’s own tools are needed for these." }
            }
            @for w in &a.warnings { li { (w) } }
        }
    }
}
