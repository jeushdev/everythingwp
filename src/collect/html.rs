//! Reads the files a page names, without running the page.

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
    /// The page offers more than one size, so a phone can download a smaller one.
    pub smaller: bool,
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
                let Some(url) = v.attr("src").and_then(&link) else { continue };
                let kind = v.attr("type").unwrap_or("").to_ascii_lowercase();
                let runs = kind.is_empty() || kind.contains("javascript") || kind == "module";
                if !runs {
                    continue;
                }
                let waits = v.attr("async").is_none() && v.attr("defer").is_none() && kind != "module";
                if waits && in_head(&e) {
                    parts.blocking_scripts.push(url.clone());
                }
                found.push(NamedFile { url, kind: FileKind::Script });
            }
            "link" => {
                let rel = v.attr("rel").unwrap_or("").to_ascii_lowercase();
                let rel: Vec<&str> = rel.split_whitespace().collect();
                let Some(url) = v.attr("href").and_then(&link) else { continue };
                if rel.contains(&"stylesheet") && !rel.contains(&"alternate") {
                    if v.attr("disabled").is_some() {
                        continue;
                    }
                    let media = v.attr("media").unwrap_or("all").trim().to_ascii_lowercase();
                    if in_head(&e) && matches!(media.as_str(), "" | "all" | "screen" | "only screen") {
                        parts.blocking_styles.push(url.clone());
                    }
                    found.push(NamedFile { url, kind: FileKind::Style });
                } else if rel.contains(&"modulepreload") {
                    found.push(NamedFile { url, kind: FileKind::Script });
                } else if rel.contains(&"preload") && v.attr("as") == Some("font") {
                    found.push(NamedFile { url, kind: FileKind::Font });
                }
            }
            "img" => {
                let raw = v.attr("src").filter(|s| !s.trim_start().starts_with("data:") && !s.trim().is_empty());
                let swapped = ["data-src", "data-lazy-src"].iter().find_map(|a| v.attr(a));
                let late = v.attr("loading").is_some_and(|l| l.eq_ignore_ascii_case("lazy"))
                    || (raw.is_none() && swapped.is_some());
                let Some(url) = raw.or(swapped).and_then(&link) else { continue };
                let width = v.attr("width").and_then(|w| w.trim().trim_end_matches("px").parse().ok());
                let sizes = ["srcset", "data-srcset", "data-lazy-srcset"].iter().find_map(|a| v.attr(a));
                // Each size is a file followed by its width, such as "a-300.jpg 300w".
                let smaller = sizes.is_some_and(|s| s.split_whitespace().filter(|w| is_width(w)).count() > 1);
                parts.images.push(PageImage { url: url.clone(), late, width, smaller });
                found.push(NamedFile { url, kind: FileKind::Image });
            }
            _ => {
                if let Some(url) = v.attr("poster").and_then(&link) {
                    found.push(NamedFile { url, kind: FileKind::Image });
                }
            }
        }
    }
    let mut seen = HashSet::new();
    found.retain(|f| f.url != *page && seen.insert(f.url.clone()));
    parts.too_many = found.len().saturating_sub(MAX_FILES);
    found.truncate(MAX_FILES);
    parts.files = found;
    parts
}

fn is_width(word: &str) -> bool {
    let word = word.trim_end_matches(',');
    word.strip_suffix('w').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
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
    fn smaller_sizes_are_seen() {
        let smaller = |srcset: &str| page(&format!(r#"<img src=a.jpg srcset="{srcset}">"#)).images[0].smaller;
        assert!(smaller("a.jpg 1600w, a-300.jpg 300w"));
        assert!(!smaller("a.jpg 1600w"));
        assert!(!smaller("a.jpg 1x, b.jpg 2x"));
        assert!(!page("<img src=a.jpg>").images[0].smaller);
    }
}
