//! Settings kept between audits: the brand for reports, and where audits are saved.

use base64::Engine;
use etcetera::BaseStrategy;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Brand {
    pub name: Option<String>,
    pub contact: Option<String>,
    /// Written as #rrggbb.
    pub color: Option<String>,
    /// The logo itself, so reports still work when the original file moves.
    pub logo: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub brand: Brand,
}

/// EVERYTHINGWP_HOME puts settings and audits in one folder, for tests and portable use.
fn home_override() -> Option<PathBuf> {
    std::env::var_os("EVERYTHINGWP_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn config_dir() -> Result<PathBuf, String> {
    if let Some(h) = home_override() {
        return Ok(h);
    }
    etcetera::choose_base_strategy()
        .map(|s| s.config_dir().join("everythingwp"))
        .map_err(|_| "Couldn't find your home folder. Set EVERYTHINGWP_HOME to a folder to use.".into())
}

pub fn audits_dir() -> Result<PathBuf, String> {
    if let Some(h) = home_override() {
        return Ok(h.join("audits"));
    }
    etcetera::home_dir()
        .map(|h| h.join("everythingwp-audits"))
        .map_err(|_| "Couldn't find your home folder. Use --out to choose one.".into())
}

pub fn load() -> Result<Config, String> {
    let path = config_dir()?.join("config.toml");
    match std::fs::read_to_string(&path) {
        Ok(t) => toml::from_str(&t)
            .map_err(|_| format!("The settings file {} is damaged. Fix or delete it.", path.display())),
        Err(_) => Ok(Config::default()),
    }
}

pub fn save(config: &Config) -> Result<PathBuf, String> {
    let dir = config_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let path = dir.join("config.toml");
    let text = toml::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save {}: {e}", path.display()))?;
    Ok(path)
}

/// Reads "#ffcc00", "ffcc00" or "#fc0".
pub fn color(text: &str) -> Result<[u8; 3], String> {
    let t = text.trim().trim_start_matches('#');
    let bad = || format!("“{}” isn't a colour code. Write it like #1a6b54.", crate::text::clean(text, 20));
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let long: String = match t.len() {
        3 => t.chars().flat_map(|c| [c, c]).collect(),
        6 => t.into(),
        _ => return Err(bad()),
    };
    let part = |i: usize| u8::from_str_radix(&long[i..i + 2], 16).map_err(|_| bad());
    Ok([part(0)?, part(2)?, part(4)?])
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The contrast between two colours, as WCAG defines it: from 1 to 21.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let light = |c: [u8; 3]| {
        let p = c.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
    };
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Black or white, whichever is easier to read on this colour.
pub fn text_on(c: [u8; 3]) -> [u8; 3] {
    if contrast(c, [0; 3]) >= contrast(c, [255; 3]) { [0; 3] } else { [255; 3] }
}

/// Warns when a brand colour is hard to see on the report's white pages.
pub fn color_warning(c: [u8; 3]) -> Option<String> {
    let on_white = contrast(c, [255; 3]);
    (on_white < 3.0).then(|| {
        format!(
            "{} is pale on a white page (contrast {on_white:.1}, and 3 is the least that's easy to see). The report adds a dark outline and never uses it for text, but a darker shade would look clearer.",
            hex(c)
        )
    })
}

/// Reads a logo and turns it into text that can sit inside the report.
pub fn logo(path: &Path) -> Result<String, String> {
    let raw = std::fs::read(path).map_err(|_| format!("There's no file at {}.", path.display()))?;
    if raw.len() > 500 * 1024 {
        return Err("The logo is over 500 KB. Save a smaller copy, because it goes inside every report.".into());
    }
    let kind = match raw.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ if String::from_utf8_lossy(&raw[..raw.len().min(1000)]).contains("<svg") => "image/svg+xml",
        _ => return Err("The logo must be a PNG, JPEG, WebP or SVG file.".into()),
    };
    Ok(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(raw)))
}

/// Only our own image data may go in the report, even if someone edits the settings file.
pub fn safe_logo(data: &str) -> bool {
    ["png", "jpeg", "webp", "svg+xml"].iter().any(|k| {
        data.strip_prefix(&format!("data:image/{k};base64,"))
            .is_some_and(|d| d.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(color("#fc0").unwrap(), [255, 204, 0]);
        assert!(color("red; }").is_err() && color("#12345").is_err());
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01);
        for c in [[255, 230, 0], [26, 107, 84], [118, 118, 118], [230, 0, 0]] {
            assert!(contrast(c, text_on(c)) >= 4.5, "{c:?}");
        }
        assert!(color_warning([255, 230, 0]).is_some());
        assert!(color_warning([26, 107, 84]).is_none());
    }

    #[test]
    fn a_logo_is_only_ever_image_data() {
        assert!(safe_logo("data:image/png;base64,AAAA=="));
        assert!(!safe_logo("data:text/html;base64,AAAA"));
        assert!(!safe_logo("data:image/png;base64,AA\" onload=\"x"));
        assert!(!safe_logo("https://evil.test/x.png"));
    }
}
