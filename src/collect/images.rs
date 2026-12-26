//! Works out which image file a phone would download, the way a browser does.

/// The screen images are chosen for. Google's own test uses a phone of this width.
const WIDTH: f64 = 412.0;
const HEIGHT: f64 = 823.0;
const SHARPNESS: f64 = 2.625;
/// How reports name that screen.
pub const SCREEN: &str = "a phone 412 pixels wide with a sharp (2.625x) screen";

/// Classes that page builders use to hide something on phones.
const HIDDEN: &[&str] = &["elementor-hidden-mobile", "elementor-hidden-phone", "hidden-mobile", "hide-on-mobile"];

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub address: String,
    /// The page leaves the size to its styles, which aren't read here, so this is an estimate.
    /// The phone usually takes this file or a smaller one.
    pub unsure: bool,
}

struct Candidate {
    address: String,
    /// Pixels in the file for each pixel of the layout.
    density: f64,
}

/// Picks from an image's list of sizes, or its plain address when it has none.
pub fn choose(src: Option<&str>, srcset: Option<&str>, sizes: Option<&str>) -> Option<Choice> {
    let listed = parse(srcset.unwrap_or_default());
    let by_width = listed.iter().any(|(_, d)| d.ends_with('w'));
    let (space, unsure) = if by_width { space(sizes) } else { (WIDTH, false) };
    let mut all: Vec<Candidate> = listed
        .into_iter()
        .filter_map(|(address, d)| {
            let density = match d.strip_suffix('w') {
                Some(w) => w.parse::<f64>().ok()? / space.max(1.0),
                None if by_width => return None,
                None if d.is_empty() => 1.0,
                None => d.strip_suffix('x')?.parse().ok()?,
            };
            (density > 0.0).then_some(Candidate { address, density })
        })
        .collect();
    if !by_width && let Some(src) = src {
        all.push(Candidate { address: src.into(), density: 1.0 });
    }
    all.sort_by(|a, b| a.density.total_cmp(&b.density));
    all.dedup_by(|b, a| a.density == b.density);
    // Chrome takes the smallest file that is sharp enough, or the largest when none is.
    let pick = all.iter().position(|c| c.density >= SHARPNESS).unwrap_or(all.len().saturating_sub(1));
    match all.into_iter().nth(pick) {
        Some(c) => Some(Choice { address: c.address, unsure }),
        None => src.map(|s| Choice { address: s.into(), unsure: false }),
    }
}

/// Addresses and their sizes, such as ("a.jpg", "600w"). An address can hold commas.
fn parse(srcset: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = srcset;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() {
            return out;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (address, after) = rest.split_at(end);
        let bare = address.trim_end_matches(',');
        let size = if bare.len() < address.len() {
            rest = after;
            ""
        } else {
            let end = after.find(',').unwrap_or(after.len());
            rest = &after[end..];
            after[..end].trim()
        };
        if !bare.starts_with("data:") {
            out.push((bare.to_string(), size.to_ascii_lowercase()));
        }
    }
}

/// How wide the image is on the phone, and whether that is only the most it can be.
fn space(sizes: Option<&str>) -> (f64, bool) {
    let mut unsure = false;
    for part in split(sizes.unwrap_or("100vw"), ',') {
        let part = part.trim().to_ascii_lowercase();
        if part.is_empty() {
            continue;
        }
        if part == "auto" {
            unsure = true;
            continue;
        }
        let words = split(&part, ' ');
        let (width, media) = words.split_last().expect("never empty");
        match media_matches(&media.join(" ")) {
            Some(false) => continue,
            Some(true) => {}
            None => {
                unsure = true;
                continue;
            }
        }
        return match length(width) {
            Some(w) => (w, unsure),
            None => (WIDTH, true),
        };
    }
    (WIDTH, unsure)
}

/// Splits outside brackets only.
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0, vec![]);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == at && depth <= 0 => {
                out.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

fn length(text: &str) -> Option<f64> {
    if let Some(sum) = text.strip_prefix("calc(").and_then(|t| t.strip_suffix(')')) {
        let words: Vec<&str> = sum.split_whitespace().collect();
        return match words[..] {
            [a, "-", b] => Some((length(a)? - length(b)?).max(1.0)),
            [a, "+", b] => Some(length(a)? + length(b)?),
            _ => None,
        };
    }
    let number = |unit: &str| text.strip_suffix(unit).and_then(|n| n.parse::<f64>().ok());
    let px = number("px")
        .or_else(|| number("vw").map(|n| n * WIDTH / 100.0))
        .or_else(|| ["dvh", "svh", "lvh", "vh"].iter().find_map(|u| number(u)).map(|n| n * HEIGHT / 100.0))
        .or_else(|| number("rem").or_else(|| number("em")).map(|n| n * 16.0))?;
    (px.is_finite() && px >= 0.0).then_some(px)
}

/// Whether a condition such as "(max-width: 600px)" is true on the phone. None when we can't tell.
pub fn media_matches(media: &str) -> Option<bool> {
    let media = media.trim().to_ascii_lowercase();
    if media.is_empty() {
        return Some(true);
    }
    let mut all = Some(true);
    for part in media.split(" and ") {
        let part = part.trim();
        let one = match part {
            "all" | "screen" | "only screen" => Some(true),
            "print" => Some(false),
            _ => part.strip_prefix('(').and_then(|p| p.strip_suffix(')')).and_then(|p| p.split_once(':')).and_then(
                |(name, value)| match name.trim() {
                    "max-width" => Some(WIDTH <= length(value.trim())?),
                    "min-width" => Some(WIDTH >= length(value.trim())?),
                    "max-aspect-ratio" => Some(WIDTH / HEIGHT <= ratio(value)?),
                    "min-aspect-ratio" => Some(WIDTH / HEIGHT >= ratio(value)?),
                    "orientation" => Some(value.trim() == "portrait"),
                    _ => None,
                },
            ),
        };
        match one {
            Some(false) => return Some(false),
            Some(true) => {}
            None => all = None,
        }
    }
    all
}

/// A shape such as "3/2", or a plain number.
fn ratio(text: &str) -> Option<f64> {
    let (w, h) = text.split_once('/').unwrap_or((text, "1"));
    let shape = w.trim().parse::<f64>().ok()? / h.trim().parse::<f64>().ok()?;
    (shape.is_finite() && shape >= 0.0).then_some(shape)
}

pub fn hides_on_phones(class: &str) -> bool {
    HIDDEN.contains(&class)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(src: &str, srcset: &str, sizes: Option<&str>) -> (String, bool) {
        let c = choose(Some(src), Some(srcset), sizes).unwrap();
        (c.address, c.unsure)
    }

    #[test]
    fn a_phone_takes_the_size_it_needs() {
        let set = "big.jpg 2000w, mid.jpg 1100w, small.jpg 400w";
        // The whole width of the phone needs 1,082 pixels.
        assert_eq!(pick("big.jpg", set, None), ("mid.jpg".into(), false));
        assert_eq!(pick("big.jpg", set, Some("(max-width: 600px) 150px, 1200px")), ("small.jpg".into(), false));
        assert_eq!(pick("big.jpg", set, Some("(min-width: 800px) 150px, 1200px")), ("big.jpg".into(), false));
        assert_eq!(pick("big.jpg", set, Some("calc(100vw - 32px)")), ("mid.jpg".into(), false));
        assert_eq!(pick("big.jpg", "big.jpg 2000w, near.jpg 1080w", None), ("big.jpg".into(), false));
        let tall = "(max-aspect-ratio: 3/2) 150vh, 100vw";
        assert_eq!(pick("big.jpg", set, Some(tall)), ("big.jpg".into(), false));
        assert_eq!(pick("big.jpg", set, Some("(min-aspect-ratio: 3/2) 100vw, 18vh")), ("small.jpg".into(), false));
        assert_eq!(pick("1x.jpg", "2x.jpg 2x, 3x.jpg 3x", None), ("3x.jpg".into(), false));
        assert_eq!(pick("only.jpg", "", None), ("only.jpg".into(), false));
    }

    #[test]
    fn a_size_left_to_the_styles_is_only_the_most_it_can_be() {
        let set = "big.jpg 2000w, mid.jpg 1100w, small.jpg 400w";
        let wordpress = "auto, (max-width: 2000px) 100vw, 2000px";
        assert_eq!(pick("big.jpg", set, Some(wordpress)), ("mid.jpg".into(), true));
        assert_eq!(pick("big.jpg", set, Some("auto")), ("mid.jpg".into(), true));
        assert_eq!(pick("big.jpg", set, Some("min(50vw, 300px)")), ("mid.jpg".into(), true));
    }

    #[test]
    fn odd_lists_are_read_like_a_browser_does() {
        let commas = "https://x.test/w=300,q=80/a.jpg 300w, https://x.test/w=1100,q=80/a.jpg 1100w";
        assert_eq!(pick("a.jpg", commas, None).0, "https://x.test/w=1100,q=80/a.jpg");
        assert_eq!(pick("a.jpg", "data:image/gif;base64,xx 1w", None).0, "a.jpg");
        assert_eq!(pick("a.jpg", "b.jpg nonsense, ,", None).0, "a.jpg");
        assert_eq!(choose(None, None, None), None);
        assert_eq!(pick("a.jpg", "b.jpg 0w, c.jpg -5w, d.jpg NaNw", None).0, "a.jpg");
    }
}
