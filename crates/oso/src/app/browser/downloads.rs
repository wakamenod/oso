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
//! - This run's downloads are kept, at most [`MOST_KEPT`], for `*Downloads*` ([`list`]) and the
//!   badge a page's line says, `↓N P%` ([`badge`], ADR 0313, section 11).

use std::path::{Path, PathBuf};

use oso_browser::{DownloadState, PageId};
use oso_core::buffer::PageDownloads;
use oso_core::display_map::cell::is_invisible;
use oso_platform::privacy::{PrivateDir, STATE_DIR_VARIABLE};

use super::super::{App, UserEvent, Waker};
use super::Told;
use super::names::host_of;

/// The most bytes of a downloaded file's name.
const MOST_NAME: usize = 200;
/// The most numbers tried for a free name.
const MOST_TRIES: u32 = 10_000;
/// The most downloads of this run kept: past it, the oldest that ended goes.
const MOST_KEPT: usize = 100;

pub(super) mod list;

/// How a download of this run goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Run {
    /// Under way: the bytes received, of `total` when its size is known.
    Going {
        received: u64,
        total: Option<u64>,
    },
    /// Done, `bytes` long.
    Done {
        bytes: u64,
    },
    Cancelled,
    Interrupted,
}

/// A download of this run, from when oso gave it a place.
#[derive(Clone, Debug)]
pub(super) struct Download {
    pub(super) id: u32,
    /// Its file's name, which a site suggested, made safe.
    pub(super) name: String,
    pub(super) host: String,
    /// The directory, as the echo area names it.
    shown_dir: String,
    /// Where it goes.
    pub(super) path: PathBuf,
    pub(super) run: Run,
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
                    .filter(|download| matches!(download.run, Run::Going { .. }))
                    .map(|download| download.name.clone())
                    .collect();
                let host = host_of(&address).unwrap_or_else(|| "a page".into());
                place_off_thread(&self.waker, id, host, suggested, taken);
            }
            DownloadState::Progress { received, total } => {
                if let Some(download) = self.going_download(id) {
                    download.run = Run::Going { received, total };
                }
            }
            DownloadState::Done { bytes, .. } => {
                if let Some(going) = self.end_download(id, Run::Done { bytes }) {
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
                let run = if why == "cancelled" {
                    Run::Cancelled
                } else {
                    Run::Interrupted
                };
                if let Some(going) = self.end_download(id, run) {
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
                keep(
                    &mut self.browser.downloads,
                    Download {
                        id: placed.id,
                        name,
                        host: placed.host,
                        shown_dir,
                        path,
                        run: Run::Going {
                            received: 0,
                            total: None,
                        },
                    },
                );
            }
            Err(why) => {
                cef.refuse_download(placed.id);
                drop(engine);
                self.editor.echo(why);
            }
        }
        self.request_redraw();
    }

    /// The download `id`, while it is under way.
    fn going_download(&mut self, id: u32) -> Option<&mut Download> {
        (self.browser.downloads.iter_mut())
            .find(|download| download.id == id && matches!(download.run, Run::Going { .. }))
    }

    /// The download `id` ended as `run`, if it was under way: what it was.
    fn end_download(&mut self, id: u32, run: Run) -> Option<Download> {
        let download = self.going_download(id)?;
        download.run = run;
        Some(download.clone())
    }

    /// `browser-download-cancel`: the download chosen in `*Downloads*` while it shows, else the
    /// newest under way, is cancelled.
    pub(super) fn cancel_download_asked(&mut self) {
        let chosen = self.chosen_download().or_else(|| {
            (self.browser.downloads.iter().rev())
                .find(|download| matches!(download.run, Run::Going { .. }))
                .map(|download| download.id)
        });
        match chosen {
            Some(id) => self.cancel_download(id),
            None => self.editor.echo("No download is under way"),
        }
    }

    /// Cancels the download `id`, if it is under way; CEF then says it was cancelled.
    pub(super) fn cancel_download(&mut self, id: u32) {
        let Some(name) = (self.browser.downloads.iter())
            .find(|download| download.id == id && matches!(download.run, Run::Going { .. }))
            .map(|download| download.name.clone())
        else {
            return self.editor.echo("That download is not under way");
        };
        let asked = {
            let engine = self.browser.engine.borrow();
            engine
                .cef
                .as_ref()
                .is_some_and(|cef| cef.cancel_download(id))
        };
        if asked {
            self.editor
                .echo_withheld_text(format!("Cancelling the download of {name}…"));
        } else {
            self.editor.echo("That download can no longer be cancelled");
        }
        self.request_redraw();
    }
}

/// Keeps `download` among `downloads`, the oldest that ended going past [`MOST_KEPT`].
pub(super) fn keep(downloads: &mut Vec<Download>, download: Download) {
    downloads.push(download);
    while downloads.len() > MOST_KEPT {
        let Some(at) = (downloads.iter()).position(|old| !matches!(old.run, Run::Going { .. }))
        else {
            break;
        };
        downloads.remove(at);
    }
}

/// What a page's line says of the downloads under way, `↓N P%`: how many, and how far they
/// have come together, by their bytes, while every one's size is known; nothing if none is.
pub(super) fn badge(downloads: &[Download]) -> Option<PageDownloads> {
    let going: Vec<(u64, Option<u64>)> = (downloads.iter())
        .filter_map(|download| match download.run {
            Run::Going { received, total } => Some((received, total)),
            _ => None,
        })
        .collect();
    if going.is_empty() {
        return None;
    }
    let sums = going
        .iter()
        .try_fold((0_u128, 0_u128), |(got, of), &(received, total)| {
            let total = total?;
            Some((
                got + u128::from(received.min(total)),
                of + u128::from(total),
            ))
        });
    let percent = sums
        .filter(|&(_, of)| of > 0)
        .map(|(got, of)| u8::try_from(got * 100 / of).unwrap_or(100));
    Some(PageDownloads {
        count: u32::try_from(going.len()).unwrap_or(u32::MAX),
        percent,
    })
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
    use std::path::PathBuf;

    use oso_core::buffer::PageDownloads;

    use super::{Download, MOST_KEPT, Run, badge, free_name, keep, safe_name, size};

    pub(super) fn download(id: u32, run: Run) -> Download {
        Download {
            id,
            name: format!("file{id}.zip"),
            host: "example.com".into(),
            shown_dir: "~/Downloads".into(),
            path: PathBuf::from(format!("/tmp/d/file{id}.zip")),
            run,
        }
    }

    fn going(received: u64, total: Option<u64>) -> Run {
        Run::Going { received, total }
    }

    #[test]
    fn the_badge_counts_the_running_and_adds_their_bytes() {
        assert_eq!(badge(&[]), None);
        assert_eq!(badge(&[download(1, Run::Done { bytes: 9 })]), None);
        // 25 of 100 and 150 of 300: 175 of 400 together, 43%, where the mean of 25% and 50%
        // would say 37%; the bigger file weighs more.
        let two = [
            download(1, going(25, Some(100))),
            download(2, going(150, Some(300))),
            download(3, Run::Cancelled),
        ];
        assert_eq!(
            badge(&two),
            Some(PageDownloads {
                count: 2,
                percent: Some(43)
            })
        );
        let unknown = [
            download(1, going(25, Some(100))),
            download(2, going(7, None)),
        ];
        assert_eq!(
            badge(&unknown),
            Some(PageDownloads {
                count: 2,
                percent: None
            })
        );
        // A count never drops; a percent never passes 100, even if more came than was said.
        let over = [download(1, going(500, Some(100)))];
        assert_eq!(badge(&over).and_then(|said| said.percent), Some(100));
        let huge = [
            download(1, going(u64::MAX, Some(u64::MAX))),
            download(2, going(0, Some(u64::MAX))),
        ];
        assert_eq!(badge(&huge).and_then(|said| said.percent), Some(50));
        assert_eq!(
            badge(&[download(1, going(0, Some(10)))]).and_then(|said| said.percent),
            Some(0)
        );
    }

    #[test]
    fn past_the_most_kept_the_oldest_ended_goes_but_never_a_running_one() {
        let mut kept = vec![download(0, going(0, None))];
        for id in 1..=u32::try_from(MOST_KEPT).unwrap() {
            keep(&mut kept, download(id, Run::Done { bytes: 1 }));
        }
        assert_eq!(kept.len(), MOST_KEPT);
        assert_eq!(kept[0].id, 0, "the running one stays");
        assert_eq!(kept[1].id, 2, "the oldest ended went");
        let mut all_running: Vec<Download> = Vec::new();
        for id in 0..=u32::try_from(MOST_KEPT).unwrap() {
            keep(&mut all_running, download(id, going(0, None)));
        }
        assert_eq!(all_running.len(), MOST_KEPT + 1);
    }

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
