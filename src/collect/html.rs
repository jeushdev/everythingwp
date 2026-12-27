//! Reads the files a page names, without running the page.

use super::images;
use crate::facts::FileKind;
use scraper::{ElementRef, Html, Node, Selector};
use std::collections::HashSet;
use url::Url;

/// Files we'll look at for one page. More than this is cut off and reported.
pub const MAX_FILES: usize = 200;

#[derive(Debug, Clone)]
pub struct NamedFile {
    pub url: Url,
    pub kind: FileKind,
    /// A phone may take a smaller file than this one, or none at all.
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
    /// The page sends its visitors on to another address by itself.
    pub sends_on: Option<Url>,
}

#[derive(Debug, Clone)]
pub struct PageImage {
    pub url: Url,
    pub late: bool,
    pub width: Option<u32>,
    /// It's in the page's top bar or called a logo, so it isn't the main content.
    pub logo: bool,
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

    // Such as <meta http-equiv="refresh" content="0; url=/home/">.
    parts.sends_on = doc
        .select(&select("meta[http-equiv][content]"))
        .filter(|m| m.attr("http-equiv").is_some_and(|h| h.trim().eq_ignore_ascii_case("refresh")))
        .filter(|m| !inside_noscript(m))
        .find_map(|m| {
            let (wait, rest) = m.attr("content")?.split_once([';', ','])?;
            let soon = wait.trim().parse::<f64>().is_ok_and(|s| s <= 5.0);
            let rest = rest.trim();
            let address = match rest.get(..3) {
                Some(u) if u.eq_ignore_ascii_case("url") => rest[3..].trim_start().trim_start_matches('='),
                _ => rest,
            };
            link(address.trim().trim_matches(['"', '\''])).filter(|u| soon && u != page)
        });

    let mut found: Vec<NamedFile> = vec![];
    // Until there are words, a picture or a field, browsers have nothing to show, and every script
    // and style on the way there holds the page up.
    let mut shown = false;

    for node in doc.tree.root().descendants() {
        shown = shown
            || match node.value() {
                Node::Text(t) => !t.trim().is_empty(),
                Node::Element(e) => matches!(e.name(), "img" | "svg" | "video" | "canvas" | "input" | "button"),
                _ => false,
            } && !node.ancestors().chain([node]).filter_map(ElementRef::wrap).any(unseen);
        let Some(e) = ElementRef::wrap(node) else { continue };
        if inside_noscript(&e) {
            continue;
        }
        let v = e.value();
        match v.name() {
            "script" => {
                let Some(url) = v.attr("src").and_then(link) else { continue };
                let kind = v.attr("type").unwrap_or("").to_ascii_lowercase();
                // Plugins that delay a script give it a type of their own, so browsers pass it over.
                let runs = matches!(
                    kind.split(';').next().unwrap_or("").trim(),
                    "" | "module"
                        | "text/javascript"
                        | "application/javascript"
                        | "application/x-javascript"
                        | "text/ecmascript"
                        | "application/ecmascript"
                        | "text/jscript"
                );
                if !runs || v.attr("nomodule").is_some() {
                    continue;
                }
                let waits = v.attr("async").is_none() && v.attr("defer").is_none() && kind != "module";
                if waits && !shown {
                    parts.blocking_scripts.push(url.clone());
                }
                found.push(NamedFile { url, kind: FileKind::Script, unsure: false });
            }
            "link" => {
                let rel = v.attr("rel").unwrap_or("").to_ascii_lowercase();
                let rel: Vec<&str> = rel.split_whitespace().collect();
                let Some(url) = v.attr("href").and_then(link) else { continue };
                let media = images::media_matches(v.attr("media").unwrap_or(""));
                let kind = v.attr("type").unwrap_or("").trim().to_ascii_lowercase();
                if rel.contains(&"stylesheet") {
                    if v.attr("disabled").is_some() || !matches!(kind.as_str(), "" | "text/css") {
                        continue;
                    }
                    // Styles for other screens are downloaded too, but the page doesn't wait for them.
                    if !shown && media == Some(true) && !rel.contains(&"alternate") {
                        parts.blocking_styles.push(url.clone());
                    }
                    found.push(NamedFile { url, kind: FileKind::Style, unsure: false });
                } else if rel.contains(&"modulepreload") {
                    found.push(NamedFile { url, kind: FileKind::Script, unsure: false });
                } else if rel.contains(&"preload") && media != Some(false) {
                    let kind = match v.attr("as").unwrap_or("").to_ascii_lowercase().as_str() {
                        "font" => FileKind::Font,
                        "style" => FileKind::Style,
                        "script" => FileKind::Script,
                        "image" => {
                            let set = v.attr("imagesrcset");
                            let Some(choice) = images::choose(v.attr("href"), set, v.attr("imagesizes")) else {
                                continue;
                            };
                            let Some(url) = link(&choice.address) else { continue };
                            let unsure = choice.unsure || media.is_none();
                            found.push(NamedFile { url, kind: FileKind::Image, unsure });
                            continue;
                        }
                        _ => continue,
                    };
                    found.push(NamedFile { url, kind, unsure: false });
                }
            }
            "style" => {
                let media = images::media_matches(v.attr("media").unwrap_or(""));
                if media == Some(false) || !matches!(v.attr("type").unwrap_or("").trim(), "" | "text/css") {
                    continue;
                }
                let text: String = e.text().collect();
                for address in imports(&text) {
                    let Some(url) = link(address) else { continue };
                    if !shown && media == Some(true) {
                        parts.blocking_styles.push(url.clone());
                    }
                    found.push(NamedFile { url, kind: FileKind::Style, unsure: false });
                }
            }
            "img" => {
                let Some((choice, late)) = chosen_image(&e) else { continue };
                let Some(url) = link(&choice.address) else { continue };
                let width = v.attr("width").and_then(|w| w.trim().trim_end_matches("px").parse().ok());
                parts.images.push(PageImage { url: url.clone(), late, width, logo: is_logo(&e) });
                // A late image that the page's styles hide is never downloaded, and only a browser
                // knows which ones are hidden.
                found.push(NamedFile { url, kind: FileKind::Image, unsure: choice.unsure || late });
            }
            "video" => {
                if let Some(url) = v.attr("poster").and_then(link) {
                    found.push(NamedFile { url, kind: FileKind::Image, unsure: false });
                }
                // Browsers decide for themselves how much of a video to load.
                if v.attr("autoplay").is_some()
                    && let Some(url) = video_file(&e).and_then(|a| link(&a))
                {
                    found.push(NamedFile { url, kind: FileKind::Video, unsure: true });
                }
            }
            _ => {}
        }
        // A picture behind an element that styles may hide, so only a browser knows if it's loaded.
        for address in backgrounds(v.attr("style").unwrap_or("")) {
            if let Some(url) = link(address) {
                found.push(NamedFile { url, kind: FileKind::Image, unsure: true });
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

/// Whether an element's own words or picture never show: it's for screen readers, or the page
/// itself hides it.
fn unseen(e: ElementRef) -> bool {
    let v = e.value();
    let style: String = v.attr("style").unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
    let style = style.to_ascii_lowercase();
    matches!(v.name(), "head" | "script" | "style" | "noscript" | "template" | "iframe")
        || v.attr("hidden").is_some()
        || ["display:none", "visibility:hidden"].iter().any(|s| style.contains(s))
        || v.classes().any(|c| ["screen-reader-text", "sr-only", "visually-hidden", "skip-link"].contains(&c))
        || off_screen(&style)
}

/// Whether an inline style, without spaces and in small letters, moves the element far past the
/// screen's left or top edge. "Skip to content" links wait there until someone tabs to them.
fn off_screen(style: &str) -> bool {
    let rules = || style.split(';').filter_map(|r| r.split_once(':'));
    let far = |v: &str| {
        let v = v.trim_end_matches("!important");
        ["px", "em"]
            .iter()
            .any(|unit| v.strip_suffix(unit).and_then(|n| n.parse::<f64>().ok()).is_some_and(|n| n <= -999.0))
    };
    rules().any(|(name, v)| name == "position" && (v.starts_with("absolute") || v.starts_with("fixed")))
        && rules().any(|(name, v)| matches!(name, "left" | "top") && far(v))
}

/// The styles that a style loads with @import. Browsers only accept these rules at the start, and
/// show nothing until all of them have arrived, even the ones for printing or for other screens.
pub fn imports(css: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = css.trim_start_matches('\u{feff}').trim_start();
    let starts = |s: &str, word: &str| s.get(..word.len()).is_some_and(|x| x.eq_ignore_ascii_case(word));
    loop {
        if let Some(comment) = rest.strip_prefix("/*") {
            let Some((_, after)) = comment.split_once("*/") else { break };
            rest = after.trim_start();
        } else if starts(rest, "@charset") || starts(rest, "@layer") {
            // A list of layers ends with a semicolon. A layer with rules in it ends the start.
            let Some(end) = rest.find([';', '{']).filter(|i| rest[*i..].starts_with(';')) else { break };
            rest = rest[end + 1..].trim_start();
        } else if starts(rest, "@import") {
            let Some((address, after)) = import_address(rest[7..].trim_start()) else { break };
            let (terms, after) = after.split_once(';').unwrap_or((after, ""));
            // Only a browser knows whether it meets the condition, and it skips the file otherwise.
            if !terms.to_ascii_lowercase().contains("supports") {
                out.push(address);
            }
            rest = after.trim_start();
        } else {
            break;
        }
    }
    out
}

/// The address in "url(a.css) screen;" or "'a.css' screen;", and what follows it.
fn import_address(s: &str) -> Option<(&str, &str)> {
    let quoted = |s: &'_ str| -> Option<(usize, usize)> {
        let mark = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        Some((1, 1 + s[1..].find(mark)?))
    };
    if s.get(..4).is_some_and(|x| x.eq_ignore_ascii_case("url(")) {
        let inside = s[4..].trim_start();
        if let Some((from, to)) = quoted(inside) {
            return Some((&inside[from..to], inside[to + 1..].trim_start().strip_prefix(')')?));
        }
        let (address, after) = inside.split_once(')')?;
        return Some((address.trim(), after));
    }
    let (from, to) = quoted(s)?;
    Some((&s[from..to], &s[to + 1..]))
}

/// The title of a page, and whether the page has nothing to show and only a script that loads
/// something else, such as a bot check that sends the visitor back once it is satisfied.
pub fn title_and_emptiness(text: &str) -> (String, bool) {
    let doc = Html::parse_document(text);
    let select = |s: &str| Selector::parse(s).expect("fixed selector");
    let title = doc.select(&select("title")).next().map(|t| t.text().collect()).unwrap_or_default();
    // A page that scripts fill in has at least a style, a module or something to look at.
    let real = "a[href], img, svg, video, iframe, link[rel~=stylesheet], link[rel~=preload], link[rel~=modulepreload], link[rel~=manifest], script[type=module]";
    if doc.select(&select(real)).any(|e| !inside_noscript(&e)) {
        return (title, false);
    }
    let hidden = ["script", "style", "noscript", "template", "title"];
    let words: usize = doc
        .tree
        .nodes()
        .filter(|n| !n.ancestors().filter_map(ElementRef::wrap).any(|a| hidden.contains(&a.value().name())))
        .filter_map(|n| n.value().as_text().map(|t| t.split_whitespace().count()))
        .sum();
    let moves = doc.select(&select("script")).any(|s| {
        let code: String = s.text().flat_map(str::chars).filter(|c| !c.is_whitespace()).collect();
        let sets = |what: &str| code.match_indices(what).any(|(at, _)| !code[at + what.len()..].starts_with('='));
        ["location.reload(", "location.replace(", "location.assign(", ".submit("].iter().any(|c| code.contains(c))
            || ["location.href=", "location="].iter().any(|c| sets(c))
    });
    (title, moves && words <= 60)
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
        let known =
            ["", "image/webp", "image/avif", "image/jxl", "image/jpeg", "image/png", "image/gif", "image/svg+xml"];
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

/// The first file of a video that phones can play.
fn video_file(e: &ElementRef) -> Option<String> {
    let playable = |s: &ElementRef| {
        let kind = s.value().attr("type").unwrap_or("").to_ascii_lowercase();
        s.value().name() == "source"
            && ["", "video/mp4", "video/webm"].contains(&kind.split(';').next().unwrap_or("").trim())
    };
    let inside = || e.children().filter_map(ElementRef::wrap).find(playable).and_then(|s| s.value().attr("src"));
    e.value().attr("src").or_else(inside).filter(|s| !s.trim().is_empty()).map(str::to_string)
}

/// Addresses of background pictures in an element's own style.
fn backgrounds(style: &str) -> Vec<&str> {
    let mut out = vec![];
    for (at, _) in style.match_indices("url(") {
        // The part before it, back to the property's name.
        let property = style[..at].rsplit(';').next().unwrap_or("").trim_start().to_ascii_lowercase();
        let Some((address, _)) = style[at + 4..].split_once(')') else { continue };
        let address = address.trim().trim_matches(['"', '\'']);
        if property.starts_with("background") && !address.is_empty() && !address.starts_with("data:") {
            out.push(address);
        }
    }
    out
}

fn is_logo(e: &ElementRef) -> bool {
    let named = |e: &ElementRef| {
        ["class", "id"].iter().filter_map(|a| e.value().attr(a)).any(|v| v.to_ascii_lowercase().contains("logo"))
    };
    let file = e.value().attr("src").unwrap_or("").rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    file.contains("logo")
        || named(e)
        || e.ancestors().filter_map(ElementRef::wrap).take(3).any(|a| named(&a))
        || e.ancestors().filter_map(ElementRef::wrap).any(|a| a.value().name() == "nav")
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
            <body><p>Text</p><script src="/f.js"></script></body>"#,
        );
        assert_eq!(p.blocking_scripts.len(), 1);
        assert_eq!(p.blocking_styles.len(), 1);
        assert_eq!(p.files.len(), 7);
    }

    #[test]
    fn files_in_the_body_hold_the_page_up_until_there_is_something_to_show() {
        let held = |before: &str| {
            let p = page(&format!("<body>{before}<script src=/a.js></script><link rel=stylesheet href=/a.css>"));
            (p.blocking_scripts.len(), p.blocking_styles.len())
        };
        let nothing = [
            "",
            "<div class=loader></div>",
            "<noscript><iframe src=/x></iframe>Text</noscript><script>let a</script><style>p{}</style>",
            "<svg style='visibility: hidden; position: absolute'><filter/></svg>",
            "<a class='skip-link screen-reader-text' href=#main>Skip to content</a>",
            "<div style='display:none'><p>Text</p><img src=/b.png></div><p hidden>Text</p>",
            "<a class=skip-link href=#main>Skip to content</a>",
            "<a style='position:absolute; left:-9999px' href=#main>Skip to content</a>",
            "<div style='Top: -999em !important; position: fixed'><p>Text</p></div>",
        ];
        for before in nothing {
            assert_eq!(held(before), (1, 1), "{before}");
        }
        for before in ["<p>Text</p>", "Text", "<div><img src=/b.png></div>", "<svg></svg>", "<button></button>"] {
            assert_eq!(held(before), (0, 0), "{before}");
        }
        let near =
            ["position:absolute;left:-998px", "position:absolute;left:9999px", "left:-9999px", "position:absolute"];
        for style in near {
            let before = format!("<p style='{style}'>Text</p>");
            assert_eq!(held(&before), (0, 0), "{before}");
        }
    }

    #[test]
    fn styles_that_load_other_styles() {
        assert_eq!(imports("@import url(a.css);\n@import 'b.css' screen;p{}"), ["a.css", "b.css"]);
        // Google's addresses have semicolons in them.
        let fonts = "https://fonts.test/css2?family=A:wght@400;700&display=swap";
        let css = format!("/* Theme */ @charset \"utf-8\"; @layer a, b; @IMPORT url( \"{fonts}\" );");
        assert_eq!(imports(&css), [fonts]);
        assert_eq!(imports(&format!("@import url({fonts});")), [fonts]);
        assert_eq!(imports("@import url('a.css') print;@import \"b.css\";"), ["a.css", "b.css"]);
        let css = "@import 'a.css' layer(base);@import 'b.css' supports(display: grid);@import 'c.css' print";
        assert_eq!(imports(css), ["a.css", "c.css"], "browsers wait for the one for printing too");
        for late in ["p{} @import 'a.css';", "@layer a { p{} } @import 'a.css';", "/* @import 'a.css';", "@import a"] {
            assert!(imports(late).is_empty(), "{late}");
        }
        let p = page("<style>@import '/a.css';</style><p>Text</p><style>@import '/b.css';</style>");
        assert_eq!((p.files.len(), p.blocking_styles.len()), (2, 1));
        let p = page("<style media=print>@import '/a.css';</style><style type=text/less>@import '/b.css';</style>");
        assert_eq!((p.files.len(), p.blocking_styles.len()), (0, 0));
    }

    #[test]
    fn files_fetched_early_are_counted_by_their_kind() {
        let early = |rest: &str| {
            let p = page(&format!("<link rel=preload {rest}>"));
            assert!(p.blocking_scripts.is_empty() && p.blocking_styles.is_empty());
            p.files.into_iter().map(|f| (f.url.path().to_string(), f.kind, f.unsure)).collect::<Vec<_>>()
        };
        let one = |path: &str, kind: FileKind, unsure: bool| vec![(path.to_string(), kind, unsure)];
        assert_eq!(early("as=font href=/a.woff2"), one("/a.woff2", FileKind::Font, false));
        assert_eq!(early("as=style href=/a.css"), one("/a.css", FileKind::Style, false));
        assert_eq!(early("as=script href=/a.js"), one("/a.js", FileKind::Script, false));
        assert_eq!(early("as=image href=/a.jpg"), one("/a.jpg", FileKind::Image, false));
        assert_eq!(early("as=image href=/a.jpg media='(something-new: 1)'"), one("/a.jpg", FileKind::Image, true));
        assert_eq!(early("as=image href=/a.jpg media='(min-width: 900px)'"), []);
        assert_eq!(early("as=fetch href=/a.json"), []);
        assert_eq!(page("<link rel=next href=/2/><link rel=prefetch as=style href=/a.css>").files.len(), 0);
    }

    #[test]
    fn what_browsers_never_open_is_left_out() {
        let p = page("<noscript><script src=/a.js></script></noscript><template><img src=/b.png></template>");
        assert!(p.files.is_empty() && p.blocking_scripts.is_empty());
        assert!(p.looks_like_html && !page("Just words").looks_like_html);
        let p = page("<link rel=stylesheet disabled href=/a.css><link rel=stylesheet type=text/less href=/b.less>");
        assert!(p.files.is_empty());
        let p = page("<link rel='alternate stylesheet' href=/a.css><link rel=stylesheet href=/b.css media=print>");
        assert_eq!((p.files.len(), p.blocking_styles.len()), (2, 0));
    }

    #[test]
    fn a_page_with_only_a_script_that_loads_another_is_noticed() {
        let empty = |html: &str| title_and_emptiness(html).1;
        assert!(empty("<h1>Please wait</h1><form id=f></form><script>document.getElementById('f').submit()</script>"));
        assert!(empty("<script src=/aes.js></script><script>document.cookie='a=1'; location.href = '/?i=1';</script>"));
        assert!(empty("<script>setTimeout(function(){ window.location.reload(); }, 5000)</script>Please wait"));
        let real = [
            "<script>if (location.href == '/a') track()</script><p>Closed today</p>",
            "<div id=root></div><script type=module src=/app.js></script><script>onerror=()=>location.reload()</script>",
            "<p>Our bakery</p><a href=/menu>Menu</a><script>function again(){location.reload()}</script>",
        ];
        for page in real {
            assert!(!empty(page), "{page}");
        }
        assert!(!empty(&format!("<p>{}</p><script>location.reload()</script>", "word ".repeat(100))));
    }

    #[test]
    fn a_page_can_send_people_on() {
        let on = |html: &str| page(html).sends_on.map(|u| u.to_string());
        assert_eq!(on(r#"<meta http-equiv="refresh" content="0; url='/home/'">"#), Some("https://x.test/home/".into()));
        assert_eq!(on(r#"<meta http-equiv="Refresh" content="600">"#), None);
        assert_eq!(on(r#"<meta http-equiv="refresh" content="1;URL=https://x.test/shop/">"#), None, "that's itself");
        assert_eq!(on(r#"<noscript><meta http-equiv="refresh" content="0; url=/basic/"></noscript>"#), None);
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
    fn videos_and_backgrounds_written_in_the_page_are_seen() {
        let p = page(
            r#"<video src=/click.mp4></video><video autoplay src=/a.mp4></video>
            <video autoplay><source type="video/ogg" src=/b.ogv><source type="video/mp4" src=/b.mp4></video>
            <div style="color:red; background-image: url('/back.jpg')"></div><div style="background:url(data:x)"></div>
            <div style="mask: url(/mask.svg)"></div>"#,
        );
        let files: Vec<_> = p.files.iter().map(|f| (f.url.path(), f.kind, f.unsure)).collect();
        let expected = [
            ("/a.mp4", FileKind::Video, true),
            ("/b.mp4", FileKind::Video, true),
            ("/back.jpg", FileKind::Image, true),
        ];
        assert_eq!(files, expected);
    }

    #[test]
    fn a_logo_is_not_the_main_image() {
        let logos = |html: &str| page(html).images.iter().map(|i| i.logo).collect::<Vec<_>>();
        assert_eq!(logos("<img class=custom-logo src=/a.png><a class=site-logo><img src=/b.png></a>"), [true, true]);
        assert_eq!(
            logos("<img src=/uploads/Logo-2.png><nav><img src=/c.png></nav><img src=/hero.jpg>"),
            [true, true, false]
        );
    }

    #[test]
    fn a_phone_gets_its_own_images() {
        let files = |html: &str| -> Vec<(String, bool)> {
            page(html).files.iter().map(|f| (f.url.path().to_string(), f.unsure)).collect()
        };
        let set = r#"srcset="/big.jpg 2000w, /mid.jpg 1100w""#;
        assert_eq!(files(&format!("<img src=/big.jpg {set}>")), [("/mid.jpg".into(), false)]);
        assert_eq!(files("<img src=/a.jpg loading=lazy>"), [("/a.jpg".into(), true)], "it may be hidden");
        assert_eq!(files(&format!("<img src=/big.jpg {set} sizes=auto loading=lazy>")), [("/mid.jpg".into(), true)]);
        assert_eq!(
            files(&format!("<img src=/big.jpg {set} sizes=auto><img src=/mid.jpg>")),
            [("/mid.jpg".into(), false)],
            "a certain use settles it"
        );
        let picture = r#"<picture><source media="(min-width: 800px)" srcset="/wide.jpg"><source type="image/webp" srcset="/a.webp"><img src="/a.jpg"></picture>"#;
        assert_eq!(files(picture), [("/a.webp".into(), false)]);
    }
}
