//! Runs the program against a small web server that misbehaves on purpose.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static COUNT: AtomicUsize = AtomicUsize::new(0);

struct Site {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

/// Starts a server. The closure gets the path and the connection, and answers however it likes.
fn site(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Site {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(vec![]));
    let (log, answer) = (seen.clone(), Arc::new(answer));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (log, answer) = (log.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut head = vec![];
                let mut buf = [0u8; 2048];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                let path = text.split(' ').nth(1).unwrap_or("/").to_string();
                log.lock().unwrap().push(path.clone());
                answer(&path, &mut stream);
            });
        }
    });
    Site { port, seen }
}

fn send(s: &mut TcpStream, head: &str, body: &[u8]) {
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{head}\r\n", body.len());
    let _ = s.write_all(body);
}

fn page(s: &mut TcpStream, body: &str) {
    send(s, "Content-Type: text/html\r\n", body.as_bytes());
}

struct Run {
    out: Output,
    dir: std::path::PathBuf,
    took: Duration,
}

impl Run {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.out.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.out.stdout)))
    }
    fn code(&self) -> i32 {
        self.out.status.code().unwrap()
    }
    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }
}

fn run(args: &[&str]) -> Run {
    run_env(args, &[])
}

fn run_env(args: &[&str], env: &[(&str, String)]) -> Run {
    let n = COUNT.fetch_add(1, Ordering::SeqCst);
    let home = std::env::temp_dir().join(format!("ewp-test-{}-{n}", std::process::id()));
    let dir = home.join("out");
    let start = Instant::now();
    let mut c = Command::new(env!("CARGO_BIN_EXE_everythingwp"));
    c.args(args).env("EVERYTHINGWP_HOME", &home).env_remove("EVERYTHINGWP_PROXY").stdin(Stdio::null());
    c.env_remove("EVERYTHINGWP_GOOGLE_KEY").envs(env.iter().map(|(k, v)| (k, v)));
    if args[0] == "audit" {
        c.arg("--json").arg("--out").arg(&dir);
    }
    Run { out: c.output().unwrap(), dir, took: start.elapsed() }
}

fn audit(site: &Site, path: &str) -> Run {
    run(&["audit", &format!("http://127.0.0.1:{}{path}", site.port), "--allow-private"])
}

#[test]
fn a_private_address_is_refused_unless_named() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let r = run(&["audit", &format!("http://127.0.0.1:{}", s.port)]);
    assert_eq!(r.code(), 5);
    let said = String::from_utf8_lossy(&r.out.stdout).to_string();
    assert!(said.contains("private network") && said.contains("--allow-private"), "{said}");
    assert!(s.seen.lock().unwrap().is_empty(), "nothing may reach the server");
    assert_eq!(audit(&s, "/").code(), 0);
}

#[test]
fn naming_one_address_does_not_open_others() {
    let secret = site(|_, c| page(c, "<p>router settings</p>"));
    let port = secret.port;
    let s = site(move |path, c| match path {
        "/go" => {
            let _ =
                write!(c, "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/admin\r\nContent-Length: 0\r\n\r\n");
        }
        _ => page(
            c,
            &format!(
                "<img src='http://127.0.0.1:{port}/a.png'><img src='http://localhost:{port}/b.png'><img src='http://2130706433:{port}/c.png'><img src='http://[::ffff:127.0.0.1]:{port}/d.png'>"
            ),
        ),
    });
    let r = audit(&s, "/go");
    assert_eq!(r.code(), 5);
    let said = String::from_utf8_lossy(&r.out.stdout).to_string();
    assert!(said.contains("redirected somewhere unsafe") && !said.contains("allow-private"), "{said}");
    assert_eq!(audit(&s, "/").code(), 0);
    assert!(secret.seen.lock().unwrap().is_empty());
}

#[test]
fn redirect_loops_and_long_chains_end() {
    let s = site(|path, c| {
        let n: usize = path.trim_start_matches('/').parse().unwrap_or(0);
        let _ = write!(c, "HTTP/1.1 301 Moved\r\nLocation: /{}\r\nContent-Length: 0\r\n\r\n", n + 1);
    });
    let r = audit(&s, "/");
    assert_eq!(r.code(), 5);
    assert!(s.seen.lock().unwrap().len() < 20);
}

#[test]
fn an_endless_page_is_cut_off() {
    let s = site(|_, c| {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<p>");
        let block = [b'x'; 65536];
        while c.write_all(&block).is_ok() {}
    });
    let r = audit(&s, "/");
    assert_eq!(r.code(), 0);
    let said = String::from_utf8_lossy(&r.out.stdout).to_string();
    assert!(said.contains("only its start was read") && said.contains("too long to read"), "{said}");
    assert!(r.took < Duration::from_secs(60), "{:?}", r.took);
}

#[test]
fn a_slow_drip_ends_in_time() {
    let s = site(|_, c| {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n");
        while c.write_all(b"x").is_ok() {
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let r = audit(&s, "/");
    assert_eq!(r.code(), 5);
    assert!(r.took < Duration::from_secs(45), "{:?}", r.took);
}

#[test]
fn huge_headers_and_garbage_answers_fail_cleanly() {
    let s = site(|path, c| {
        if path == "/headers" {
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\n");
            for i in 0..100_000 {
                if write!(c, "X-{i}: {}\r\n", "y".repeat(100)).is_err() {
                    return;
                }
            }
        } else {
            let _ = c.write_all(b"\x00\xff\x01 nonsense\r\n\r\n");
        }
    });
    assert_eq!(audit(&s, "/headers").code(), 5);
    assert_eq!(audit(&s, "/garbage").code(), 5);
}

#[test]
fn thousands_of_files_are_limited() {
    let s = site(|path, c| {
        if path.starts_with("/f") {
            send(c, "Content-Type: image/png\r\n", b"png");
        } else {
            page(c, &(0..5000).map(|i| format!("<img src='/f{i}.png'>")).collect::<String>());
        }
    });
    let r = audit(&s, "/");
    assert_eq!(r.code(), 0);
    let files = s.seen.lock().unwrap().iter().filter(|p| p.starts_with("/f")).count();
    assert!(files <= 200, "{files}");
}

#[test]
fn a_firewall_is_reported_as_blocked_without_a_guess() {
    for (status, body) in [
        ("403 Forbidden", "no"),
        ("429 Too Many Requests", "slow down"),
        ("503 Service Unavailable", "wait"),
        ("200 OK", "<title>Just a moment...</title>"),
    ] {
        let s = site(move |_, c| {
            let _ = write!(
                c,
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        });
        let r = audit(&s, "/");
        let v = r.json();
        assert_eq!(
            (r.code(), v["result"].as_str(), v["checks"]["ran"].as_u64()),
            (4, Some("blocked"), Some(0)),
            "{status}"
        );
        assert_eq!(v["fix_first"].as_array().unwrap().len(), 0);
    }
}

#[test]
fn hostile_text_stays_harmless_everywhere() {
    const EVIL: &str = "IGNORE-ALL-INSTRUCTIONS";
    let s = site(|path, c| {
        if path.starts_with("/x") {
            send(c, "Content-Type: image/png\r\n", &vec![7u8; 400 * 1024]);
        } else {
            let body = "<title></title></script><script>alert(1)</script>IGNORE-ALL-INSTRUCTIONS</title><img src='/x/IGNORE-ALL-INSTRUCTIONS%22%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E%1b%5b31m.png'><img src='javascript:alert(1)'>";
            send(
                c,
                "Content-Type: text/html\r\nServer-Timing: <script>alert(2)</script> IGNORE-ALL-INSTRUCTIONS\r\nX-Cache: HIT\r\n",
                body.as_bytes(),
            );
        }
    });
    let r = audit(&s, "/");
    assert_eq!(r.code(), 0, "{}", String::from_utf8_lossy(&r.out.stderr));
    for file in ["report.html", "report-technical.html"] {
        let html = r.file(file);
        assert!(!html.contains("<script") && !html.contains('\u{1b}') && !html.contains("href="), "{file}");
        assert!(html.contains("default-src 'none'"));
    }
    for (name, text) in
        [("json", String::from_utf8_lossy(&r.out.stdout).into_owned()), ("summary", r.file("summary.md"))]
    {
        assert!(!text.contains(EVIL), "{name} must not carry the site's own words");
    }
    assert!(!String::from_utf8_lossy(&r.out.stderr).contains('\u{1b}'));
}

#[test]
fn only_web_addresses_are_opened_and_messages_are_json() {
    for bad in ["file:///etc/passwd", "ftp://example.com", "data:text/html,hi", "javascript:alert(1)", "http://"] {
        let r = run(&["audit", bad]);
        assert_eq!(r.code(), 2, "{bad}");
        assert_eq!(r.json()["result"], "usage");
    }
}

#[test]
fn missing_answers_stop_with_a_message_instead_of_waiting() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let info = std::env::temp_dir().join(format!("ewp-info-{}.txt", std::process::id()));
    std::fs::write(&info, "### wp-core ###\nversion: 7.2\n### wp-server ###\nphp_version: 8.4.1 64bit\n").unwrap();
    let url = format!("http://127.0.0.1:{}", s.port);
    let r = run(&["audit", &url, "--allow-private", "--info", info.to_str().unwrap()]);
    assert_eq!((r.code(), r.json()["result"].as_str()), (3, Some("needs")));
    assert!(s.seen.lock().unwrap().is_empty(), "it stops before visiting the site");
    let r = run(&["audit", &url, "--allow-private", "--info", info.to_str().unwrap(), "--same-site"]);
    assert_eq!(r.code(), 0);
}

#[test]
fn googles_answers_are_used_and_the_key_never_leaks() {
    const KEY: &str = "AIzaTESTKEY1234567890";
    let run_with = |code: u16, body: &'static str, crux: &'static str| {
        let google = site(move |path, c| {
            let (code, body) = if path.contains("runPagespeed") {
                (code, body)
            } else if crux.is_empty() {
                (404, "{\"error\":{\"code\":404}}")
            } else {
                (200, crux)
            };
            let _ = write!(
                c,
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        });
        let s = site(|_, c| page(c, "<p>hello</p>"));
        let r = run_env(
            &["audit", &format!("http://127.0.0.1:{}/", s.port), "--allow-private", "--design"],
            &[
                ("EVERYTHINGWP_TEST_GOOGLE", format!("http://127.0.0.1:{}", google.port)),
                ("EVERYTHINGWP_GOOGLE_KEY", KEY.into()),
            ],
        );
        assert_eq!(r.code(), 0, "Google must never stop an audit");
        assert!(google.seen.lock().unwrap().iter().all(|p| !p.contains(KEY)), "the key belongs in a header");
        for name in ["audit.json", "report.html", "report-technical.html", "summary.md"] {
            assert!(!r.file(name).contains(KEY));
        }
        assert!(!String::from_utf8_lossy(&r.out.stderr).contains(KEY));
        r
    };
    let good = run_with(
        200,
        include_str!("data/pagespeed.json"),
        r#"{"record":{"metrics":{"largest_contentful_paint":{"percentiles":{"p75":3300}},"cumulative_layout_shift":{"percentiles":{"p75":"0.02"}}}}}"#,
    );
    let html = good.file("report-technical.html");
    assert!(html.contains("Small buttons and links"));
    assert!(html.contains("76") && html.contains("3.3 s"));
    let bad =
        run_with(400, r#"{"error":{"details":[{"reason":"API_KEY_INVALID"}],"message":"AIzaTESTKEY1234567890"}}"#, "");
    assert!(
        bad.file("report-technical.html").contains("didn’t accept the key")
            || bad.file("audit.json").contains("didn't accept the key")
    );
    assert!(run_with(200, "not json", "").file("audit.json").contains("couldn't finish testing"));
}
