//! The commands that work with saved audits and settings.

use crate::site::{command, new_home, page, send, site};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

/// Runs a command that has to end with this exit code. Gives what it printed.
fn ends(home: &Path, args: &[&str], code: i32) -> String {
    let out = command(home, args).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(code), "{args:?}: {said}");
    said
}

fn audits_of(home: &Path, port: u16) -> Vec<PathBuf> {
    let dir = home.join("audits").join(format!("127.0.0.1-{port}"));
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

#[test]
fn two_audits_are_listed_compared_and_reported_again() {
    let repaired = Arc::new(AtomicBool::new(false));
    let now = repaired.clone();
    let s = site(move |path, c| {
        if path == "/photo.jpg" {
            let size = if now.load(Ordering::SeqCst) { 20 } else { 900 };
            return send(c, "Content-Type: image/jpeg\r\nCache-Control: max-age=31536000\r\n", &vec![7; size * 1024]);
        }
        sleep(Duration::from_millis(if now.load(Ordering::SeqCst) { 50 } else { 1200 }));
        page(c, "<img src='/photo.jpg'><p>hello</p>");
    });
    let home = new_home();
    let address = format!("http://127.0.0.1:{}", s.port);
    let audit = || ends(&home, &["audit", &address, "--allow-private"], 0);

    assert!(ends(&home, &["audits"], 0).contains("There are no saved audits"));
    assert!(audit().contains("Your website rebuilds its home page for every visitor"));
    assert!(ends(&home, &["compare", &address], 3).contains("There is only one saved audit"));
    repaired.store(true, Ordering::SeqCst);
    // Folders are named by the second.
    sleep(Duration::from_millis(1100));
    audit();

    let list = ends(&home, &["audits"], 0);
    let (first, second) = (list.find("rebuilds its home page").unwrap(), list.find("No clear speed problem").unwrap());
    assert!(first < second, "the oldest comes first: {list}");
    assert!(ends(&home, &["audits", "example.com"], 0).contains("There are no saved audits"));

    let all = audits_of(&home, s.port);
    let (before, after) = (all[0].to_str().unwrap(), all[1].to_str().unwrap());
    // The order they are typed in doesn't matter.
    for what in [vec![address.as_str()], vec![before, after], vec![after, before]] {
        let mut args = vec!["compare", "--json", "--client", "Riverside Bakery"];
        args.extend(what);
        let v: Value = serde_json::from_str(&ends(&home, &args, 0)).unwrap();
        assert_eq!(v["result"], "ok");
        assert!(v["headline"].as_str().unwrap().ends_with("got better and nothing got worse"), "{v}");
        assert_eq!(v["speed"][0]["change"], "better", "{v}");
        let images = v["lines"].as_array().unwrap().iter().find(|l| l["check"] == "images").unwrap();
        assert_eq!(images["change"], "better");
        let report = std::fs::read_to_string(v["report"].as_str().unwrap()).unwrap();
        assert!(report.contains("Riverside Bakery"));
        assert!(v["report"].as_str().unwrap().starts_with(after), "it belongs to the later audit");
    }

    // A new brand reaches an old report.
    assert!(!std::fs::read_to_string(all[0].join("report.html")).unwrap().contains("Harbour Web Care"));
    ends(&home, &["brand", "--name", "Harbour Web Care"], 0);
    ends(&home, &["report", before, "--client", "Riverside Bakery"], 0);
    for name in ["report.html", "report-technical.html"] {
        let report = std::fs::read_to_string(all[0].join(name)).unwrap();
        assert!(report.contains("Harbour Web Care") && report.contains("Riverside Bakery"), "{name}");
    }
}

#[test]
fn a_file_that_isnt_an_audit_is_refused_in_words() {
    let home = new_home();
    std::fs::create_dir_all(&home).unwrap();
    let file = |name: &str, text: &str| {
        let path = home.join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    };
    for (path, why) in [
        (home.join("nowhere").display().to_string(), "There's no saved audit at"),
        (file("a.json", "hello"), "isn't a saved audit"),
        (file("b.json", "{}"), "isn't a saved audit"),
        (file("c.json", r#"{"format":1}"#), "is damaged"),
        (file("d.json", r#"{"format":999}"#), "made by a newer everythingwp"),
    ] {
        for command in [vec!["report", &path], vec!["compare", &path, &path]] {
            let said = ends(&home, &command, 2);
            assert!(said.contains(why), "{command:?}: {said}");
        }
    }
}

#[test]
fn a_brand_is_checked_kept_and_cleared() {
    let home = new_home();
    let said = ends(&home, &["brand"], 0);
    assert!(said.contains("Name:    not set"), "{said}");
    std::fs::create_dir_all(&home).unwrap();
    let logo = home.join("logo.svg");
    std::fs::write(&logo, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    let logo = logo.to_str().unwrap();
    let set = ["brand", "--name", "Harbour Web Care", "--contact", "hello@example.com", "--color", "1a6b54"];
    ends(&home, &[&set[..], &["--logo", logo]].concat(), 0);
    let said = ends(&home, &["brand"], 0);
    for part in ["Harbour Web Care", "hello@example.com", "#1a6b54", "Logo:    set"] {
        assert!(said.contains(part), "{said}");
    }
    assert!(ends(&home, &["brand", "--color", "#ffffaa"], 0).contains("Warning"), "white text on it is hard to read");
    ends(&home, &["brand", "--color", "green-ish"], 2);
    let text = home.join("logo.txt");
    std::fs::write(&text, "not a picture").unwrap();
    ends(&home, &["brand", "--logo", text.to_str().unwrap()], 2);
    assert!(ends(&home, &["brand"], 0).contains("Harbour Web Care"), "a refused change leaves the rest alone");
    assert!(ends(&home, &["brand", "--clear"], 0).contains("Name:    not set"));
}

#[test]
fn the_skill_for_agents_is_printed_or_saved_whole() {
    let home = new_home();
    assert!(ends(&home, &["skill"], 0).starts_with("---\nname: everythingwp\n"));
    let to = home.join("skills");
    ends(&home, &["skill", "--to", to.to_str().unwrap()], 0);
    let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/everythingwp");
    for file in ["SKILL.md", "scripts/status.js", "scripts/info.js"] {
        let saved = std::fs::read(to.join("everythingwp").join(file)).unwrap();
        assert_eq!(saved, std::fs::read(skill.join(file)).unwrap(), "{file}");
    }
}

#[test]
fn help_is_there_for_every_kind_of_access() {
    let home = new_home();
    for topic in ["site-health", "login", "google-key", "server", "custom-checks", "exit-codes"] {
        assert!(ends(&home, &["explain", topic], 0).len() > 200, "{topic}");
    }
    assert!(ends(&home, &["server-script"], 0).starts_with("#!/bin/sh"));
    assert!(ends(&home, &["key", "set"], 3).contains("a person has to run it"));
    assert!(ends(&home, &[], 2).contains("name the website"));
}

#[test]
fn a_problem_with_saving_is_found_before_the_first_visit() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let address = format!("http://127.0.0.1:{}", s.port);
    let home = new_home();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("a-file"), "x").unwrap();
    let blocked = home.join("a-file").join("audit");
    ends(&home, &["audit", &address, "--allow-private", "--out", blocked.to_str().unwrap()], 1);
    std::fs::write(home.join("config.toml"), "brand = [").unwrap();
    assert!(ends(&home, &["audit", &address, "--allow-private"], 1).contains("is damaged"));
    assert!(s.seen.lock().unwrap().is_empty(), "the site was visited for nothing");
}

#[test]
fn a_report_made_again_keeps_the_clients_name() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let home = new_home();
    let out = home.join("one");
    let folder = out.to_str().unwrap();
    let address = format!("http://127.0.0.1:{}", s.port);
    ends(&home, &["audit", &address, "--allow-private", "--client", "Riverside Bakery", "--out", folder], 0);
    let named = |name: &str| std::fs::read_to_string(out.join("report.html")).unwrap().contains(name);
    assert!(named("Riverside Bakery"));
    ends(&home, &["report", folder], 0);
    assert!(named("Riverside Bakery"));
    ends(&home, &["report", folder, "--client", "Hill Bakery"], 0);
    assert!(named("Hill Bakery") && !named("Riverside Bakery"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let open_to_others = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o077;
        assert_eq!(open_to_others(&out), 0);
        for file in std::fs::read_dir(&out).unwrap().flatten() {
            assert_eq!(open_to_others(&file.path()), 0, "{:?}", file.path());
        }
    }
}

#[test]
fn audits_with_and_without_www_belong_together() {
    let s = site(|_, c| page(c, "<p>hello</p>"));
    let home = new_home();
    let address = format!("http://127.0.0.1:{}", s.port);
    for (site, day) in [("x.test", "2026-12-01-100000"), ("www.x.test", "2026-12-02-100000")] {
        let out = home.join("audits").join(site).join(day);
        ends(&home, &["audit", &address, "--allow-private", "--out", out.to_str().unwrap()], 0);
        let saved = out.join("audit.json");
        let text = std::fs::read_to_string(&saved).unwrap().replace(&format!("127.0.0.1:{}", s.port), site);
        std::fs::write(&saved, text).unwrap();
    }
    for typed in ["x.test", "www.x.test"] {
        assert!(ends(&home, &["compare", typed], 0).contains("Nothing clearly changed"));
    }
    assert_eq!(ends(&home, &["audits"], 0).matches("audits").count(), 2, "each is listed once");
}
