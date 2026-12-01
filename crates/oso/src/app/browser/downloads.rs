//! A page's downloads (ADR 0206, "Browsing", B4d, Q5): each goes to `~/Downloads`, or to the
//! state directory's `downloads/` while `OSO_STATE_DIR` names one, as in checks, under the name
//! the site suggests made safe, with a number on a name that is taken. oso opens nothing it
//! downloads. The echo area says when one starts and ends, and `*Messages*` that it ended.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - The suggested name is a site's text (T3): path separators become `_`, control, bidi and
//!   invisible characters go, so do a leading `.` and trailing spaces and dots, and it is at
//!   most [`MOST_NAME`] bytes, its extension kept; an empty one is `download`.
//! - The place is chosen on a thread of its own, `oso-download-name`, which looks at the
//!   directory; never on the UI thread. Names of downloads on their way are taken too.
//! - The echo area's lines name the file and are kept from agents; `*Messages*`, which agents
//!   may read, says only the size, the host and the directory.

use std::path::{Path, PathBuf};

use oso_browser::{DownloadState, PageId};
use oso_core::display_map::cell::is_invisible;
use oso_platform::privacy::{PrivateDir, STATE_DIR_VARIABLE};

use super::super::{App, UserEvent, Waker};
use super::Told;
use super::names::host_of;

/// The most bytes of a downloaded file's name.
const MOST_NAME: usize = 200;
/// The most numbers tried for a free name.
const MOST_TRIES: u32 = 10_000;

/// A download oso gave a place to, until it ends.
pub(super) struct Going {
    id: u32,
    name: String,
    host: String,
    /// The directory, as the echo area names it.
    shown_dir: String,
}

/// Where a download thread chose to put a download, or why it could not.
#[derive(Debug)]
pub struct Placed {
    id: u32,
    host: String,
    place: Result<(PathBuf, String), &'static str>,
}

impl App {
    /// CEF told how the page's download `id` goes.
    pub(super) fn page_download(&mut self, _page: PageId, id: u32, state: DownloadState) {
        match state {
            DownloadState::Asked { suggested, address } => {
                let taken: Vec<String> = (self.browser.downloads.iter())
                    .map(|going| going.name.clone())
                    .collect();
                let host = host_of(&address).unwrap_or_else(|| "a page".into());
                place_off_thread(&self.waker, id, host, suggested, taken);
            }
            DownloadState::Progress { .. } => {}
            DownloadState::Done { bytes, .. } => {
                if let Some(going) = self.end_download(id) {
                    let size = size(bytes);
                    self.editor.echo_withheld_text(format!(
                        "Downloaded {} to {} ({size})",
                        going.name, going.shown_dir
                    ));
                    self.editor.note(format!(
                        "Downloaded a file of {size} from {} to {}",
                        going.host, going.shown_dir
                    ));
                }
            }
            DownloadState::Failed(why) => {
                if let Some(going) = self.end_download(id) {
                    self.editor
                        .echo_withheld_text(format!("The download of {} was {why}", going.name));
                    self.editor
                        .note(format!("A download from {} was {why}", going.host));
                }
            }
        }
        self.request_redraw();
    }

    /// The thread chose a place for download `id`, or could not: CEF is told to go on there, or
    /// that it is refused.
    pub(super) fn download_placed(&mut self, placed: Placed) {
        let engine = self.browser.engine.borrow();
        let Some(cef) = &engine.cef else {
            return;
        };
        match placed.place {
            Ok((path, shown_dir)) => {
                cef.download_to(placed.id, &path);
                drop(engine);
                let name = (path.file_name())
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                self.editor
                    .echo_withheld_text(format!("Downloading {name}…"));
                self.browser.downloads.push(Going {
                    id: placed.id,
                    name,
                    host: placed.host,
                    shown_dir,
                });
            }
            Err(why) => {
                cef.refuse_download(placed.id);
                drop(engine);
                self.editor.echo(why);
            }
        }
        self.request_redraw();
    }

    /// Lets the download `id` go, as it ended.
    fn end_download(&mut self, id: u32) -> Option<Going> {
        let at = self
            .browser
            .downloads
            .iter()
            .position(|going| going.id == id)?;
        Some(self.browser.downloads.remove(at))
    }
}

/// Chooses a place for the download `id` on a thread of its own, which tells the UI thread.
fn place_off_thread(waker: &Waker, id: u32, host: String, suggested: String, taken: Vec<String>) {
    let sender = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-download-name".into())
        .spawn(move || {
            let place = directory().and_then(|(dir, shown)| {
                let name = free_name(&safe_name(&suggested), &taken, |name| {
                    dir.join(name).symlink_metadata().is_ok()
                })
                .ok_or("No free name for the download")?;
                Ok((dir.join(name), shown))
            });
            let placed = Placed { id, host, place };
            sender.send(UserEvent::Browser(Told::DownloadPlaced(placed)));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to place a download: {error}");
        let place = Err("The download could not be placed");
        let placed = Placed {
            id,
            host: String::new(),
            place,
        };
        waker.send(UserEvent::Browser(Told::DownloadPlaced(placed)));
    }
}

/// Where downloads go, and how the echo area names it: the state directory's `downloads/`,
/// made private, while `OSO_STATE_DIR` is set, else `~/Downloads`, which must be there.
fn directory() -> Result<(PathBuf, String), &'static str> {
    if std::env::var_os(STATE_DIR_VARIABLE).is_some() {
        let state = oso_platform::privacy::state_dir().ok_or("No state directory for downloads")?;
        let dir = state.join("downloads");
        PrivateDir::open(&dir).map_err(|_| "The state directory's downloads/ cannot be used")?;
        let shown = dir.display().to_string();
        return Ok((dir, shown));
    }
    let home = std::env::var_os("HOME").ok_or("No home directory for downloads")?;
    let dir = Path::new(&home).join("Downloads");
    if !dir.is_dir() {
        return Err("There is no ~/Downloads: the download was refused");
    }
    Ok((dir, "~/Downloads".into()))
}

/// The name a site suggested, made safe to write in a directory: `/`, `\` and `:` as `_`, no
/// control, bidi or invisible character, no leading `.`, no trailing space or `.`, at most
/// [`MOST_NAME`] bytes with its extension kept, and `download` if nothing is left.
pub(super) fn safe_name(suggested: &str) -> String {
    let cleaned: String = suggested
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c))
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "download".into();
    }
    if trimmed.len() <= MOST_NAME {
        return trimmed.to_owned();
    }
    let (stem, extension) = match trimmed.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && extension.len() <= 16 => {
            (stem, Some(extension))
        }
        _ => (trimmed, None),
    };
    let room = MOST_NAME - extension.map_or(0, |extension| extension.len() + 1);
    let mut cut = room.min(stem.len());
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    let stem = stem[..cut].trim_end_matches(['.', ' ']);
    match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => stem.to_owned(),
    }
}

/// `name`, or `name (2).ext` and on, the first that `exists` says is free and `taken` does not
/// hold.
pub(super) fn free_name(
    name: &str,
    taken: &[String],
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    let free = |candidate: &str| !taken.iter().any(|t| t == candidate) && !exists(candidate);
    if free(name) {
        return Some(name.to_owned());
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (2..MOST_TRIES)
        .map(|n| format!("{stem} ({n}){extension}"))
        .find(|candidate| free(candidate))
}

/// `bytes` as people read a size.
pub(super) fn size(bytes: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a size shown to one decimal")]
    let float = bytes as f64;
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KiB", float / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MiB", float / 1_048_576.0),
        _ => format!("{:.1} GiB", float / 1_073_741_824.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{free_name, safe_name, size};

    #[test]
    fn a_site_s_name_is_made_safe() {
        assert_eq!(safe_name("report.pdf"), "report.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("a\u{202e}fdp.exe"), "afdp.exe");
        assert_eq!(safe_name("x\u{0}y\n.txt "), "xy.txt");
        assert_eq!(safe_name(" ... "), "download");
        assert_eq!(safe_name("C:\\a:b"), "C__a_b");
        let long = format!("{}.tar.gz", "a".repeat(300));
        let cut = safe_name(&long);
        assert!(cut.len() <= 200 && cut.ends_with(".gz"), "{cut}");
        let wide = "あ".repeat(100);
        assert!(safe_name(&wide).len() <= 200);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let on_disk = ["a.pdf".to_owned(), "a (2).pdf".to_owned()];
        let exists = |name: &str| on_disk.iter().any(|n| n == name);
        assert_eq!(free_name("b.pdf", &[], exists).as_deref(), Some("b.pdf"));
        assert_eq!(
            free_name("a.pdf", &[], exists).as_deref(),
            Some("a (3).pdf")
        );
        let going = ["a (3).pdf".to_owned()];
        assert_eq!(
            free_name("a.pdf", &going, exists).as_deref(),
            Some("a (4).pdf")
        );
        assert_eq!(
            free_name("noext", &["noext".into()], |_| false).as_deref(),
            Some("noext (2)")
        );
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KiB");
        assert_eq!(size(5 * 1_048_576), "5.0 MiB");
    }
}
