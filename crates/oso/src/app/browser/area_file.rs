//! The browser area's width, remembered in `oso/browser-area` in the per-user state directory,
//! beside `oso/theme` (ADR 0234, ADR 0089): its share of the frame's columns in
//! ten-thousandths, one number on one line. A thread of its own reads the file once, from the
//! browser's start, and then writes it after each change the person makes, only the newest of
//! what waits, so that the UI thread never waits on it. The read is taken while the area has
//! not shown; one not done when the area first shows leaves 2/5.
//!
//! Must not depend on: the GPU or the window; it reads and writes one file.

use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use oso_core::editor::AreaShare;
use oso_platform::file_meta;
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users};

use super::App;

/// The file's name in its directory.
const FILE: &str = "browser-area";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "browser-area.part";
/// The most the file is read of: a share's digits and a line break, and room to spare.
const MOST_BYTES: u64 = 16;

/// The file's thread: what it read, until taken, and where the person's changes go.
pub(super) struct AreaFile {
    read: Option<Receiver<Option<AreaShare>>>,
    writes: Option<Sender<AreaShare>>,
    /// The share read or handed to the thread last, which the editor's is compared with.
    remembered: AreaShare,
}

impl AreaFile {
    /// Starts the thread over `directory`, or nothing with no directory or no thread.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let mut file = Self {
            read: None,
            writes: None,
            remembered: AreaShare::DEFAULT,
        };
        let Some(directory) = directory else {
            return file;
        };
        let (read_sender, read) = mpsc::channel();
        let (writes, waiting) = mpsc::channel::<AreaShare>();
        let spawned = thread::Builder::new()
            .name("oso-browser-area".into())
            .spawn(move || {
                let _ = read_sender.send(read_share(&directory));
                while let Ok(mut share) = waiting.recv() {
                    while let Ok(newer) = waiting.try_recv() {
                        share = newer;
                    }
                    if let Err(e) = write_share(&directory, share) {
                        log::warn!("could not remember the browser area's width: {e}");
                    }
                }
            });
        match spawned {
            Ok(_) => {
                file.read = Some(read);
                file.writes = Some(writes);
            }
            Err(e) => log::warn!("the browser area's width will not be remembered: {e}"),
        }
        file
    }
}

impl App {
    /// Takes the width the file remembered, if its read is done and the area had not shown
    /// with another; a read not done by the time the area shows is dropped (ADR 0234).
    pub(super) fn take_area_share(&mut self) {
        let file = &mut self.browser.area_file;
        let Some(read) = &file.read else {
            return;
        };
        match read.try_recv() {
            Ok(share) => {
                file.read = None;
                if let Some(share) = share
                    && self.editor.area_share() == file.remembered
                {
                    file.remembered = share;
                    self.editor.set_area_share(share);
                }
            }
            Err(TryRecvError::Empty) if self.editor.area_shown() => {
                file.read = None;
                log::warn!("the browser area's width was not read in time; it shows at 2/5");
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => file.read = None,
        }
    }

    /// Hands the area's width to the file's thread, if the person changed it.
    pub(super) fn remember_area_share(&mut self) {
        self.take_area_share();
        let share = self.editor.area_share();
        let file = &mut self.browser.area_file;
        if share == file.remembered {
            return;
        }
        file.remembered = share;
        if let Some(writes) = &file.writes {
            let _ = writes.send(share);
        }
    }
}

/// The share remembered in `directory`, if the directory is private and the file there is a
/// small one of this user's that holds one; else `None`, and the area starts at 2/5.
fn read_share(directory: &Path) -> Option<AreaShare> {
    let directory = match PrivateDir::existing(directory) {
        Ok(directory) => directory?,
        Err(e) => {
            log::warn!("not reading the browser area's width: {e}");
            return None;
        }
    };
    let path = directory.path().join(FILE);
    // Opened only if it is a regular file, without waiting, and judged by what was opened.
    let opened = match file_meta::open_regular_here(&path) {
        Ok(opened) => opened,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(e) => {
            log::warn!("not reading the browser area's width: {e}");
            return None;
        }
    };
    let file = opened.and_then(|(file, meta)| {
        let plain = is_this_users(&meta) && has_one_name(&meta) && meta.len() <= MOST_BYTES;
        plain.then_some(file)
    });
    let Some(file) = file else {
        log::warn!("not reading the browser area's width: its file is not a small one of its own");
        return None;
    };
    let mut text = String::new();
    file.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    let digits = text.strip_suffix('\n').unwrap_or(&text);
    let share = (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
        .and_then(AreaShare::new);
    if share.is_none() {
        log::warn!("not reading the browser area's width: its file holds no share");
    }
    share
}

/// Writes `share` in `directory`, which is made private if it is missing. The file is replaced
/// whole, or left as it was.
fn write_share(directory: &Path, share: AreaShare) -> io::Result<()> {
    let directory = PrivateDir::open(directory)?;
    let part = directory.path().join(PART);
    match fs::remove_file(&part) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    file.write_all(format!("{}\n", share.get()).as_bytes())?;
    file.sync_all()?;
    fs::rename(&part, directory.path().join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A fresh directory for one test, removed when dropped; the state directory is `oso` in it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let test = thread::current();
            let test = test.name().unwrap_or("test").replace("::", "-");
            let name = format!("oso-area-{}-{test}", std::process::id());
            let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            }
            Self(path)
        }

        fn oso(&self) -> PathBuf {
            self.0.join("oso")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn share(n: u16) -> AreaShare {
        AreaShare::new(n).unwrap()
    }

    #[test]
    fn what_is_written_is_read_back_and_replaces_the_last() {
        let scratch = Scratch::new();
        assert_eq!(read_share(&scratch.oso()), None, "nothing remembered yet");
        write_share(&scratch.oso(), share(4_300)).unwrap();
        assert_eq!(read_share(&scratch.oso()), Some(share(4_300)));
        assert_eq!(
            fs::read_to_string(scratch.oso().join(FILE)).unwrap(),
            "4300\n"
        );
        write_share(&scratch.oso(), share(3_700)).unwrap();
        assert_eq!(read_share(&scratch.oso()), Some(share(3_700)));
        assert!(!scratch.oso().join(PART).exists());
    }

    #[test]
    fn what_is_no_share_is_not_read() {
        let scratch = Scratch::new();
        write_share(&scratch.oso(), share(4_000)).unwrap();
        let path = scratch.oso().join(FILE);
        for text in [
            "",
            "\n",
            "0\n",
            "9001\n",
            "-40\n",
            "+40\n",
            "40.5\n",
            "4000\n\n",
            " 4000\n",
            "abc\n",
            "99999999999\n",
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(read_share(&scratch.oso()), None, "{text:?}");
        }
        fs::write(&path, "9000").unwrap();
        assert_eq!(read_share(&scratch.oso()), Some(share(9_000)));
        fs::write(&path, "1".repeat(20)).unwrap();
        assert_eq!(read_share(&scratch.oso()), None, "too long");
    }

    #[test]
    fn the_thread_reads_once_and_then_writes_the_newest() {
        let scratch = Scratch::new();
        write_share(&scratch.oso(), share(4_600)).unwrap();
        let file = AreaFile::start(Some(scratch.oso()));
        let read = file.read.as_ref().unwrap();
        assert_eq!(
            read.recv_timeout(Duration::from_secs(5)),
            Ok(Some(share(4_600)))
        );
        let writes = file.writes.as_ref().unwrap();
        writes.send(share(4_900)).unwrap();
        let path = scratch.oso().join(FILE);
        let written = (0..500).any(|_| {
            thread::sleep(Duration::from_millis(10));
            fs::read_to_string(&path).is_ok_and(|text| text == "4900\n")
        });
        assert!(written);
        let none = AreaFile::start(None);
        assert!(none.read.is_none() && none.writes.is_none());
    }
}
