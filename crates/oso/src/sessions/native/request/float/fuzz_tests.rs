//! The questions float's fuzz target (ADR 0310, "Verification"): an `AskUserQuestion`'s input
//! made as the questions' fuzz target makes it, then picked at random, as keys would. Whatever
//! they are, the float keeps to its width, every spot has its rows and only the one the mark is
//! on its `›`, oso's marks stand alone in front of each row in oso's face, Claude's text is never
//! in that face nor starts as oso's mark, and the answers come once each question has one.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=100000 cargo test -p oso --release request::float::fuzz_tests`.

use proptest::prelude::*;

use super::{MARK, OSOS, Row, Says, escaped, float, osos};
use crate::sessions::native::render::Face;
use crate::sessions::native::request::fuzz_tests::face_at;
use crate::sessions::native::request::picks::{Picks, Spot};
use crate::sessions::native::request::questions::fuzz_tests::asks;
use crate::sessions::native::request::questions::read;
use oso_core::minibuffer::cells_of;

/// The narrowest float whose rows all keep to its width: an option's lead, and the widest escape.
const KEPT_TO: usize = 20;

/// Picks at random, as the float's keys make them.
fn pick(picks: &mut Picks, key: u8) {
    match key {
        0 => drop(picks.move_spot(1)),
        1 => drop(picks.move_spot(-1)),
        2 => drop(picks.jump(1)),
        3 => drop(picks.jump(-1)),
        4 => drop(picks.take()),
        5..=14 => drop(picks.pick(usize::from(key - 5))),
        15 => {
            if let Some(question) = picks.spot().question() {
                picks.set_own(question, "mine\n› ☑ 1 not oso's");
            }
        }
        _ => {
            if let Some(question) = picks.spot().question() {
                picks.set_own(question, " ");
            }
        }
    }
}

proptest! {
    #[test]
    fn the_float_keeps_osos_apart_whatever_is_picked(
        input in asks(),
        keys in prop::collection::vec(0u8..17, 0..24),
        width in 0usize..140,
        unread in any::<bool>(),
    ) {
        let Ok((mut picks, _)) = read(Some(&input)) else { return Ok(()) };
        for key in keys {
            pick(&mut picks, key);
        }
        let shown = float(&picks, Says { unread }, width);
        let text = &shown.shown.text;
        let rows: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(rows.len(), shown.rows.len());
        for spot in picks.spots() {
            prop_assert!(shown.row_of(spot).is_some(), "{:?} has no row", spot);
        }
        prop_assert_eq!(rows.iter().filter(|row| row.starts_with(MARK)).count(), 1);
        let marked = shown.row_of(picks.spot()).unwrap();
        prop_assert!(rows[marked].starts_with(MARK), "{:?}", rows[marked]);
        let mut at = 0;
        for (index, row) in rows.iter().enumerate() {
            let start = at;
            at += row.len() + 1;
            if width >= KEPT_TO {
                prop_assert!(cells_of(row) <= width, "{} wide: {:?}", width, row);
            }
            prop_assert!(!row.chars().any(escaped), "unescaped: {:?}", row);
            // The row between two questions has nothing on it, and only it has not.
            prop_assert_eq!(row.is_empty(), shown.rows[index] == Row::Blank);
            prop_assert_eq!(shown.marked.contains(&index), shown.spot_at(index) == Some(picks.spot()));
            if row.is_empty() {
                continue;
            }
            prop_assert!(row.starts_with([' ', '›']), "{:?}", row);
            // The accent is the arrow's and its blank's alone, so nothing of Claude's reads as it.
            let accent = if row.starts_with(MARK) { MARK.len() + 1 } else { 0 };
            let first = if accent > 0 { Face::RequestKey } else { Face::Prompt };
            prop_assert_eq!(face_at(&shown.shown, start), Some(first));
            for (offset, _) in row.char_indices() {
                let is = face_at(&shown.shown, start + offset) == Some(Face::RequestKey);
                prop_assert_eq!(is, offset < accent, "{:?}", row);
            }
            prop_assert_eq!(accent > 0, shown.boxes.contains(&start));
            // An option's first row: oso's box and number, then Claude's text alone.
            let Row::Spot(Spot::Option { question, option }) = shown.rows[index] else {
                continue;
            };
            if index > 0 && shown.rows[index - 1] == shown.rows[index] {
                continue;
            }
            let multi = picks.asked()[question].multi;
            let boxed = match (multi, picks.picked(question, option)) {
                (true, true) => '☑',
                (true, false) => '☐',
                (false, true) => '●',
                (false, false) => '○',
            };
            let number = match option {
                0..9 => (option + 1).to_string(),
                _ => " ".to_owned(),
            };
            let lead = format!(" {boxed}  {number} ");
            let rest = row.strip_prefix(MARK).or_else(|| row.strip_prefix(' '));
            let rest = rest.and_then(|rest| rest.strip_prefix(&lead[..]));
            prop_assert!(rest.is_some(), "{:?} lacks {:?}", row, lead);
            let rest = rest.unwrap();
            prop_assert!(!osos(rest) && !rest.starts_with(OSOS), "reads as oso's: {:?}", row);
            let after = start + row.len() - rest.len();
            for (offset, _) in rest.char_indices() {
                prop_assert_ne!(face_at(&shown.shown, after + offset), Some(Face::Prompt), "{:?}", row);
            }
        }
        // Each question's rows are its own, one blank row from the next one's.
        for question in 0..picks.asked().len() {
            let own = shown.rows_of(question);
            prop_assert!(!own.is_empty() && !shown.rows[own.clone()].contains(&Row::Blank));
            if question > 0 {
                prop_assert_eq!(shown.rows_of(question - 1).end + 1, own.start);
            }
        }
        prop_assert_eq!(picks.answered().is_some(), picks.unanswered().is_none());
        prop_assert_eq!(shown.row_of(Spot::Send).is_none(), picks.sends_on_pick());
    }
}
