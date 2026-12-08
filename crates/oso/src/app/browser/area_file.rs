//! The browser area's width for each side (ADR 0253, ADR 0234), remembered in
//! `oso/browser-area` in the per-user state directory, beside `oso/theme` (ADR 0089): one line a
//! side, its key and its share of the frame's columns in ten-thousandths, and a `last` line for
//! the share the person set last anywhere, which a side that never set one takes. A thread of
//! its own reads the file once, from the browser's start, and then writes it whole after each
//! change the person makes, only the newest of what waits, so that the UI thread never waits on
//! it.
//!
//! Must not depend on: the GPU or the window; it reads and writes one file.
//!
//! - A file of one number, as before ADR 0253, is read as `last`.
//! - Spaces off and no space share `plain`'s width.
//! - A side's width is set in the editor when it comes in front. A read that comes once the area
//!   has shown leaves the frame's width as it is, as ADR 0234 has it, and gives the others'.
//! - Nothing is written before the read is taken, so that a write keeps what the file held; a
//!   space's line goes once the spaces are recalled and none of them, open or closed, is it.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use oso_core::editor::AreaShare;
use oso_platform::file_meta;
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users};

use super::App;
use crate::sessions::spaces::AreaSide;

/// The file's name in its directory.
const FILE: &str = "browser-area";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "browser-area.part";
/// The most the file is read of: its lines, and room to spare.
const MOST_BYTES: u64 = 16 * 1024;
/// The most lines read or written: a space's each, with room for `plain` and `last`.
const MOST_LINES: usize = 300;
/// The key of the share set last anywhere.
const LAST: &str = "last";

/// The sides' widths, as the file keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Shares {
    by_side: BTreeMap<AreaSide, AreaShare>,
    last: Option<AreaShare>,
}

impl Shares {
    /// `side`'s width: its own, else the one set last anywhere, else 2/5.
    fn of(&self, side: &AreaSide) -> AreaShare {
        (self.by_side.get(&kept_as(side)).copied())
            .or(self.last)
            .unwrap_or(AreaShare::DEFAULT)
    }

    /// The person set `side`'s width to `share`.
    fn set(&mut self, side: &AreaSide, share: AreaShare) {
        self.by_side.insert(kept_as(side), share);
        self.last = Some(share);
    }

    /// Takes what the file held where this instance set nothing.
    fn merge(&mut self, read: Shares) {
        for (side, share) in read.by_side {
            self.by_side.entry(side).or_insert(share);
        }
        self.last = self.last.or(read.last);
    }

    /// The file's text: `last` first, then each side by its key.
    fn text(&self) -> String {
        let mut text = String::new();
        if let Some(last) = self.last {
            text.push_str(&format!("{LAST} {}\n", last.get()));
        }
        for (side, share) in self.by_side.iter().take(MOST_LINES - 1) {
            text.push_str(&format!("{} {}\n", side.key(), share.get()));
        }
        text
    }

    /// The shares `text` holds, if it holds any: lines it cannot read are left out.
    fn parse(text: &str) -> Option<Self> {
        let mut shares = Self::default();
        let mut skipped = 0_usize;
        let lines: Vec<&str> = text.lines().take(MOST_LINES).collect();
        if let [one] = lines[..]
            && let Some(share) = share_of(one)
        {
            shares.last = Some(share);
            return Some(shares);
        }
        for line in lines {
            let read = line.split_once(' ').and_then(|(key, share)| {
                let share = share_of(share)?;
                match key {
                    LAST => Some((None, share)),
                    _ => AreaSide::parse(key)
                        .filter(|side| *side != AreaSide::NoSpace)
                        .map(|side| (Some(side), share)),
                }
            });
            match read {
                Some((Some(side), share)) => {
                    shares.by_side.insert(side, share);
                }
                Some((None, share)) => shares.last = Some(share),
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            log::warn!("{skipped} lines of the browser area's widths were not read");
        }
        (shares.last.is_some() || !shares.by_side.is_empty()).then_some(shares)
    }
}

/// The side whose width `side` keeps: spaces off's for no space.
fn kept_as(side: &AreaSide) -> AreaSide {
    match side {
        AreaSide::NoSpace => AreaSide::Plain,
        other => other.clone(),
    }
}

/// Whether `a` and `b` keep one width, as [`kept_as`] says, with no copy.
fn same_width(a: &AreaSide, b: &AreaSide) -> bool {
    match (a, b) {
        (AreaSide::Space(a), AreaSide::Space(b)) => a == b,
        (AreaSide::Space(_), _) | (_, AreaSide::Space(_)) => false,
        _ => true,
    }
}

/// A share written as digits alone, if it is one.
fn share_of(digits: &str) -> Option<AreaShare> {
    (!digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
        .and_then(AreaShare::new)
}

/// The file's thread: what it read, until taken, and where the person's changes go.
pub(super) struct AreaFile {
    read: Option<Receiver<Option<Shares>>>,
    writes: Option<Sender<Shares>>,
    /// Every side's width as this instance knows it.
    shares: Shares,
    /// The side whose width the frame holds.
    side: AreaSide,
    /// The width set in the editor or handed to the thread last, which the editor's is
    /// compared with.
    remembered: AreaShare,
    /// The person changed a width before the read was taken: written once it is.
    unwritten: bool,
}

impl AreaFile {
    /// Starts the thread over `directory`, or nothing with no directory or no thread.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let mut file = Self {
            read: None,
            writes: None,
            shares: Shares::default(),
            side: AreaSide::NoSpace,
            remembered: AreaShare::DEFAULT,
            unwritten: false,
        };
        let Some(directory) = directory else {
            return file;
        };
        let (read_sender, read) = mpsc::channel();
        let (writes, waiting) = mpsc::channel::<Shares>();
        let spawned = thread::Builder::new()
            .name("oso-browser-area".into())
            .spawn(move || {
                let _ = read_sender.send(read_shares(&directory));
                while let Ok(mut shares) = waiting.recv() {
                    while let Ok(newer) = waiting.try_recv() {
                        shares = newer;
                    }
                    if let Err(e) = write_shares(&directory, &shares) {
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
    /// Takes the widths the file remembered, if its read is done: the frame's side's is set in
    /// the editor while the area has not shown, and the others are kept (ADR 0253).
    pub(super) fn take_area_share(&mut self) {
        let Some(read) = &self.browser.area_file.read else {
            return;
        };
        let read = match read.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let shown = self.editor.area_shown();
        let file = &mut self.browser.area_file;
        file.read = None;
        if let Some(read) = read {
            let before = file.shares.of(&file.side);
            file.shares.merge(read);
            let share = file.shares.of(&file.side);
            if share != before && !shown && self.editor.area_share() == file.remembered {
                file.remembered = share;
                self.editor.set_area_share(share);
            }
        }
        if std::mem::take(&mut file.unwritten) {
            self.write_area_shares();
        }
    }

    /// After each event: the side in front's width in the editor when the side changed, else
    /// the editor's width remembered as the side's, if the person changed it.
    pub(super) fn remember_area_share(&mut self) {
        self.take_area_share();
        let spaces = self.watch.spaces();
        let file = &mut self.browser.area_file;
        // Asked after every event: the side is copied only when it changed.
        if !spaces.is_area_side(&file.side) {
            let side = spaces.area_side();
            let moved = !same_width(&side, &file.side);
            file.side = side;
            if moved {
                let share = file.shares.of(&file.side);
                file.remembered = share;
                self.editor.set_area_share(share);
                return;
            }
        }
        let share = self.editor.area_share();
        if share == file.remembered {
            return;
        }
        file.remembered = share;
        file.shares.set(&file.side, share);
        if file.read.is_some() {
            file.unwritten = true;
            return;
        }
        self.write_area_shares();
    }

    /// Hands every side's width to the file's thread, without the spaces the record no longer
    /// has, once it is recalled.
    fn write_area_shares(&mut self) {
        let spaces = self.watch.spaces();
        let file = &mut self.browser.area_file;
        if spaces.recalled() {
            (file.shares.by_side).retain(|side, _| match side {
                AreaSide::Space(id) => spaces.find(id).is_some(),
                AreaSide::Plain | AreaSide::NoSpace => true,
            });
        }
        if let Some(writes) = &file.writes {
            let _ = writes.send(file.shares.clone());
        }
    }
}

/// The widths remembered in `directory`, if the directory is private and the file there is a
/// small one of this user's that holds any; else `None`, and each side starts at 2/5.
fn read_shares(directory: &Path) -> Option<Shares> {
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
    let shares = Shares::parse(&text);
    if shares.is_none() {
        log::warn!("not reading the browser area's width: its file holds no share");
    }
    shares
}

/// Writes `shares` in `directory`, which is made private if it is missing. The file is
/// replaced whole, or left as it was.
fn write_shares(directory: &Path, shares: &Shares) -> io::Result<()> {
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
    file.write_all(shares.text().as_bytes())?;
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

    fn space(byte: u8) -> AreaSide {
        AreaSide::Space(crate::sessions::spaces::SpaceId::from_random([byte; 16]))
    }

    fn shares(last: u16, sides: &[(AreaSide, u16)]) -> Shares {
        Shares {
            by_side: sides
                .iter()
                .map(|(side, n)| (side.clone(), share(*n)))
                .collect(),
            last: Some(share(last)),
        }
    }

    #[test]
    fn what_is_written_is_read_back_and_replaces_the_last() {
        let scratch = Scratch::new();
        assert_eq!(read_shares(&scratch.oso()), None, "nothing remembered yet");
        let first = shares(4_300, &[(AreaSide::Plain, 4_300), (space(1), 3_100)]);
        write_shares(&scratch.oso(), &first).unwrap();
        assert_eq!(read_shares(&scratch.oso()), Some(first));
        let text = fs::read_to_string(scratch.oso().join(FILE)).unwrap();
        assert_eq!(
            text,
            format!("last 4300\nplain 4300\n{} 3100\n", "01".repeat(16)),
            "last first, then the sides, spaces first"
        );
        let second = shares(3_700, &[(space(2), 3_700)]);
        write_shares(&scratch.oso(), &second).unwrap();
        assert_eq!(read_shares(&scratch.oso()), Some(second));
        assert!(!scratch.oso().join(PART).exists());
    }

    #[test]
    fn one_number_is_the_last_and_a_side_without_its_own_takes_it() {
        let read = Shares::parse("4600\n").unwrap();
        assert_eq!(
            read,
            Shares {
                by_side: BTreeMap::new(),
                last: Some(share(4_600))
            }
        );
        assert_eq!(read.of(&space(3)), share(4_600));
        assert_eq!(Shares::default().of(&AreaSide::Plain), AreaShare::DEFAULT);
        let mut set = Shares::default();
        set.set(&AreaSide::NoSpace, share(5_000));
        assert_eq!(
            set.of(&AreaSide::Plain),
            share(5_000),
            "no space keeps plain's"
        );
        assert_eq!(set.of(&space(4)), share(5_000), "the last set");
    }

    #[test]
    fn what_is_no_share_is_not_read() {
        for text in [
            "",
            "\n",
            "0\n",
            "9001\n",
            "-40\n",
            "+40\n",
            "40.5\n",
            " 4000\n",
            "abc\n",
            "99999999999\n",
            "last\n",
            "none 4000\n",
            "PLAIN 4000\n",
            "plain  4000\n",
        ] {
            assert_eq!(Shares::parse(text), None, "{text:?}");
        }
        assert_eq!(
            Shares::parse("plain 4000\nbad line\nlast 9001\n"),
            Some(Shares {
                by_side: [(AreaSide::Plain, share(4_000))].into(),
                last: None
            }),
            "the lines it can read"
        );
        let scratch = Scratch::new();
        write_shares(&scratch.oso(), &shares(4_000, &[])).unwrap();
        fs::write(scratch.oso().join(FILE), "1".repeat(20_000)).unwrap();
        assert_eq!(read_shares(&scratch.oso()), None, "too long");
    }

    #[test]
    fn a_read_keeps_what_this_instance_set() {
        let mut here = Shares::default();
        here.set(&space(1), share(3_000));
        here.merge(shares(4_000, &[(space(1), 5_000), (space(2), 6_000)]));
        assert_eq!(here.of(&space(1)), share(3_000));
        assert_eq!(here.of(&space(2)), share(6_000));
        assert_eq!(here.last, Some(share(3_000)));
    }

    #[test]
    fn the_thread_reads_once_and_then_writes_the_newest() {
        let scratch = Scratch::new();
        write_shares(&scratch.oso(), &shares(4_600, &[])).unwrap();
        let file = AreaFile::start(Some(scratch.oso()));
        let read = file.read.as_ref().unwrap();
        assert_eq!(
            read.recv_timeout(Duration::from_secs(5)),
            Ok(Some(shares(4_600, &[])))
        );
        let writes = file.writes.as_ref().unwrap();
        writes
            .send(shares(4_900, &[(AreaSide::Plain, 4_900)]))
            .unwrap();
        let path = scratch.oso().join(FILE);
        let written = (0..500).any(|_| {
            thread::sleep(Duration::from_millis(10));
            fs::read_to_string(&path).is_ok_and(|text| text == "last 4900\nplain 4900\n")
        });
        assert!(written);
        let none = AreaFile::start(None);
        assert!(none.read.is_none() && none.writes.is_none());
    }
}
