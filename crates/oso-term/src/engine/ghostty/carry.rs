//! Carrying a libghostty-vt terminal over a restart (ADR 0120, step 11; ADR 0133): the bytes
//! that restore it in the next instance, and the engine restored from them. Safe code over
//! `raw`.
//!
//! Must not depend on: the policy or the thread.

use oso_platform::process::pty::Size;

use super::Ghostty;
use super::raw::Vt;
pub(crate) use super::raw::snapshot::{Encoding, NotEncoded};
use crate::limits;

/// How many times a terminal that does not fit is tried with fewer lines, the last with as few
/// as the library keeps.
const CUTS: usize = 5;

/// How many of `lines` to keep for what takes `len` bytes to take `room`: a twentieth fewer
/// than in proportion, as the screens take some and lines differ.
fn fewer(lines: usize, room: usize, len: usize) -> usize {
    let kept = lines as u128 * room as u128 * 19 / (len.max(1) as u128 * 20);
    usize::try_from(kept).map_or(lines, |kept| kept.min(lines))
}

/// Whether a terminal exported for the same library is written as the library's snapshot. On:
/// oso's patches to the library let a restored terminal reflow as a live one does (ADR 0120,
/// step 11 as built; ADR 0133), so a terminal carried to an instance of the same library
/// travels as its snapshot, which keeps a screen not in use and a sequence its program has not
/// finished; a terminal carried to a different library still travels as escape sequences.
pub(crate) const SNAPSHOTS: bool = true;

/// The lock file the library was built from: its version, oso's patches and their hashes.
const LOCK: &[u8] = include_bytes!("../../../ghostty-vt.lock");

/// What names the library and the snapshot format it writes: two instances built from the
/// same lock restore each other's snapshots. The version and a hash of the lock, whose lines
/// name every patch by its sha256.
pub(crate) fn library() -> String {
    // FNV-1a: a name, not a check of integrity, which the lock's own hashes are.
    let hash = LOCK.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!(
        "libghostty-vt {} {hash:016x}",
        env!("OSO_GHOSTTY_VT_VERSION")
    )
}

impl Ghostty {
    /// How many bytes this terminal takes whole, written as `encoding`.
    pub(crate) fn encoded_len(&mut self, encoding: Encoding) -> Result<usize, NotEncoded> {
        self.vt.encoded_len(encoding)
    }

    /// This terminal written as `encoding` in at most `room` bytes, and how many lines of its
    /// scrollback were left out, the oldest, to fit (ADR 0133, "Scrollback that does not fit,
    /// as amended"). This terminal keeps them all.
    pub(crate) fn encode(
        &mut self,
        encoding: Encoding,
        room: usize,
    ) -> Result<(Vec<u8>, usize), NotEncoded> {
        match self.vt.encode(encoding, room) {
            Err(NotEncoded::TooLarge) => self.encode_newest(encoding, room),
            written => written.map(|bytes| (bytes, 0)),
        }
    }

    /// `encode` for a terminal that does not fit whole: a second one, restored from this one
    /// with fewer lines, is written in its place, with fewer again until it fits, and at last
    /// with only those in the page that holds its screen. `TooLarge` if those do not fit.
    fn encode_newest(
        &mut self,
        encoding: Encoding,
        room: usize,
    ) -> Result<(Vec<u8>, usize), NotEncoded> {
        let mut len = self.vt.encoded_len(encoding)?;
        let whole = self.vt.encode(Encoding::Snapshot, usize::MAX)?;
        let size = (self.size.columns, self.size.rows);
        let spare = |lines| Vt::spare(&whole, size, lines).ok_or(NotEncoded::NotRestored);
        let all = spare(limits::SCROLLBACK_MAX)?.into_history();
        let mut lines = all;
        for left in (0..CUTS).rev() {
            lines = if left == 0 {
                0
            } else {
                fewer(lines, room, len)
            };
            let mut cut = spare(lines)?;
            let bytes = cut.encode(encoding, usize::MAX)?;
            if bytes.len() <= room {
                return Ok((bytes, all.saturating_sub(cut.into_history())));
            }
            len = bytes.len();
        }
        Err(NotEncoded::TooLarge)
    }

    /// A terminal of `size` restored from `bytes`, as `encode` wrote them, keeping
    /// `scrollback` lines; `None` if the library refuses them. Its first snapshot sends every
    /// row.
    pub(crate) fn restore(
        encoding: Encoding,
        bytes: &[u8],
        size: Size,
        scrollback: usize,
        xtversion: &'static str,
    ) -> Option<Ghostty> {
        let vt = Vt::restore(
            encoding,
            bytes,
            (size.columns, size.rows),
            scrollback,
            xtversion,
        )?;
        Some(Ghostty::around(vt, size))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{XTVERSION, size};
    use super::{Encoding, Ghostty, NotEncoded, fewer};
    use crate::engine::Engine;
    use crate::limits;

    const LINES: usize = 10_000;

    fn numbered(engine: &mut Ghostty) {
        for n in 0..LINES {
            engine.feed(format!("line {n} \x1b[32mgreen\x1b[0m\r\n").as_bytes());
        }
    }

    fn text(engine: &mut Ghostty) -> String {
        engine.copy(limits::COPY_BYTES_MAX, None).text
    }

    fn restored(encoding: Encoding, bytes: &[u8]) -> Ghostty {
        Ghostty::restore(encoding, bytes, size(80, 24), LINES, XTVERSION).expect("restored")
    }

    #[test]
    fn what_does_not_fit_keeps_its_newest_lines_and_the_terminal_keeps_them_all() {
        for encoding in [Encoding::Snapshot, Encoding::Escapes] {
            let mut engine = Ghostty::new(size(80, 24), LINES, XTVERSION).expect("an engine");
            numbered(&mut engine);
            let before = text(&mut engine);
            let whole = engine.encoded_len(encoding).expect("measured");
            let (bytes, dropped) = engine.encode(encoding, whole / 2).expect("cut");
            assert!(bytes.len() <= whole / 2, "{} of {whole}", bytes.len());
            assert!(bytes.len() > whole / 4, "{} of {whole}", bytes.len());
            assert_eq!(text(&mut engine), before, "the live terminal is not cut");
            let after = text(&mut restored(encoding, &bytes));
            assert!(before.ends_with(&after), "the newest lines, unchanged");
            let lost = before.lines().count() - after.lines().count();
            assert_eq!(dropped, lost, "{encoding:?}");
        }
    }

    #[test]
    fn a_full_screen_programs_terminal_is_cut_behind_its_screen() {
        let mut engine = Ghostty::new(size(80, 24), LINES, XTVERSION).expect("an engine");
        numbered(&mut engine);
        engine.feed(b"\x1b[?1049h\x1b[Hon-the-alt");
        let whole = engine.encoded_len(Encoding::Snapshot).expect("measured");
        let (bytes, dropped) = engine.encode(Encoding::Snapshot, whole / 2).expect("cut");
        assert!(dropped > LINES / 4, "{dropped}");
        let mut back = restored(Encoding::Snapshot, &bytes);
        assert!(text(&mut back).contains("on-the-alt"));
        back.feed(b"\x1b[?1049l");
        let kept = text(&mut back);
        assert!(kept.contains(&format!("line {}", LINES - 1)));
        assert!(!kept.contains("line 100 "));
    }

    #[test]
    fn a_sequence_the_program_had_not_finished_goes_with_a_cut_terminal() {
        let mut engine = Ghostty::new(size(80, 24), LINES, XTVERSION).expect("an engine");
        numbered(&mut engine);
        engine.feed(b"\x1b]0;half a ti");
        let whole = engine.encoded_len(Encoding::Snapshot).expect("measured");
        let (bytes, dropped) = engine.encode(Encoding::Snapshot, whole / 2).expect("cut");
        assert!(dropped > 0);
        let mut back = restored(Encoding::Snapshot, &bytes);
        back.feed(b"tle\x07after");
        let shown = text(&mut back);
        assert!(shown.ends_with("after"), "the title's end is not printed");
    }

    #[test]
    fn with_room_for_little_the_screens_page_goes_and_with_less_it_is_refused() {
        let mut engine = Ghostty::new(size(80, 24), LINES, XTVERSION).expect("an engine");
        numbered(&mut engine);
        let (bytes, dropped) = engine.encode(Encoding::Snapshot, 64 << 10).expect("cut");
        assert!(bytes.len() <= 64 << 10);
        assert!(dropped > LINES / 2, "{dropped}");
        assert!(text(&mut restored(Encoding::Snapshot, &bytes)).contains("line 9999"));
        assert_eq!(
            engine.encode(Encoding::Snapshot, 16),
            Err(NotEncoded::TooLarge)
        );
    }

    /// What ADR 0133 says a terminal takes at the least: the page that holds its screen.
    #[test]
    fn a_terminal_of_the_widest_cells_fits_in_600_kb() {
        for columns in [80, 200, 400] {
            let mut engine = Ghostty::new(size(columns, 50), LINES, XTVERSION).expect("an engine");
            let row = "\u{7aef}".repeat(usize::from(columns) / 2);
            for _ in 0..2_000 {
                engine.feed(format!("\x1b[44m{row}\x1b[0m\r\n").as_bytes());
            }
            let cut = engine.encode(Encoding::Snapshot, 600_000);
            assert!(cut.is_ok_and(|(_, dropped)| dropped > 0), "{columns}");
        }
    }

    #[test]
    fn fewer_lines_are_kept_than_in_proportion_and_never_more_than_there_are() {
        assert_eq!(fewer(10_000, 50, 100), 4_750);
        assert_eq!(fewer(10_000, 0, 100), 0);
        assert_eq!(fewer(10_000, usize::MAX, 1), 10_000);
        assert_eq!(fewer(0, 1, 0), 0);
    }
}
