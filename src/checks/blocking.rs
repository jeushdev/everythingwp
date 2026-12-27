//! The scripts and styles that keep a page blank.

use super::{Fix, Group, Out, Status, fix};
use crate::cause;
use crate::facts::*;
use crate::text::{bytes, capital, count, seconds_long};

/// How to stop files from blocking the page. The cause rules give the same advice.
pub fn unblock_how(wordpress: bool) -> &'static str {
    if wordpress {
        "Caching plugins such as WP Rocket, LiteSpeed Cache or Autoptimize can delay scripts and join styles. Turn on one setting at a time and check menus, forms and sliders after each."
    } else {
        "Add “defer” to scripts that can wait, put the styles for the top of the page in the page itself, and load the rest later. Check menus, forms and sliders after each change."
    }
}

pub(super) fn blocking(f: &FactSet, wordpress: bool) -> Option<Out> {
    let scripts = f.get(&BLOCKING_SCRIPTS)? as usize;
    let styles = f.get(&BLOCKING_STYLES)? as usize;
    let mut value = format!(
        "{} and {} load before the page shows",
        count(scripts, "script", "scripts"),
        count(styles, "style file", "style files")
    );
    let files = f.get(&FILES)?;
    let all = files.iter().filter(|x| x.kind == FileKind::Script).count();
    if all > MANY_SCRIPTS {
        value.push_str(&format!(". The page names {all} script files in all"));
    }
    let heavy = files.iter().filter(|x| x.kind == FileKind::Script && x.bytes > HEAVY_SCRIPT).max_by_key(|x| x.bytes);
    if let Some(x) = heavy {
        value.push_str(&format!(". The largest script, {}, is {}", x.name, bytes(x.bytes)));
    }
    let out = if let Some(slow) = held_up(f) {
        value.push_str(&format!(". {}", capital(&slow.took())));
        Out::new(Status::Problem, value).fix(slow_file_fix(&slow, Group::WorthFixing))
    } else if scripts > 0 || styles > 5 {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Stop scripts and styles from holding the page up",
            format!(
                "{} must arrive before anything can appear on screen. We didn't measure how much time this would save.",
                capital(&count(scripts + styles, "file", "files"))
            ),
            unblock_how(wordpress),
            "One to three hours",
        ))
    } else if all > MANY_SCRIPTS || heavy.is_some() {
        Out::new(Status::Info, value)
    } else {
        Out::new(Status::Good, value)
    };
    Some(out.from(f, &BLOCKING_SCRIPTS))
}

/// More script files than this are worth a mention. The number alone doesn't make a page slow.
const MANY_SCRIPTS: usize = 40;
/// A script above this is named. Also only a hint, because we don't measure how long it runs.
const HEAVY_SCRIPT: u64 = 300 * 1024;

impl SlowFile {
    pub fn label(&self) -> String {
        let kind = if self.kind == FileKind::Style { "style file" } else { "script" };
        let from = self.from.as_ref().map(|h| format!(" from {h}")).unwrap_or_default();
        let through = self.through.as_ref().map(|t| format!(", which {t} loads,")).unwrap_or_default();
        format!("the {kind} {}{from}{through}", self.name)
    }
    pub fn took(&self) -> String {
        let (label, ms) = (self.label(), seconds_long(self.ms));
        match (self.arrived, &self.through) {
            (false, _) => format!("{label} hadn't arrived after {ms}"),
            (true, None) => format!("{label} takes {ms}"),
            (true, Some(_)) => format!("{label} arrives {ms} after the page"),
        }
    }
}

/// The one file that keeps the page blank for longer than Google's limit for the first thing on
/// screen. The page's own wait comes first, because only the page tells browsers about the file.
pub fn held_up(f: &FactSet) -> Option<SlowFile> {
    let wait = f.get(&TIMING)?.middle(Sample::page_ms);
    f.get(&SLOW_BLOCKING_FILE).filter(|s| wait + s.ms > cause::PAINT_LIMIT)
}

pub fn slow_file_fix(slow: &SlowFile, group: Group) -> Fix {
    let how = if slow.through.is_some() {
        "Another style file loads it, so browsers only ask for it once that one has arrived. Link to it from the page itself, or keep a copy on your own site. If the page looks right without it, remove it."
    } else if slow.from.is_some() {
        "It comes from another company's server. Remove what needs it, load it after the page has appeared, or keep a copy on your own site. Check the page afterwards."
    } else {
        "Open the file's address in a browser. If it's slow there too, something builds it on every visit, so look for a setting that saves it as a normal file, or ask the host. If the page works without it, load it later or remove it."
    };
    fix(
        group,
        "Speed up the file that keeps the page blank",
        format!("Browsers show nothing until {} has arrived. {}.", slow.label(), capital(&slow.took())),
        how,
        "One to two hours",
    )
}
