//! Sites whose right answer is known. The report has to give that answer.

use crate::site::{Run, audit, page, send, site, site_that_reads};
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::Duration;

fn wait(ms: u64) {
    sleep(Duration::from_millis(ms));
}

/// Whether this is a visit that asks caches to step aside.
fn skips_cache(path: &str) -> bool {
    path.contains("ewp-check")
}

/// The kind of cause, its headline and its explanation.
fn cause(r: &Run) -> (String, String, String) {
    assert_eq!(r.code(), 0, "{}", String::from_utf8_lossy(&r.out.stdout));
    let v = r.json();
    let word = |k: &str| v["likely_cause"][k].as_str().unwrap_or_default().to_string();
    (word("kind"), word("headline"), word("explanation"))
}

/// Whether a text names a time this long, give or take what a busy computer adds.
fn names_seconds(text: &str, least: f64) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .windows(2)
        .filter(|w| w[1].starts_with("seconds"))
        .filter_map(|w| w[0].parse::<f64>().ok())
        .any(|n| (least..least * 1.6).contains(&n))
}

/// A normal visit takes 50 ms. Visits that skip the cache take these times, in turn.
fn uneven(times: &'static [u64]) -> Run {
    let n = AtomicUsize::new(0);
    let s = site(move |path, c| {
        wait(if skips_cache(path) { times[n.fetch_add(1, Ordering::SeqCst) % times.len()] } else { 50 });
        page(c, "<p>hello</p>");
    });
    audit(&s, "/")
}

#[test]
fn a_page_that_is_mostly_slow_to_build_is_called_slow_even_when_times_jump_around() {
    let (kind, headline, why) = cause(&uneven(&[2600, 1000, 2600, 400, 2700, 4200]));
    assert_eq!(kind, "slow_uncached", "{headline}");
    assert!(why.contains("Those visits ranged from 0.") && names_seconds(&why, 4.2), "{why}");
}

#[test]
fn a_page_that_is_slow_to_build_half_of_the_time_is_not_called_fine() {
    let (kind, headline, why) = cause(&uneven(&[300, 2200, 300, 2200, 300, 2200]));
    assert_eq!(
        (kind.as_str(), headline.as_str()),
        ("unclear", "Building the page is slow on some visits and fast on others")
    );
    assert!(names_seconds(&why, 2.2), "{why}");
}

/// Sends the start of the page at once and the rest in ten pieces.
fn in_pieces(c: &mut TcpStream, total_ms: u64) {
    let piece = "<p>hello</p>".repeat(20);
    let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n", piece.len() * 11);
    let _ = c.write_all(piece.as_bytes());
    for _ in 0..10 {
        wait(total_ms / 10);
        let _ = c.write_all(piece.as_bytes());
    }
}

#[test]
fn a_page_that_starts_fast_but_arrives_slowly_is_not_called_fast() {
    let s = site(|_, c| in_pieces(c, 3500));
    let r = audit(&s, "/");
    let (kind, headline, why) = cause(&r);
    assert_eq!(
        (kind.as_str(), headline.as_str()),
        ("slow_to_arrive", "Your home page starts fast but takes long to finish")
    );
    assert!(names_seconds(&why, 3.5), "{why}");
    assert!(r.json()["problems"].to_string().contains("server-response"));
}

#[test]
fn a_page_that_only_arrives_slowly_without_the_cache_is_noticed_too() {
    let s = site(|path, c| if skips_cache(path) { in_pieces(c, 3000) } else { page(c, "<p>hello</p>") });
    let (kind, headline, why) = cause(&audit(&s, "/"));
    assert_eq!(kind, "slow_uncached", "{headline}");
    assert!(names_seconds(&why, 3.0), "{why}");
}

#[test]
fn a_failed_test_without_the_cache_is_said_in_the_headline() {
    for code in ["500 Oops", "403 Forbidden"] {
        let s = site(move |path, c| {
            if skips_cache(path) {
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Length: 0\r\n\r\n");
            } else {
                page(c, "<p>hello</p>");
            }
        });
        let (kind, headline, why) = cause(&audit(&s, "/"));
        assert_eq!(
            (kind.as_str(), headline.as_str()),
            ("no_speed_problem", "Normal visits are fast, but the test without a cache failed"),
            "{code}"
        );
        assert!(why.contains("didn't answer the visits that skip its cache"), "{why}");
    }
}

fn redirect(c: &mut TcpStream, to: &str, more: &str) {
    let _ = write!(c, "HTTP/1.1 302 Found\r\nLocation: {to}\r\n{more}Content-Length: 0\r\n\r\n");
}

#[test]
fn a_page_that_sets_a_cookie_and_asks_again_opens() {
    let s = site_that_reads(|head, c| {
        if head.to_ascii_lowercase().contains("\r\ncookie: lang=en; seen=1\r\n") {
            page(c, "<p>hello</p>");
        } else {
            let to = head.split(' ').nth(1).unwrap_or("/").to_string();
            redirect(c, &to, "Set-Cookie: lang=en; Path=/\r\nSet-Cookie: seen=1; Path=/; HttpOnly\r\n");
        }
    });
    let r = audit(&s, "/");
    assert_eq!(cause(&r).0, "no_speed_problem");
}

#[test]
fn a_site_without_wordpress_gets_no_wordpress_advice() {
    let s = site(|path, c| {
        if path.contains(".js") {
            return page(c, &"var a=1;".repeat(1000));
        }
        wait(1100);
        page(c, "<head><script src='/a.js'></script></head><p>hello</p>");
    });
    let r = audit(&s, "/");
    assert_eq!(cause(&r).0, "no_page_cache");
    let v = r.json();
    assert!(v["notes"].to_string().contains("no sign of WordPress"));
    let said = ["likely_cause", "fix_first", "unlock_more", "next_step"].map(|k| v[k].to_string()).concat();
    for word in ["plugin", "Site Health", "dashboard", "WordPress"] {
        assert!(!said.contains(word), "{word}: {said}");
    }
    let report = r.file("report.html");
    for word in ["Caching plugins", "WordPress dashboard", "WordPress adds a version"] {
        assert!(!report.contains(word), "{word}");
    }
}

const HEAD: &str = "<head><link rel=stylesheet href=/look.css></head><p>hello</p>";

#[test]
fn a_slow_style_file_that_keeps_the_page_blank_is_the_cause() {
    let s = site(|path, c| {
        if path == "/look.css" {
            wait(2500);
            return send(c, "Content-Type: text/css\r\n", b"p{color:red}");
        }
        page(c, HEAD);
    });
    let r = audit(&s, "/");
    let (kind, headline, why) = cause(&r);
    assert_eq!((kind.as_str(), headline.as_str()), ("held_up", "One slow file keeps your home page blank"));
    assert!(why.contains("look.css") && names_seconds(&why, 2.5), "{why}");
    let v = r.json();
    assert!(v["problems"].to_string().contains("blocking-files"));
    assert!(v["fix_first"].to_string().contains("Speed up the file that keeps the page blank"));
}

#[test]
fn a_slow_style_that_another_style_loads_is_the_cause() {
    let s = site(|path, c| match path {
        // They also load each other, and that must come to an end.
        "/look.css" => send(c, "Content-Type: text/css\r\n", b"@import 'font.css'; @import '/look.css';"),
        "/font.css" => {
            wait(2500);
            send(c, "Content-Type: text/css\r\n", b"@import '/look.css'; p{color:red}");
        }
        _ => page(c, HEAD),
    });
    let r = audit(&s, "/");
    let (kind, _, why) = cause(&r);
    assert_eq!(kind, "held_up");
    assert!(why.contains("the style file font.css, which look.css loads,") && names_seconds(&why, 2.5), "{why}");
}

#[test]
fn a_style_file_that_is_slow_only_once_is_not_blamed() {
    let n = AtomicUsize::new(0);
    let s = site(move |path, c| {
        if path == "/look.css" {
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                wait(2500);
            }
            return send(c, "Content-Type: text/css\r\n", b"p{color:red}");
        }
        page(c, HEAD);
    });
    assert_eq!(cause(&audit(&s, "/")).0, "no_speed_problem");
}

#[test]
fn a_bot_check_with_a_normal_status_is_not_audited_as_the_page() {
    let checks = [
        "<title>One moment, please...</title><h1>Please wait while your request is being verified...</h1><script>var a='wsidchk'</script>",
        "<script src=/aes.js></script><script>document.cookie='__test=1'; location.href='/?i=1';</script>",
    ];
    for check in checks {
        let s = site(move |_, c| page(c, check));
        let v = audit(&s, "/").json();
        assert_eq!(v["likely_cause"]["kind"], "blocked", "{check}");
    }
}

#[test]
fn missing_files_are_named() {
    let s = site(|path, c| {
        if path.starts_with("/gone") {
            // The first file on the page answers last, and is still named first.
            wait(if path == "/gone.js" { 300 } else { 0 });
            let _ = write!(c, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        } else if path.starts_with("/busy") {
            let _ = write!(c, "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n");
        } else {
            page(c, "<script defer src=/gone.js></script><img src=/gone.png><img src=/busy.png><p>hello</p>");
        }
    });
    let r = audit(&s, "/");
    let problems = r.json()["problems"].to_string();
    assert!(problems.contains("2 files: gone.js and gone.png"), "{problems}");
    let report = r.file("report-technical.html");
    assert!(
        report.contains("without 1 file we couldn't measure")
            || report.contains("without 1 file we couldn&#39;t measure")
    );
}

#[test]
fn a_slow_first_visit_is_told_even_when_the_rest_are_fast() {
    let n = AtomicUsize::new(0);
    let s = site(move |_, c| {
        if n.fetch_add(1, Ordering::SeqCst) == 0 {
            wait(2500);
        }
        page(c, "<p>hello</p>");
    });
    let r = audit(&s, "/");
    let (kind, headline, why) = cause(&r);
    assert_eq!(
        (kind.as_str(), headline.as_str()),
        ("no_speed_problem", "The first visit was slow, and the ones after it were fast")
    );
    assert!(names_seconds(&why, 2.5), "{why}");
    assert!(!r.file("report-technical.html").contains("The page is fast without it"));
}

/// A CDN that sends stored files with the short time they had long ago.
#[test]
fn old_copies_in_a_cdn_are_not_blamed_on_the_site() {
    let s = site(|path, c| {
        if path.starts_with("/look.css") {
            let head = if skips_cache(path) {
                "Age: 0\r\nCache-Control: max-age=31536000"
            } else {
                "Age: 900\r\nCache-Control: max-age=86400"
            };
            return send(c, &format!("Content-Type: text/css\r\n{head}\r\n"), b"p{color:red}");
        }
        page(c, HEAD);
    });
    let v = audit(&s, "/").json();
    let said = [&v["problems"], &v["fix_first"]].map(ToString::to_string).concat();
    assert!(said.contains("Clear the files your CDN has stored"), "{said}");
    assert!(!said.contains("Let browsers keep files for longer"), "{said}");
}

#[test]
fn a_php_version_that_the_site_tells_everyone_is_checked() {
    let s = site(|_, c| send(c, "Content-Type: text/html\r\nX-Powered-By: PHP/7.4.33\r\n", b"<p>hello</p>"));
    let v = audit(&s, "/").json();
    assert!(v["problems"].to_string().contains("7.4, no longer supported"), "{v}");
}

#[test]
fn a_video_that_starts_by_itself_is_mentioned() {
    let s = site_that_reads(|head, c| {
        if head.contains("/film.mp4") {
            assert!(head.starts_with("HEAD "), "the video itself is never downloaded");
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: 8074183\r\n\r\n");
        } else {
            page(c, "<video autoplay muted src=/film.mp4></video><p>hello</p>");
        }
    });
    let r = audit(&s, "/");
    assert!(cause(&r).2.contains("One video starts by itself on this page, up to 7.7 MB"), "{}", cause(&r).2);
    assert!(r.file("report-technical.html").contains("film.mp4"));
}
