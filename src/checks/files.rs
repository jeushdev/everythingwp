//! The files a page names: their size, compression and how long browsers keep them.

use super::{DAY, Group, Out, Status, fix};
use crate::collect::images;
use crate::facts::*;
use crate::text::{bytes, capital, count, duration, list, number_word};

pub(super) fn compression(f: &FactSet, wordpress: bool) -> Option<Out> {
    let files: Vec<PageFile> = f.get(&FILES)?;
    let own: Vec<&PageFile> = files.iter().filter(|x| x.own && x.could_save.is_some()).collect();
    if own.is_empty() {
        return Some(Out::new(Status::Good, "On").from(f, &FILES));
    }
    let saved: u64 = own.iter().filter_map(|x| x.could_save).sum();
    let value = format!("Missing on {}, which would save {}", count(own.len(), "file", "files"), bytes(saved));
    Some(
        Out::new(Status::Problem, value)
            .fix(fix(
                Group::WorthFixing,
                "Turn on compression",
                format!("Text files are sent at full size. Compressing them would save {} on a first visit.", bytes(saved)),
                if wordpress {
                    "Most hosting panels have a setting for this, often called Gzip or Brotli. Many caching plugins can turn it on too."
                } else {
                    "Most hosting panels have a setting for this, often called Gzip or Brotli."
                },
                "Under an hour",
            ))
            .from(f, &FILES),
    )
}

pub const KEEP_LONGER: &str = "Let browsers keep files for longer";

const TIMELESS: [FileKind; 4] = [FileKind::Style, FileKind::Script, FileKind::Image, FileKind::Font];

pub fn kept_briefly(x: &PageFile) -> bool {
    TIMELESS.contains(&x.kind) && x.keep_seconds.unwrap_or(0) < 30 * DAY
}

/// The site itself says a long time, but a cache in front of it sent an older copy.
fn old_copy(x: &PageFile) -> bool {
    kept_briefly(x) && x.fresh_keep_seconds.is_some_and(|s| s >= 30 * DAY)
}

/// The site's own files that browsers aren't told to keep, and those kept for under 30 days.
pub fn poorly_kept(files: &[PageFile]) -> (Vec<&PageFile>, Vec<&PageFile>) {
    files.iter().filter(|x| x.own && kept_briefly(x) && !old_copy(x)).partition(|x| x.keep_seconds.unwrap_or(0) == 0)
}

pub(super) fn browser_cache(f: &FactSet, wordpress: bool) -> Option<Out> {
    let files: Vec<PageFile> = f.get(&FILES)?;
    let own: Vec<&PageFile> = files.iter().filter(|x| x.own && TIMELESS.contains(&x.kind)).collect();
    if own.is_empty() {
        return Some(Out::new(Status::Good, "The page names no files of its own").from(f, &FILES));
    }
    let (unkept, short) = poorly_kept(&files);
    let longest = short.iter().filter_map(|x| x.keep_seconds).max().map(duration).unwrap_or_default();
    let same = short.iter().all(|x| x.keep_seconds == short[0].keep_seconds);
    let kept = if same { format!("only {longest}") } else { format!("{longest} or less") };
    // Hosts write a year as 365 days, 360 days or 12 months of 30 days.
    let under_year = own.iter().filter(|x| x.keep_seconds.unwrap_or(0) < 360 * DAY).count();
    let how = if wordpress {
        "Set a long browser cache time, ideally a year, for images, styles, scripts and fonts. Most caching plugins and hosting panels can do this. WordPress adds a version number to styles and scripts, so visitors still get new ones after an update. Images have none, so upload a changed image under a new name."
    } else {
        "Set a long browser cache time, ideally a year, for images, styles, scripts and fonts. Most hosting panels can do this. Give a changed file a new name or a version number in its address, so visitors still get the new one."
    };
    let all = count(own.len(), "file", "files");
    let old = own.iter().filter(|x| old_copy(x)).count();
    let out = if !unkept.is_empty() {
        let mut value = format!("Not set on {} of {all}", unkept.len());
        let mut why = format!(
            "{} may be downloaded or checked again on later visits, because the site doesn't tell browsers to keep them.",
            capital(&count(unkept.len(), "file", "files"))
        );
        if !short.is_empty() {
            value.push_str(&format!(", and {kept} on {}", short.len()));
            why.push_str(&format!(" Browsers keep {} more for {kept}.", short.len()));
        }
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Let browsers keep images, styles and scripts",
            why,
            how,
            "Under an hour",
        ))
    } else if !short.is_empty() {
        Out::new(Status::Problem, format!("On, but {kept} on {} of {all}", short.len())).fix(fix(
            Group::WorthFixing,
            KEEP_LONGER,
            format!(
                "Browsers keep {} for {kept}. People who come back later than that must download or check them again.",
                count(short.len(), "file", "files")
            ),
            how,
            "Under an hour",
        ))
    } else if old > 0 {
        let cdn = f.get(&CACHE).and_then(|c| c.cdn).unwrap_or_else(|| "the CDN".into());
        Out::new(Status::Problem, format!("On, but {cdn} still sends old copies of {old} of {all}, with a shorter time"))
            .fix(fix(
                Group::WorthFixing,
                "Clear the files your CDN has stored",
                format!(
                    "The site tells browsers to keep its files for long enough, but {cdn} still sends copies of {} from before that setting. We saw that by asking for fresh ones.",
                    count(old, "file", "files")
                ),
                "Open the CDN's page in the hosting panel, or the CDN's own website, and clear its whole cache once. Nothing on the site needs to change.",
                "A few minutes",
            ))
    } else if under_year > 0 {
        Out::new(
            Status::Info,
            format!("On, but shorter than the recommended year for {}", count(under_year, "file", "files")),
        )
    } else {
        Out::new(Status::Good, "On")
    };
    Some(out.from(f, &FILES))
}

pub(super) fn page_size(f: &FactSet) -> Option<Out> {
    let total = f.get(&PAGE_BYTES)?;
    let skipped = f.get(&FILES_SKIPPED).unwrap_or(0) as usize;
    let certain = certain_bytes(f)?;
    let mut value = if certain < total { format!("About {}", bytes(total)) } else { bytes(total) };
    if skipped > 0 {
        value.push_str(&format!(", without {} we couldn't measure", count(skipped, "file", "files")));
    }
    let video = own_start_videos(f);
    let videos = if video.is_some() { "other videos" } else { "videos" };
    value.push_str(&format!(", without {videos}, embeds and what styles or scripts load"));
    if let Some((what, size)) = &video {
        value.push_str(&format!(". {}, up to {} of that", capital(what), bytes(*size)));
    }
    let cut = f.get(&PAGE_CUT) == Some(true);
    if cut {
        value = format!("Over {}. The page itself was too long to read to the end", bytes(total));
    }
    let out = if cut {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Find out why the page itself is so long",
            "The page without its images and other files is over 6 MB, so we stopped reading it. A normal page is under 0.2 MB.",
            "View the page's source. Look for the same block repeated many times, very long lists, or images pasted into the page as text.",
            "One to two hours",
        ))
    } else if certain > 5000 * 1024 {
        Out::new(Status::Problem, value).fix(fix(
            Group::WorthFixing,
            "Make the page lighter",
            format!(
                "The page and the files it names add up to {}. People on slow connections feel this the most.",
                bytes(certain)
            ),
            "Start with the largest images, then remove scripts, fonts and embeds the page doesn't need.",
            "Two to four hours",
        ))
    } else if total > 1600 * 1024 {
        let why = if certain < total { ". Some sizes are estimates" } else { "" };
        Out::new(Status::Info, format!("{value}, target 1.6 MB{why}"))
    } else {
        // This is only a part of what a visitor downloads, so it can't prove that the page is light.
        Out::new(Status::Info, value)
    };
    Some(
        out.note(format!(
            "Images are the ones {} would download, including those further down the page. Videos, embeds, fonts and other files that scripts and styles load aren't included. Google's speed test counts those.",
            images::SCREEN
        ))
        .from(f, &PAGE_BYTES),
    )
}

/// Videos that play without a click, in words, and their size together. Browsers decide how much
/// of a video to load, so this is the most it can be.
pub fn own_start_videos(f: &FactSet) -> Option<(String, u64)> {
    let sizes: Vec<u64> = f.get(&FILES)?.iter().filter(|x| x.kind == FileKind::Video).map(|x| x.bytes).collect();
    let what = match sizes.len() {
        0 => return None,
        1 => "one video starts by itself".into(),
        n => format!("{} videos start by themselves", number_word(n)),
    };
    Some((what, sizes.iter().sum()))
}

/// How many large images a phone downloads for sure, and their size together.
pub fn large_images(f: &FactSet) -> Option<(usize, u64)> {
    Some(count_large(&f.get(&FILES)?, false))
}

fn count_large(files: &[PageFile], unsure: bool) -> (usize, u64) {
    let large: Vec<u64> = files
        .iter()
        .filter(|x| x.kind == FileKind::Image && x.unsure == unsure && x.bytes > LARGE_IMAGE)
        .map(|x| x.bytes)
        .collect();
    (large.len(), large.iter().sum())
}

/// The page's weight without the images whose size on a phone couldn't be worked out.
pub fn certain_bytes(f: &FactSet) -> Option<u64> {
    let unsure: u64 = f.get(&FILES).iter().flatten().filter(|x: &&PageFile| x.unsure).map(|x| x.bytes).sum();
    Some(f.get(&PAGE_BYTES)?.saturating_sub(unsure))
}

/// Said wherever we call the images fine.
const BACKGROUNDS: &str = "Background pictures that style files load weren't checked";

pub(super) fn image_files(f: &FactSet) -> Option<Out> {
    let (large, size) = large_images(f)?;
    let files = f.get(&FILES)?;
    let (maybe, most) = count_large(&files, true);
    let shown = files.iter().filter(|x| x.kind == FileKind::Image).count();
    let guessed = files.iter().filter(|x| x.kind == FileKind::Image && x.unsure).count();
    let late = f.get(&MAIN_IMAGE_LATE).unwrap_or(false);
    // Only a browser knows whether people see that image without scrolling, so this is a hint.
    let hint = "The first big image is set to load late, which is only wrong if people see it without scrolling";
    let out = match (large, late) {
        (0, false) if maybe > 0 => Out::new(
            Status::Info,
            format!(
                "Can't tell. {} may be large, up to {}, but only a browser can tell if phones load them at that size",
                capital(&count(maybe, "image", "images")),
                bytes(most)
            ),
        ),
        (0, false) if guessed > 0 => Out::new(
            Status::Good,
            format!(
                "No large files. {guessed} of {} are estimates, because only a browser can tell which ones a phone loads, and how large. {BACKGROUNDS}",
                count(shown, "image", "images")
            ),
        ),
        (0, false) => Out::new(Status::Good, format!("No large files. {BACKGROUNDS}")),
        (0, true) => Out::new(Status::Info, format!("No large files. {hint}")),
        (n, late) => {
            let files = count(n, "large file", "large files");
            let value =
                if late { format!("{files}, {}. {hint}", bytes(size)) } else { format!("{files}, {}", bytes(size)) };
            let value = match maybe {
                0 => value,
                more => format!("{value}. {} more may be large on some phones", capital(&number_word(more))),
            };
            let total = f.get(&PAGE_BYTES).unwrap_or(size);
            let how = "Save them as WebP or AVIF at the size the page needs, then check them on a phone.";
            let title = if n == 1 {
                "Shrink one large image".into()
            } else {
                format!("Shrink {} large images", number_word(n))
            };
            Out::new(Status::Problem, value).fix(fix(
                Group::WorthFixing,
                &title,
                format!(
                    "{} {} of the {} we counted for a phone. People on slow connections feel this the most.",
                    if n == 1 { "This file is" } else { "These files add up to" },
                    bytes(size),
                    bytes(total)
                ),
                how,
                if n > 10 { "Two to four hours" } else { "One to two hours" },
            ))
        }
    };
    let note = format!("Measured for {}, with the image formats it accepts.", images::SCREEN);
    Some(out.note(note).from(f, &FILES))
}

pub(super) fn missing_files(f: &FactSet) -> Option<Out> {
    let files = f.get(&MISSING_FILES)?;
    let out = if files.is_empty() {
        Out::new(Status::Good, "None")
    } else {
        let n = files.len();
        let mut names: Vec<String> = files.iter().take(5).map(|x| x.name.clone()).collect();
        if n > names.len() {
            names.push(format!("{} more", n - names.len()));
        }
        let names = list(&names);
        let title =
            if n == 1 { "Repair one missing file".into() } else { format!("Repair {} missing files", number_word(n)) };
        Out::new(Status::Problem, format!("{}: {names}", count(n, "file", "files"))).fix(fix(
            Group::WorthFixing,
            &title,
            format!(
                "The page asks for {names}, but the server says {}. Something may look or work wrong, and each one costs a request for nothing.",
                if n == 1 { "it isn't there" } else { "they aren't there" }
            ),
            "Search the page's source for each name to see which theme, plugin or block asks for it. Put the file back, or remove what asks for it.",
            "Under an hour",
        ))
    };
    Some(out.from(f, &MISSING_FILES))
}
