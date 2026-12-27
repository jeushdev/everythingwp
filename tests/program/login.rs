//! The WordPress login handles a password that can do anything on a site. These tests run it in a
//! terminal against a pretend WordPress over HTTPS, and watch where the password goes.

use crate::site::{new_home, page, run, run_env, site};
use crate::terminal::Terminal;
use rustls::pki_types::PrivateKeyDer;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const PASSWORD: &str = "abcd EFGH 1234 ijkl MNOP 5678";
/// "admin:" and the password, the way browsers send them.
const SIGNED: &str = "Basic YWRtaW46YWJjZCBFRkdIIDEyMzQgaWprbCBNTk9QIDU2Nzg=";
const HIDDEN: &str = "The application password";
const ID: &str = "0a1b2c3d-0000-4000-8000-000000000001";

struct Asked {
    method: String,
    path: String,
    signed: Option<String>,
}

struct WordPress {
    port: u16,
    /// The certificate to trust.
    cert: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl WordPress {
    fn address(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }
    fn login(&self) -> Terminal {
        Terminal::start(&["login", &self.address(), "--allow-private"], &[("SSL_CERT_FILE", &self.cert)])
    }
    /// Signs in as a person would, and waits for the end.
    fn sign_in(&self, password: &str) -> (Terminal, u32, String) {
        let mut t = self.login();
        t.answer("Your WordPress username:", "admin");
        t.answer(HIDDEN, password);
        let (code, screen) = t.end();
        assert!(!screen.contains(password), "the password must not be shown");
        (t, code, screen)
    }
    /// Requests that carried a password.
    fn signed(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|a| a.signed.is_some()).map(|a| format!("{} {}", a.method, a.path)).collect()
    }
}

/// A status, extra headers and a JSON body.
type Answer = (u16, String, Value);

fn ok(v: Value) -> Answer {
    (200, String::new(), v)
}

/// Starts a pretend WordPress. The closure may answer first, given the path and whether the right
/// password came with it. Otherwise it answers as WordPress does for an administrator.
fn wordpress(change: impl Fn(&str, bool) -> Option<Answer> + Send + Sync + 'static) -> WordPress {
    let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let home = new_home();
    std::fs::create_dir_all(&home).unwrap();
    let cert = home.join("cert.pem");
    std::fs::write(&cert, made.cert.pem()).unwrap();
    let key = PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    let (config, change) = (Arc::new(config), Arc::new(change));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    std::thread::spawn(move || {
        for tcp in listener.incoming().flatten() {
            let (config, change, log) = (config.clone(), change.clone(), log.clone());
            std::thread::spawn(move || {
                let mut c = StreamOwned::new(ServerConnection::new(config).unwrap(), tcp);
                let mut head = vec![];
                let mut buf = [0u8; 2048];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut buf) {
                        Ok(n @ 1..) => head.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let mut words = head.split(' ');
                let (method, path) = (words.next().unwrap().to_string(), words.next().unwrap().to_string());
                let signed = head.lines().find_map(|l| l.strip_prefix("authorization: ")).map(String::from);
                let right = signed.as_deref() == Some(SIGNED);
                log.lock().unwrap().push(Asked { method, path: path.clone(), signed });
                let (status, more, body) = change(&path, right).unwrap_or_else(|| usual(port, &path, right));
                let body = match body {
                    Value::String(html) => html,
                    v => v.to_string(),
                };
                let kind = if path.starts_with("/wp-json") { "application/json" } else { "text/html" };
                let _ = write!(
                    c,
                    "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}\r\n{body}",
                    body.len()
                );
                c.conn.send_close_notify();
                let _ = c.flush();
            });
        }
    });
    WordPress { port, cert: cert.display().to_string(), asked }
}

/// Sample answers in the shapes that WordPress 6.9 gives.
fn usual(port: u16, path: &str, right: bool) -> Answer {
    let here = format!("https://127.0.0.1:{port}");
    let Some(route) = path.strip_prefix("/wp-json/") else {
        let link = format!("Link: <{here}/wp-json/>; rel=\"https://api.w.org/\"\r\n");
        return (200, link, json!("<p>hello</p>"));
    };
    if route.is_empty() {
        let approve = format!("{here}/wp-admin/authorize-application.php");
        return ok(json!({
            "routes": {},
            "authentication": { "application-passwords": { "endpoints": { "authorization": approve } } }
        }));
    }
    if !right {
        return (401, String::new(), json!({ "code": "incorrect_password" }));
    }
    match route.split('?').next().unwrap() {
        "wp/v2/plugins" => ok(json!([
            { "name": "Shop", "version": "9.1", "status": "active" },
            { "name": "Old slider", "version": "1.0", "status": "inactive" }
        ])),
        "wp/v2/themes" => ok(json!([
            { "name": { "raw": "Bakery child" }, "status": "active", "stylesheet": "child", "template": "bakery" },
            { "name": { "raw": "Bakery" }, "status": "inactive", "stylesheet": "bakery", "template": "bakery" },
            { "name": { "raw": "Spare" }, "status": "inactive", "stylesheet": "spare", "template": "spare" }
        ])),
        "wp-site-health/v1/directory-sizes" => ok(json!({ "database_size": { "raw": 52_428_800 } })),
        "wp-site-health/v1/tests/page-cache" => ok(json!({ "status": "recommended" })),
        "wp-site-health/v1/tests/https-status" => ok(json!({ "status": "good" })),
        "wp-abilities/v1/abilities/core/get-environment-info/run" => {
            ok(json!({ "php_version": "8.3.14 (x64)", "wp_version": "6.9" }))
        }
        "wp/v2/users/me/application-passwords/introspect" => ok(json!({ "uuid": ID })),
        _ => ok(json!({})),
    }
}

fn facts_in(t: &Terminal, w: &WordPress) -> PathBuf {
    t.home.join("audits").join(format!("127.0.0.1-{}", w.port)).join("facts.json")
}

#[test]
fn the_password_is_used_once_then_deleted_and_never_kept() {
    let w = wordpress(|_, _| None);
    let (t, code, screen) = w.sign_in(PASSWORD);
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("was deleted from the website and forgotten here"), "{screen}");
    assert_eq!(
        w.signed().last().unwrap(),
        &format!("DELETE /wp-json/wp/v2/users/me/application-passwords/{ID}"),
        "deleting it is the last thing done with it"
    );

    let path = facts_in(&t, &w);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("abcd") && !saved.contains("YWRtaW4"), "{saved}");
    let facts = &serde_json::from_str::<Value>(&saved).unwrap()["facts"];
    let value = |id: &str| facts["facts"][id]["value"].clone();
    assert_eq!(value("wordpress.plugins_active"), 1, "{saved}");
    assert_eq!(value("wordpress.plugins_inactive"), 1);
    assert_eq!(value("wordpress.themes_inactive"), 1, "the parent of the theme in use counts as used");
    assert_eq!(value("database.bytes"), 52_428_800);
    assert_eq!(value("hosting.php_version"), "8.3.14");

    // The audit that follows uses the file and sends no password.
    let before = w.signed().len();
    let r = run_env(
        &["audit", &w.address(), "--allow-private", "--facts", path.to_str().unwrap()],
        &[("SSL_CERT_FILE", w.cert.clone())],
    );
    assert_eq!(r.code(), 0, "{}", String::from_utf8_lossy(&r.out.stderr));
    assert!(r.json()["problems"].to_string().contains("plugins"));
    assert_eq!(w.signed().len(), before);
    // Facts from one site can't end up in the report of another.
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let other = format!("http://localhost:{}", s.port);
    let r = run(&["audit", &other, "--allow-private", "--facts", path.to_str().unwrap()]);
    assert_ne!(r.code(), 0);
}

#[test]
fn a_wrong_password_is_explained_and_saves_nothing() {
    let w = wordpress(|_, _| None);
    let (t, code, screen) = w.sign_in("my-normal-login");
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("The normal login password doesn't work here."), "{screen}");
    assert!(!facts_in(&t, &w).exists());
}

#[test]
fn the_password_never_follows_a_redirect() {
    let other = wordpress(|_, _| None);
    let to = other.address();
    let w = wordpress(move |path, _| {
        let place = format!("Location: {to}/wp-json/wp/v2/users/me\r\n");
        path.contains("users/me").then(|| (302, place, json!({})))
    });
    let (_, code, screen) = w.sign_in(PASSWORD);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("The password was not sent there."), "{screen}");
    assert!(other.asked.lock().unwrap().is_empty());
}

#[test]
fn the_password_is_not_asked_for_when_the_site_points_somewhere_else() {
    let other = wordpress(|_, _| None);
    let to = other.address();
    let link = wordpress(move |path, _| {
        let place = format!("Link: <{to}/wp-json/>; rel=\"https://api.w.org/\"\r\n");
        (path == "/").then(|| (200, place, json!("<p>hello</p>")))
    });
    let approve = wordpress(|path, _| {
        let page = "https://localhost/wp-admin/authorize-application.php";
        (path == "/wp-json/").then(|| {
            ok(json!({
                "routes": {},
                "authentication": { "application-passwords": { "endpoints": { "authorization": page } } }
            }))
        })
    });
    let off = wordpress(|path, _| (path == "/wp-json/").then(|| ok(json!({ "routes": {}, "authentication": [] }))));
    let not_wordpress = wordpress(|path, _| (path == "/wp-json/").then(|| (404, String::new(), json!("no"))));
    for (w, why) in [
        (&link, "is at a different address, so the password wasn't asked for"),
        (&approve, "approval page is at a different address"),
        (&off, "Application passwords are switched off"),
        (&not_wordpress, "doesn't look like a WordPress site"),
    ] {
        let (code, screen) = w.login().end();
        assert_eq!(code, 3, "{screen}");
        assert!(screen.contains(why) && !screen.contains(HIDDEN), "{screen}");
        assert!(w.signed().is_empty());
    }
    assert!(other.asked.lock().unwrap().is_empty());
}

#[test]
fn plain_http_is_refused_before_anything_is_sent() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let (code, screen) =
        Terminal::start(&["login", &format!("http://127.0.0.1:{}", s.port), "--allow-private"], &[]).end();
    assert_eq!(code, 3);
    assert!(screen.contains("This needs a site with HTTPS"), "{screen}");
    assert!(s.seen.lock().unwrap().is_empty());
}

#[test]
fn an_agent_is_told_that_a_person_has_to_sign_in() {
    let w = wordpress(|_, _| None);
    let r = run_env(&["login", &w.address(), "--allow-private"], &[("SSL_CERT_FILE", w.cert.clone())]);
    assert_eq!(r.code(), 3);
    assert!(String::from_utf8_lossy(&r.out.stderr).contains("a person has to run it in their own terminal"));
    assert!(w.asked.lock().unwrap().is_empty());
}

#[test]
fn a_user_who_isnt_an_administrator_learns_why_nothing_was_saved() {
    let w = wordpress(|path, right| {
        let refused = right && !path.contains("users/me");
        refused.then(|| (403, String::new(), json!({ "code": "rest_forbidden" })))
    });
    let (t, code, screen) = w.sign_in(PASSWORD);
    assert_eq!(code, 3, "{screen}");
    assert!(screen.contains("Use an administrator's username"), "{screen}");
    assert!(screen.contains("was deleted from the website"), "the password goes either way: {screen}");
    assert!(!facts_in(&t, &w).exists());
}

#[test]
fn a_password_that_cant_be_deleted_is_said_plainly() {
    let w = wordpress(|path, _| path.contains("application-passwords/").then(|| (403, String::new(), json!({}))));
    let (_, code, screen) = w.sign_in(PASSWORD);
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("it couldn't be deleted from the website") && screen.contains("revoke"), "{screen}");
}
