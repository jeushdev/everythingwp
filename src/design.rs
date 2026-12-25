//! The optional design section. It holds only what Google's test can measure. These checks are
//! extra to the 24 and never explain a slow site.

use crate::checks::{Area, CheckResult, Fix, Group, Status, fix};
use crate::facts::*;
use crate::text::count;

/// Google calls a layout shift of 0.1 or less good.
const SHIFT_LIMIT: f64 = 0.1;

pub fn run(facts: &Facts) -> Vec<CheckResult> {
    facts.pages.iter().enumerate().flat_map(|(i, p)| page(&p.facts, i)).collect()
}

fn page(f: &FactSet, i: usize) -> Vec<CheckResult> {
    let test = f.get(&GOOGLE);
    let design = test.as_ref().and_then(|g| g.design);
    let why = match &test {
        Some(_) => "Google's test couldn't answer this for the page.",
        None => f.why_missing(&GOOGLE).unwrap_or("Needs a free Google key."),
    };
    let make = |id: &str, name: &str, limit: &str, found: Option<(String, Option<Fix>)>| {
        let status = match &found {
            None => Status::NotChecked,
            Some((_, None)) => Status::Good,
            Some(_) => Status::Problem,
        };
        let source = found.is_some().then_some(Source::Google);
        let (value, fix) = found.unwrap_or((why.to_string(), None));
        CheckResult {
            id: format!("design-{id}"),
            area: Area::Design,
            name: name.into(),
            page: Some(i),
            status,
            value,
            source,
            limit: Some(limit.into()),
            note: None,
            unlock: vec![],
            fix,
        }
    };
    let contrast = design.and_then(|d| d.low_contrast).map(|n| match n {
        0 => ("No hard-to-read text found".to_string(), None),
        n => (
            format!("{} with text too close in colour to its background", count(n as usize, "place", "places")),
            Some(fix(
                Group::Design,
                "Make pale text easier to read",
                "Some text is too close in colour to what's behind it. People with weaker sight, or in sunlight, can't read it.",
                "Darken the text or lighten what's behind it in the theme's colour settings. Normal text needs a contrast of 4.5, and free contrast checkers show the number.",
                "Under an hour",
            )),
        ),
    });
    let targets = design.and_then(|d| d.small_targets).map(|n| match n {
        0 => ("Buttons and links are large enough".to_string(), None),
        n => (
            format!("{} too small or too close together", count(n as usize, "button or link", "buttons or links")),
            Some(fix(
                Group::Design,
                "Make small buttons easier to tap",
                "Some buttons or links are smaller than 24 by 24 pixels with too little space around them, so people tap the wrong one.",
                "Add space around them in the theme's settings or styles. Menus, footers and social icons are the usual places.",
                "One to two hours",
            )),
        ),
    });
    let phone = design.and_then(|d| d.fits_phone).map(|fits| {
        if fits {
            ("The page is set to fit phone screens".to_string(), None)
        } else {
            (
                "The page isn't set to fit phone screens".to_string(),
                Some(fix(
                    Group::Design,
                    "Set the page to fit phones",
                    "The page doesn't tell phones to use their own width, so they show a shrunken desktop page.",
                    "Most current themes do this by themselves. Update the theme, or ask its maker about the “viewport” setting.",
                    "Under an hour",
                )),
            )
        }
    });
    // Real visitors count for more than one test.
    let seen = f.get(&VISITORS).and_then(|v| v.shift).map(|s| (s, "for real visitors"));
    let shift = seen.or_else(|| test.as_ref()?.shift.map(|s| (s, "in Google's test")));
    let jumps = shift.map(|(s, from)| {
        let value = format!("Layout shift {s:.2} {from}");
        if s <= SHIFT_LIMIT {
            (value, None)
        } else {
            (
                value,
                Some(fix(
                    Group::Design,
                    "Stop the page from jumping while it loads",
                    "Content moves after it appears, so people lose their place or tap the wrong thing.",
                    "Give images, adverts and embeds a fixed width and height. Banners that push the page down are another usual reason.",
                    "One to three hours",
                )),
            )
        }
    });
    vec![
        make("contrast", "Hard-to-read text", "Contrast of 4.5, or 3 for large text (WCAG)", contrast),
        make("tap-targets", "Small buttons and links", "24 by 24 pixels, or enough space around (WCAG)", targets),
        make(
            "phone",
            "Set up for phones",
            "A “viewport” setting (Google). It doesn't prove that everything fits",
            phone,
        ),
        make("jumps", "Content that jumps", "Layout shift of 0.1 or less (Google)", jumps),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cause, checks};
    use jiff::civil::date;

    fn facts(json: &str) -> Facts {
        let g = crate::collect::google::read_test(&serde_json::from_str(json).unwrap(), false).unwrap();
        let mut f = FactSet::default();
        let quick = Sample { server_ms: 100.0, ..Default::default() };
        f.put(&TIMING, Timing { samples: vec![quick; 3] }, Source::Address);
        f.put(&GOOGLE, g, Source::Google);
        Facts {
            site: FactSet::default(),
            pages: vec![PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts: f }],
        }
    }

    #[test]
    fn planted_faults_are_found_and_never_become_the_cause() {
        let bad = facts(include_str!("../tests/data/pagespeed-design.json"));
        let out = run(&bad);
        assert!(out.iter().all(|r| r.status == Status::Problem), "{out:#?}");
        let day = date(2026, 12, 25);
        let mut all = checks::run(&bad, day);
        let without = cause::diagnose(&bad, &all, day);
        all.extend(out);
        let with = cause::diagnose(&bad, &all, day);
        assert_eq!((with.kind, &with.headline, &with.summary), (without.kind, &without.headline, &without.summary));
        assert_eq!(with.fixes[..without.fixes.len()], without.fixes[..]);
        assert_eq!(checks::tally(&all).total, 24);
    }

    #[test]
    fn without_a_key_it_says_what_is_missing() {
        let p = PageFacts { url: "https://x.test/".into(), visit: Visit::Loaded, facts: FactSet::default() };
        let out = run(&Facts { site: FactSet::default(), pages: vec![p] });
        assert!(out.iter().all(|r| r.status == Status::NotChecked && r.value.contains("Google key")));
    }
}
