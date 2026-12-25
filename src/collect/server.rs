//! The hosting server, through a script that only reads. The person runs it themselves, or it
//! goes over their own SSH connection.

use crate::facts::*;
use crate::text::{clean, version_parts};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use url::Url;

pub const SCRIPT: &str = include_str!("../../server/everythingwp-server.sh");
const FIRST_LINE: &str = "everythingwp-server ";
const LONGEST_RUN: Duration = Duration::from_secs(120);
const MOST_OUTPUT: u64 = 1 << 20;

/// What the script printed.
#[derive(Debug)]
pub struct ServerRead {
    pub facts: FactSet,
    /// The host in WordPress's own address setting, when the script could read it.
    pub host: Option<String>,
    pub warnings: Vec<String>,
}

pub fn read(text: &str) -> Result<ServerRead, String> {
    // Some servers print a greeting first.
    let mut lines = text.lines().map(str::trim).skip_while(|l| !l.starts_with(FIRST_LINE));
    let first = lines
        .next()
        .ok_or("This isn't what the server script prints. Run the script again and save all of its output.")?;
    if first.strip_prefix(FIRST_LINE) != Some("1") {
        return Err("This came from another version of the server script. Run the script from this version.".into());
    }
    let (mut values, mut notes, mut folders) = (HashMap::new(), vec![], vec![]);
    for line in lines {
        match line.split_once('=') {
            Some(("note", v)) => notes.push(v),
            Some(("folder", v)) => folders.push(clean(v, 200)),
            Some((k, v)) => {
                values.entry(k).or_insert(v);
            }
            None => {}
        }
    }
    match values.get("stop") {
        Some(&"several-sites") => {
            return Err(format!(
                "The server holds more than one WordPress, so name the folder of this one:\n  {}",
                folders.join("\n  ")
            ));
        }
        Some(_) => return Err("There's no WordPress in the folder you named.".into()),
        None => {}
    }
    let mut warnings = vec![];
    if !values.contains_key("end") {
        warnings.push("The server script stopped early, so some server facts are missing.".to_string());
    }

    let number = |k: &str| values.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|n| *n >= 0.0 && *n < 1e13);
    // Larger numbers than any real server has are a broken answer, not a measurement.
    let whole = |k: &str| values.get(k).and_then(|v| v.parse::<u64>().ok()).filter(|n| *n < 10_u64.pow(15));
    let mut f = FactSet::default();
    let s = Source::Server;
    if let (Some(load), Some(cores)) =
        (number("load5").filter(|l| *l < 100_000.0), number("cores").filter(|c| (1.0..10_000.0).contains(c)))
    {
        f.put(&LOAD_PER_CORE, load / cores, s);
    }
    if let (Some(free), Some(total)) = (number("memory_free_kb"), number("memory_total_kb").filter(|t| *t > 0.0)) {
        f.put(&MEMORY_FREE_PERCENT, (free / total * 100.0).min(100.0), s);
    }
    f.miss(&LOAD_PER_CORE, "The hosting doesn't show its load or memory.");
    if let Some(kb) = whole("disk_free_kb") {
        f.put(&DISK_FREE_BYTES, kb.saturating_mul(1024), s);
    }
    if let Some(n) = whole("php_errors") {
        f.put(&PHP_ERRORS, n, s);
        f.put(&PHP_ERRORS_REPEATED, whole("php_errors_repeated").unwrap_or(0), s);
    }
    for (key, name) in [
        (&DB_BYTES, "database_bytes"),
        (&AUTOLOAD_BYTES, "autoload_bytes"),
        (&REVISIONS, "revisions"),
        (&EXPIRED, "expired"),
        (&PLUGINS_ACTIVE, "plugins_active"),
        (&PLUGINS_INACTIVE, "plugins_inactive"),
        (&PLUGINS_OUTDATED, "plugins_outdated"),
        (&THEMES_OUTDATED, "themes_outdated"),
    ] {
        if let Some(n) = whole(name) {
            f.put(key, n, s);
        }
    }
    let version = |k: &str| {
        let parts: Vec<String> = version_parts(values.get(k)?).iter().map(u32::to_string).collect();
        (!parts.is_empty()).then(|| parts.join("."))
    };
    if let Some(v) = version("wp_version") {
        // WordPress's own note about updates only counts if it's about the version that runs now.
        if version("wp_checked").as_ref() == Some(&v)
            && let Some(latest) = values.get("wp_latest")
        {
            f.put(&WP_LATEST, *latest == "yes", s);
        }
        f.put(&WP_VERSION, v, s);
    }
    for note in notes {
        let (why, wordpress) = match note {
            "no-wordpress-found" => (
                "The script didn't find WordPress on the server, so only the server itself was checked. To name its folder, add --ssh-folder, or put the folder after the script's name.",
                true,
            ),
            "no-wp-cli" => ("The server doesn't have WP-CLI, so the script couldn't read the database.", true),
            "no-database" => ("The script couldn't read the database.", true),
            "root" => (
                "The script ran as root and couldn't tell which user owns the site, so it left the database alone. Run it as the site's own user.",
                true,
            ),
            "no-php-log" => {
                f.miss(&PHP_ERRORS, "The script found no PHP error log in the usual places.");
                continue;
            }
            _ => continue,
        };
        warnings.push(why.into());
        if wordpress {
            f.miss(&REVISIONS, why);
        }
    }
    let host = values.get("site").and_then(|u| Url::parse(u).ok()).and_then(|u| u.host_str().map(Into::into));
    Ok(ServerRead { facts: f, host, warnings })
}

/// Sends the script over the computer's own ssh program, in one connection.
pub fn over_ssh(to: &str, folder: Option<&str>, may_ask: bool) -> Result<String, String> {
    if to.is_empty() || to.starts_with('-') || to.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That isn't an SSH name. Use what you type after ssh, such as myclient or user@example.com.".into());
    }
    let mut remote = "sh -s".to_string();
    if let Some(d) = folder {
        if d.chars().any(char::is_control) {
            return Err("That isn't a folder name.".into());
        }
        remote = format!("sh -s -- '{}'", d.replace('\'', r"'\''"));
    }
    let mut c = Command::new("ssh");
    c.args(["-T", "-o", "ConnectTimeout=15"]);
    if !may_ask {
        c.args(["-o", "BatchMode=yes"]);
    }
    c.args(["--", to, &remote]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = c.spawn().map_err(|_| {
        "This computer has no ssh program. Run the script on the server yourself: everythingwp explain server"
            .to_string()
    })?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    std::thread::spawn(move || {
        if let Some(mut i) = input {
            let _ = i.write_all(SCRIPT.replace("\r\n", "\n").as_bytes());
        }
    });
    let reader = std::thread::spawn(move || {
        let mut raw = vec![];
        if let Some(o) = output {
            let _ = o.take(MOST_OUTPUT).read_to_end(&mut raw);
        }
        String::from_utf8_lossy(&raw).into_owned()
    });
    // Time spent typing a passphrase counts too, so a person gets longer.
    let ended = wait(&mut child, if may_ask { LONGEST_RUN * 2 } else { LONGEST_RUN })?;
    let text = reader.join().unwrap_or_default();
    if !ended && !text.contains(FIRST_LINE) {
        return Err(format!(
            "SSH couldn't run the script on {}. Check that `ssh {}` works by itself first.",
            clean(to, 80),
            clean(to, 80)
        ));
    }
    Ok(text)
}

/// True when the program ended well.
fn wait(child: &mut Child, longest: Duration) -> Result<bool, String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) if start.elapsed() < longest => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The server took too long, so the connection was closed.".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "Welcome to the server!\r\neverythingwp-server 1\r\ncores=4\r\nload5=6.0\r\nmemory_total_kb=1000\r\nmemory_free_kb=50\r\ndisk_free_kb=2048\r\nphp_errors=9\r\nphp_errors_repeated=7\r\nwp_version=7.2\r\nsite=https://shop.test/blog\r\nrevisions=120\r\nexpired=3\r\nwp_latest=yes\r\nwp_checked=7.2\r\nend=1\r\n";

    #[test]
    fn a_full_answer_is_read() {
        let r = read(GOOD).unwrap();
        assert_eq!(r.host.as_deref(), Some("shop.test"));
        assert_eq!(r.facts.get(&LOAD_PER_CORE), Some(1.5));
        assert_eq!(r.facts.get(&MEMORY_FREE_PERCENT), Some(5.0));
        assert_eq!(r.facts.get(&DISK_FREE_BYTES), Some(2 << 20));
        assert_eq!((r.facts.get(&REVISIONS), r.facts.get(&WP_LATEST)), (Some(120), Some(true)));
        assert!(r.warnings.is_empty());
        assert_eq!(read(&GOOD.replace("wp_checked=7.2", "wp_checked=7.1")).unwrap().facts.get(&WP_LATEST), None);
    }

    #[test]
    fn odd_answers_are_explained() {
        assert!(read("sh: not found").is_err());
        assert!(read("everythingwp-server 9\nend=1").unwrap_err().contains("another version"));
        let several = read("everythingwp-server 1\nstop=several-sites\nfolder=/a\nfolder=/b\u{1b}[31m").unwrap_err();
        assert!(several.contains("/a\n  /b[31m"));
        let r = read("everythingwp-server 1\ncores=0\nload5=NaN\nnote=no-wp-cli\ndisk_free_kb=-5").unwrap();
        assert!(r.facts.facts.is_empty() && r.facts.why_missing(&REVISIONS).unwrap().contains("WP-CLI"));
        assert!(r.warnings.iter().any(|w| w.contains("stopped early")));
    }

    #[test]
    fn an_ssh_name_can_not_be_an_option() {
        for bad in ["-oProxyCommand=x", "", "a b", "a\nb"] {
            assert!(over_ssh(bad, None, false).unwrap_err().contains("isn't an SSH name"));
        }
    }

    #[test]
    fn the_script_only_reads() {
        // Shell words that change files. Output only ever goes to the screen or /dev/null.
        for line in SCRIPT.lines().filter(|l| !l.trim_start().starts_with('#')) {
            for word in [
                "rm ", "mv ", "cp ", "chmod", "chown", "mkdir", "touch", "sed -i", "tee ", "UPDATE ", "DELETE ",
                "INSERT ",
            ] {
                assert!(!line.contains(word), "{line}");
            }
            let rest = line.replace(">/dev/null", "").replace("2>&1", "").replace("->", "").replace("=>", "");
            assert!(!rest.contains('>'), "{line}");
        }
    }
}
