//! Reads the files a page names, without running the page.

use super::images;
use crate::facts::FileKind;
use scraper::{ElementRef, Html, Selector};
use std::collections::HashSet;
use url::Url;

/// Files we'll look at for one page. More than this is cut off and reported.
pub const MAX_FILES: usize = 200;

#[derive(Debug, Clone)]
pub struct NamedFile {
    pub url: Url,
    pub kind: FileKind,
    /// A phone may take a smaller file than this one.
    pub unsure: bool,
}

#[derive(Debug, Default)]
pub struct PageParts {
    pub files: Vec<NamedFile>,
    pub too_many: usize,
    pub blocking_scripts: Vec<Url>,
    pub blocking_styles: Vec<Url>,
    /// Content images in page order, with whether each is set to load late.
    pub images: Vec<PageImage>,
    pub title: String,
    pub private_page: bool,
    pub looks_like_html: bool,
}

#[derive(Debug, Clone)]
pub struct PageImage {
    pub url: Url,
    pub late: bool,
    pub width: Option<u32>,
}

pub fn read(text: &str, page: &Url) -> PageParts {
    let doc = Html::parse_document(text);
    let mut parts = PageParts { looks_like_html: text.contains('<'), ..Default::default() };
    let select = |s: &str| Selector::parse(s).expect("fixed selector");

    let base = doc
        .select(&select("base[href]"))
        .next()
        .and_then(|b| page.join(b.attr("href")?).ok())
        .unwrap_or_else(|| page.clone());
    let link = |raw: &str| -> Option<Url> {
        let mut u = base.join(raw.trim()).ok()?;
        u.set_fragment(None);
        matches!(u.scheme(), "http" | "https").then_some(u)
    };

    if let Some(t) = doc.select(&select("title")).next() {
        parts.title = t.text().collect();
    }
    if let Some(body) = doc.select(&select("body")).next() {
        let classes: HashSet<&str> = body.value().classes().collect();
        parts.private_page =
            ["woocommerce-cart", "woocommerce-checkout", "woocommerce-account"].iter().any(|c| classes.contains(c));
    }

    let mut found: Vec<NamedFile> = vec![];
    let head = doc.select(&select("head")).next();
    let in_head = |e: &ElementRef| head.is_some_and(|h| e.ancestors().any(|a| a.id() == h.id()));

    for e in doc.select(&select("script[src], link[href], img, video[poster]")) {
        if inside_noscript(&e) {
            continue;
        }
        let v = e.value();
        match v.name() {
            "script" => {
                let Some(url) = v.attr("src").and_then(link) else { continue };
                let kind = v.attr("type").unwrap_or("").to_ascii_lowercase();
                let runs = kind.is_empty() || kind.contains("javascript") || kind == "module";
                if !runs {
                    continue;
                }
                let waits = v.attr("async").is_none() && v.attr("defer").is_none() && kind != "module";
                if waits && in_head(&e) {
                    parts.blocking_scripts.push(url.clone());
                }
                found.push(NamedFile { url, kind: FileKind::Script, unsure: false });
            }
            "link" => {
                let rel = v.attr("rel").unwrap_or("").to_ascii_lowercase();
                let rel: Vec<&str> = rel.split_whitespace().collect();
                let Some(url) = v.attr("href").and_then(link) else { continue };
                if rel.contains(&"stylesheet") && !rel.contains(&"alternate") {
                    if v.attr("disabled").is_some() {
                        continue;
                    }
                    let media = v.attr("media").unwrap_or("all").trim().to_ascii_lowercase();
                    if in_head(&e) && matches!(media.as_str(), "" | "all" | "screen" | "only screen") {
                        parts.blocking_styles.push(url.clone());
                    }
                    found.push(NamedFile { url, kind: FileKind::Style, unsure: false });
                } else if rel.contains(&"modulepreload") {
                    found.push(NamedFile { url, kind: FileKind::Script, unsure: false });
                } else if rel.contains(&"preload") && v.attr("as") == Some("font") {
                    found.push(NamedFile { url, kind: FileKind::Font, unsure: false });
                }
            }
            "img" => {
                let Some((choice, late)) = chosen_image(&e) else { continue };
                if late && hidden_on_phones(&e) {
                    continue;
                }
                let Some(url) = link(&choice.address) else { continue };
                let width = v.attr("width").and_then(|w| w.trim().trim_end_matches("px").parse().ok());
                parts.images.push(PageImage { url: url.clone(), late, width });
                found.push(NamedFile { url, kind: FileKind::Image, unsure: choice.unsure });
            }
            _ => {
                if let Some(url) = v.attr("poster").and_then(link) {
                    found.push(NamedFile { url, kind: FileKind::Image, unsure: false });
                }
            }
        }
    }
    // The same file can be named twice. One certain use settles it.
    let certain: HashSet<Url> = found.iter().filter(|f| !f.unsure).map(|f| f.url.clone()).collect();
    found.iter_mut().for_each(|f| f.unsure = !certain.contains(&f.url));
    let mut seen = HashSet::new();
    found.retain(|f| f.url != *page && seen.insert(f.url.clone()));
    parts.too_many = found.len().saturating_sub(MAX_FILES);
    found.truncate(MAX_FILES);
    parts.files = found;
    parts
}

/// The file a phone would take for an image, and whether the image is set to load late.
fn chosen_image(e: &ElementRef) -> Option<(images::Choice, bool)> {
    let v = e.value();
    let real = |a: &str| v.attr(a).filter(|s| !s.trim_start().starts_with("data:") && !s.trim().is_empty());
    // Plugins that delay images keep the real address in a label of their own.
    let swapped = ["data-src", "data-lazy-src"].iter().find_map(|a| real(a));
    let late = v.attr("loading").is_some_and(|l| l.eq_ignore_ascii_case("lazy")) || swapped.is_some();
    let set = |e: &ElementRef| -> Option<String> {
        ["data-srcset", "data-lazy-srcset", "srcset"].iter().find_map(|a| e.value().attr(a)).map(str::to_string)
    };
    let sizes = |e: &ElementRef| -> Option<String> {
        ["data-sizes", "data-lazy-sizes", "sizes"].iter().find_map(|a| e.value().attr(a)).map(str::to_string)
    };
    // In a <picture>, the first source that fits the screen wins.
    let mut unsure = false;
    let picture = e.parent().and_then(ElementRef::wrap).filter(|p| p.value().name() == "picture");
    for source in picture.iter().flat_map(|p| p.children()).filter_map(ElementRef::wrap) {
        if source.id() == e.id() {
            break;
        }
        let kind = source.value().attr("type").unwrap_or("").to_ascii_lowercase();
        let known = ["", "image/webp", "image/avif", "image/jpeg", "image/png", "image/gif", "image/svg+xml"];
        if source.value().name() != "source" || !known.contains(&kind.as_str()) {
            continue;
        }
        match images::media_matches(source.value().attr("media").unwrap_or("")) {
            Some(true) => {}
            Some(false) => continue,
            None => {
                unsure = true;
                continue;
            }
        }
        if let Some(mut choice) = images::choose(None, set(&source).as_deref(), sizes(&source).as_deref()) {
            choice.unsure |= unsure;
            return Some((choice, late));
        }
    }
    let mut choice = images::choose(swapped.or(real("src")), set(e).as_deref(), sizes(e).as_deref())?;
    choice.unsure |= unsure;
    Some((choice, late))
}

/// Page builders hide parts of a page with these classes, and a late image in one never loads.
fn hidden_on_phones(e: &ElementRef) -> bool {
    std::iter::once(*e)
        .chain(e.ancestors().filter_map(ElementRef::wrap))
        .any(|a| a.value().classes().any(images::hides_on_phones))
}

fn inside_noscript(e: &ElementRef) -> bool {
    e.ancestors().filter_map(ElementRef::wrap).any(|a| matches!(a.value().name(), "noscript" | "template"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str) -> PageParts {
        read(html, &Url::parse("https://x.test/shop/").unwrap())
    }

    #[test]
    fn blocking_files_are_only_those_that_hold_the_page_up() {
        let p = page(
            r#"<head><script src="/a.js"></script><script defer src="/b.js"></script><script async src="c.js"></script>
            <script type="module" src="d.js"></script><script type="application/ld+json" src="e.js"></script>
            <link rel=stylesheet href="/a.css"><link rel=stylesheet media=print href="/p.css"></head>
            <body><script src="/f.js"></script></body>"#,
        );
        assert_eq!(p.blocking_scripts.len(), 1);
        assert_eq!(p.blocking_styles.len(), 1);
        assert_eq!(p.files.len(), 7);
    }

    #[test]
    fn images_keep_their_order_and_odd_links_are_left_out() {
        let p = page(
            r#"<body class="woocommerce-cart"><img src="data:image/gif;base64,x" data-src="big.jpg" width="900">
            <img src="javascript:alert(1)"><img src="//cdn.test/b.jpg" loading=lazy><noscript><img src=n.jpg></noscript>"#,
        );
        assert!(p.private_page);
        let urls: Vec<_> = p.images.iter().map(|i| i.url.as_str()).collect();
        assert_eq!(urls, ["https://x.test/shop/big.jpg", "https://cdn.test/b.jpg"]);
        assert!(p.images[0].late && p.images[1].late);
    }

    #[test]
    fn a_phone_gets_its_own_images() {
        let files = |html: &str| -> Vec<(String, bool)> {
            page(html).files.iter().map(|f| (f.url.path().to_string(), f.unsure)).collect()
        };
        let set = r#"srcset="/big.jpg 2000w, /mid.jpg 1100w""#;
        assert_eq!(files(&format!("<img src=/big.jpg {set}>")), [("/mid.jpg".into(), false)]);
        assert_eq!(files(&format!("<img src=/big.jpg {set} sizes=auto loading=lazy>")), [("/mid.jpg".into(), true)]);
        assert_eq!(
            files(&format!("<img src=/big.jpg {set} sizes=auto><img src=/mid.jpg>")),
            [("/mid.jpg".into(), false)],
            "a certain use settles it"
        );
        let hidden = "<div class='a elementor-hidden-mobile'><p><img src=/big.jpg";
        assert_eq!(files(&format!("{hidden} loading=lazy></div>")), []);
        assert_eq!(
            files(&format!("{hidden}></div>")),
            [("/big.jpg".into(), false)],
            "it still loads when it isn't late"
        );
        let picture = r#"<picture><source media="(min-width: 800px)" srcset="/wide.jpg"><source type="image/webp" srcset="/a.webp"><img src="/a.jpg"></picture>"#;
        assert_eq!(files(picture), [("/a.webp".into(), false)]);
    }
}
