//! Making text from a site safe to show, and writing numbers the way people read them.

/// Cleans text that came from a site: no control codes, no hidden or direction-changing
/// characters, single spaces, and a length limit.
pub fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut count = 0;
    for c in s.chars() {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if c.is_control() || is_hidden(c) {
            continue;
        }
        if count + usize::from(space) >= max {
            out.push('…');
            return out;
        }
        if space {
            out.push(' ');
            count += 1;
            space = false;
        }
        out.push(c);
        count += 1;
    }
    out
}

fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFF0}'..='\u{FFFB}'
        | '\u{E0000}'..='\u{E0FFF}')
}

/// The last part of a file's address, short enough for a table.
pub fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    let name = percent_encoding::percent_decode_str(name).decode_utf8_lossy();
    clean(&name, 60)
}

pub fn seconds(ms: f64) -> String {
    if ms < 95.0 { "under 0.1 s".into() } else { format!("{:.1} s", ms / 1000.0) }
}

pub fn seconds_long(ms: f64) -> String {
    match seconds(ms).as_str() {
        "1.0 s" => "1 second".into(),
        s => format!("{} seconds", s.trim_end_matches(" s")),
    }
}

/// Sizes the way WordPress shows them: 1 KB is 1,024 bytes.
pub fn bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    let f = n as f64;
    if f < KB {
        format!("{n} bytes")
    } else if f < KB * 1000.0 {
        format!("{:.0} KB", f / KB)
    } else if f < KB * KB * 100.0 {
        format!("{:.1} MB", f / KB / KB).replace(".0 MB", " MB")
    } else if f < KB * KB * 1000.0 {
        format!("{:.0} MB", f / KB / KB)
    } else {
        format!("{:.1} GB", f / KB / KB / KB)
    }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A length of time in its largest whole unit, such as "7 days".
pub fn duration(seconds: u64) -> String {
    match seconds {
        s if s < 3600 => count((s / 60).max(1) as usize, "minute", "minutes"),
        s if s < 86_400 => count((s / 3600) as usize, "hour", "hours"),
        s => count((s / 86_400) as usize, "day", "days"),
    }
}

/// Reads a file the person named, up to a size. Never waits on a device that has no end.
pub fn read_file(path: &std::path::Path, most: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let shown = clean(&path.display().to_string(), 200);
    let about = std::fs::metadata(path).map_err(|_| format!("There's no file at {shown}."))?;
    if !about.is_file() {
        return Err(format!("{shown} isn't a normal file."));
    }
    let mut raw = vec![];
    let file = std::fs::File::open(path).map_err(|e| format!("Couldn't read {shown}: {e}"))?;
    file.take(most + 1).read_to_end(&mut raw).map_err(|e| format!("Couldn't read {shown}: {e}"))?;
    if raw.len() as u64 > most {
        return Err(format!("{shown} is over {}, which is too large.", bytes(most)));
    }
    Ok(raw)
}

/// "one, two and three"
pub fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// "8.3.6-1ubuntu" becomes [8, 3, 6].
pub fn version_parts(v: &str) -> Vec<u32> {
    let digits: String =
        v.trim().trim_start_matches('v').chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.split('.').filter_map(|p| p.parse().ok()).collect()
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

pub fn number_word(n: usize) -> String {
    const WORDS: [&str; 11] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_text_loses_control_codes_and_hidden_characters() {
        assert_eq!(clean("\u{1b}[31mred\u{7}\u{202e}  x\n\ty", 80), "[31mred x y");
        assert_eq!((clean("abcdef", 3).as_str(), clean("abc", 3).as_str()), ("abc…", "abc"));
        assert_eq!((clean("a b c", 4).as_str(), clean("a b c", 5).as_str()), ("a b…", "a b c"));
        assert_eq!(clean("tag\u{E0041}s", 9), "tags");
    }

    #[test]
    fn a_file_is_read_up_to_its_limit() {
        let path = std::env::temp_dir().join(format!("ewp-read-{}", std::process::id()));
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_file(&path, 5).unwrap(), b"12345");
        assert!(read_file(&path, 4).unwrap_err().contains("is over 4 bytes"));
        std::fs::remove_file(&path).unwrap();
        assert!(read_file(&path, 5).unwrap_err().starts_with("There's no file at"));
        assert!(read_file(&std::env::temp_dir(), 5).unwrap_err().ends_with("isn't a normal file."));
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(seconds(2449.0), "2.4 s");
        assert_eq!(seconds_long(41.0), "under 0.1 seconds");
        assert_eq!(bytes(4_823_449), "4.6 MB");
        assert_eq!(bytes(900 * 1024), "900 KB");
        assert_eq!((bytes(1023), bytes(2048), bytes(3 << 30)), ("1023 bytes".into(), "2 KB".into(), "3.0 GB".into()));
        assert_eq!(
            (duration(30), duration(3540), duration(7200)),
            ("1 minute".into(), "59 minutes".into(), "2 hours".into())
        );
        assert_eq!((duration(82_800), duration(172_800)), ("23 hours".into(), "2 days".into()));
        assert_eq!(list(&["a".into(), "b".into(), "c".into()]), "a, b and c");
        assert_eq!(version_parts("8.3.6 64bit"), vec![8, 3, 6]);
        assert_eq!(file_name("https://x.test/a/ph%20oto.jpg?v=1"), "ph oto.jpg");
    }
}
