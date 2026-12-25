//! Google's speed test, and its data from real visitors. Both need the person's own key.
//!
//! The key travels in a header, never in an address, so it can't end up in a log or message.

use crate::facts::*;
use crate::net::{Client, Limits, NetError, Request};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const SOURCE: Source = Source::Google;

fn address(host: &str, path: &str) -> Result<Url, String> {
    // Test builds can point at a stand-in. Released programs only ever talk to Google.
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("EVERYTHINGWP_TEST_GOOGLE") {
        return Url::parse(&format!("{base}{path}")).map_err(|e| e.to_string());
    }
    Url::parse(&format!("https://{host}{path}")).map_err(|e| e.to_string())
}

pub fn client() -> Result<Client, String> {
    #[allow(unused_mut)]
    let mut named = crate::net::guard::Named::default();
    #[cfg(debug_assertions)]
    if let Some(u) = std::env::var("EVERYTHINGWP_TEST_GOOGLE").ok().and_then(|b| Url::parse(&b).ok()) {
        named.add(&u);
    }
    Client::new(named)
}

/// Adds Google's results for one page. A failure is recorded as the reason and never stops the audit.
pub async fn collect(client: &Client, key: &str, page: &Url, desktop: bool, f: &mut FactSet) {
    if let Err(why) = speed_test(client, key, page, desktop, f).await {
        f.miss(&GOOGLE, &why);
    }
    match visitors(client, key, page).await {
        Ok(Some(v)) => f.put(&VISITORS, v, SOURCE),
        Ok(None) => f.put(&NO_VISITOR_DATA, true, SOURCE),
        Err(why) => f.miss(&VISITORS, &why),
    }
}

async fn speed_test(client: &Client, key: &str, page: &Url, desktop: bool, f: &mut FactSet) -> Result<(), String> {
    let mut url = address("www.googleapis.com", "/pagespeedonline/v5/runPagespeed")?;
    url.query_pairs_mut()
        .append_pair("url", page.as_str())
        .append_pair("strategy", if desktop { "DESKTOP" } else { "MOBILE" })
        .append_pair("category", "PERFORMANCE")
        .append_pair("category", "ACCESSIBILITY");
    let request = Request {
        headers: vec![("x-goog-api-key", key.into()), ("accept", "application/json".into())],
        limits: Limits { time: Duration::from_secs(150), body: 40 << 20 },
        ..Request::get(url)
    };
    let r = client.send(request).await.map_err(|e: NetError| format!("Google's speed test didn't answer. {e}"))?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if r.status != 200 {
        return Err(refusal(r.status, &v));
    }
    let g = read_test(&v, desktop).ok_or("Google couldn't finish testing this page.")?;
    if let Some(s) = g.score {
        f.put(&GOOGLE_SCORE, s, SOURCE);
    }
    f.put(&GOOGLE, g, SOURCE);
    Ok(())
}

/// Google's errors in our own words. Google's text can repeat the request, so it isn't shown.
fn refusal(status: u16, v: &Value) -> String {
    let detail = v["error"]["details"].to_string();
    let reason = |r: &str| detail.contains(r);
    if reason("API_KEY_INVALID") {
        "Google didn't accept the key. Check it, then run `everythingwp key set` again.".into()
    } else if reason("SERVICE_DISABLED") || reason("API_KEY_SERVICE_BLOCKED") {
        "The key isn't allowed to use this Google service. Run `everythingwp explain google-key` for the two services it needs.".into()
    } else if status == 429 {
        "The key has reached Google's limit for now. Try again later.".into()
    } else if status == 403 {
        "Google refused the key. Run `everythingwp explain google-key` to check its settings.".into()
    } else if status == 500 || v["lighthouseResult"].is_object() {
        "Google couldn't finish testing this page. That sometimes passes, so try again.".into()
    } else {
        format!("Google's service answered with error code {status}.")
    }
}

pub fn read_test(v: &Value, desktop: bool) -> Option<GoogleTest> {
    let l = &v["lighthouseResult"];
    let audits = &l["audits"];
    let score = l["categories"]["performance"]["score"].as_f64()?;
    let number = |id: &str| audits[id]["numericValue"].as_f64();
    let saves = |id: &str| audits[id]["metricSavings"]["LCP"].as_f64().unwrap_or(0.0);

    // The breakdown was renamed between versions of Google's test.
    let rows = ["lcp-breakdown-insight", "lcp-phases-insight"]
        .iter()
        .find_map(|id| audits[*id]["details"]["items"].as_array()?.iter().find_map(|i| i["items"].as_array()));
    let parts = rows.and_then(|rows| {
        let part = |name: &str| rows.iter().find(|r| r["subpart"] == name).and_then(|r| r["duration"].as_f64());
        Some(MainContentParts {
            server: part("timeToFirstByte")?,
            // A page whose main content is text has no download parts.
            load_delay: part("resourceLoadDelay").unwrap_or(0.0),
            load: part("resourceLoadDuration").unwrap_or(0.0),
            render_delay: part("elementRenderDelay")?,
        })
    });
    // An empty list with a pass means none were found. Anything else means Google didn't say.
    let failing = |id: &str| {
        let a = &audits[id];
        match a["score"].as_f64() {
            Some(s) if s >= 1.0 => Some(0),
            Some(_) => a["details"]["items"].as_array().map(|i| i.len() as u64),
            None if a["scoreDisplayMode"] == "notApplicable" => Some(0),
            None => None,
        }
    };
    let viewport = ["viewport-insight", "viewport"].iter().find_map(|id| audits[*id]["score"].as_f64());
    Some(GoogleTest {
        mobile: !desktop,
        lighthouse: crate::text::clean(l["lighthouseVersion"].as_str().unwrap_or("unknown"), 20),
        score: Some((score * 100.0).round() as u64),
        main_content_ms: number("largest-contentful-paint"),
        first_paint_ms: number("first-contentful-paint"),
        blocking_ms: number("total-blocking-time"),
        shift: number("cumulative-layout-shift"),
        total_bytes: number("total-byte-weight").map(|b| b as u64),
        parts,
        savings: MainContentParts {
            server: saves("document-latency-insight"),
            load_delay: saves("lcp-discovery-insight"),
            load: saves("image-delivery-insight"),
            render_delay: saves("render-blocking-insight"),
        },
        image_savings: number("image-delivery-insight").map(|b| b as u64),
        design: Some(Design {
            low_contrast: failing("color-contrast"),
            small_targets: failing("target-size"),
            fits_phone: viewport.map(|s| s >= 1.0),
        }),
    })
}

/// Data for this page, or for the whole site when the page has too few visitors.
async fn visitors(client: &Client, key: &str, page: &Url) -> Result<Option<VisitorData>, String> {
    for page_level in [true, false] {
        let what = if page_level {
            json!({ "url": page.as_str() })
        } else {
            json!({ "origin": page.origin().ascii_serialization() })
        };
        let mut body = what;
        body["formFactor"] = "PHONE".into();
        let request = Request {
            method: "POST",
            headers: vec![
                ("x-goog-api-key", key.into()),
                ("content-type", "application/json".into()),
                ("accept", "application/json".into()),
            ],
            body: body.to_string().into_bytes(),
            ..Request::get(address("chromeuxreport.googleapis.com", "/v1/records:queryRecord")?)
        };
        let r = client.send(request).await.map_err(|e| format!("Google's visitor data didn't answer. {e}"))?;
        let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
        match r.status {
            200 => {
                if let Some(d) = read_visitors(&v, page_level) {
                    return Ok(Some(d));
                }
            }
            404 => {}
            s => return Err(refusal(s, &v)),
        }
    }
    Ok(None)
}

pub fn read_visitors(v: &Value, page_level: bool) -> Option<VisitorData> {
    let m = &v["record"]["metrics"];
    // Layout shift arrives as text, the times as numbers.
    let p75 = |name: &str| {
        let x = &m[name]["percentiles"]["p75"];
        x.as_f64().or_else(|| x.as_str()?.parse().ok())
    };
    let part = |name: &str| p75(&format!("largest_contentful_paint_image_{name}"));
    let d = VisitorData {
        page_level,
        main_content_ms: p75("largest_contentful_paint"),
        reaction_ms: p75("interaction_to_next_paint"),
        shift: p75("cumulative_layout_shift"),
        parts: part("time_to_first_byte").and_then(|server| {
            Some(MainContentParts {
                server,
                load_delay: part("resource_load_delay")?,
                load: part("resource_load_duration")?,
                render_delay: part("element_render_delay")?,
            })
        }),
    };
    (d.main_content_ms.is_some() || d.reaction_ms.is_some() || d.shift.is_some()).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by running Lighthouse 13.9.1 against the practice site with planted faults.
    const TEST: &str = include_str!("../../tests/data/pagespeed.json");

    #[test]
    fn a_real_lighthouse_result_is_read() {
        let g = read_test(&serde_json::from_str(TEST).unwrap(), false).unwrap();
        assert_eq!(g.score, Some(76));
        assert!(g.main_content_ms.unwrap() > 7000.0 && g.total_bytes.unwrap() > 2_000_000);
        assert!(g.parts.is_some() && g.savings.load > 2000.0);
        let d = g.design.unwrap();
        assert!(d.low_contrast.unwrap() >= 1 && d.small_targets.unwrap() >= 1);
        assert_eq!(d.fits_phone, Some(true));
    }

    #[test]
    fn visitor_data_mixes_text_and_numbers() {
        let v = json!({"record":{"metrics":{"largest_contentful_paint":{"percentiles":{"p75":3100}},"cumulative_layout_shift":{"percentiles":{"p75":"0.07"}}}}});
        let d = read_visitors(&v, true).unwrap();
        assert_eq!((d.main_content_ms, d.shift, d.reaction_ms), (Some(3100.0), Some(0.07), None));
        assert!(read_visitors(&json!({"record":{"metrics":{}}}), true).is_none());
    }

    #[test]
    fn google_errors_are_put_in_our_own_words() {
        let v = json!({"error":{"message":"bad key AIzaSECRET","details":[{"reason":"API_KEY_INVALID"}]}});
        assert!(!refusal(400, &v).contains("AIza"));
        assert!(refusal(429, &json!({})).contains("limit"));
    }
}
