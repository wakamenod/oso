//! A question's keys: those of a question answered by `y` or `n`, and a question that has keys
//! of its own; where they go on its row, and what of its label names them (ADR 0075).
//!
//! Must not depend on: `editor`, `command` or `keymap`.

use std::borrow::Cow;

use super::{KEY_GAP, KEYS, Kind, QUESTION_END, QUESTION_END_THIRD, cells_of};

/// The most keys a question has.
pub const MOST_KEYS: usize = 5;

/// One answer of a question with keys of its own ([`Kind::Keyed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyAnswer {
    /// The key that gives it.
    pub key: char,
    /// The key as its chip shows it, with a cell on each side, as [`KEYS`] are.
    pub chip: &'static str,
    /// What it does, after its key.
    pub verb: &'static str,
}

impl Kind {
    /// A question's keys as their chips show them, each with what it does; the rest empty.
    pub fn keys(self) -> [(&'static str, &'static str); MOST_KEYS] {
        let mut keys = [("", ""); MOST_KEYS];
        match self {
            Self::Question { verbs, third, .. } => {
                keys[0] = (KEYS[0], verbs[0]);
                keys[1] = (KEYS[1], verbs[1]);
                if let Some(third) = third {
                    keys[2] = (KEYS[2], third.verb);
                }
            }
            Self::Keyed { answers, .. } => {
                for (slot, answer) in keys.iter_mut().zip(answers) {
                    *slot = (answer.chip, answer.verb);
                }
            }
            _ => {}
        }
        keys
    }

    /// The keys that answer a question, as its label and the echo area name them: `y or n`.
    pub fn keys_said(self) -> Cow<'static, str> {
        match self {
            Self::Question { third: None, .. } => "y or n".into(),
            Self::Question { third: Some(_), .. } => "y, n or w".into(),
            Self::Keyed { answers, .. } => {
                let mut said = String::new();
                for (at, answer) in answers.iter().enumerate() {
                    said.push_str(match at {
                        0 => "",
                        at if at + 1 == answers.len() => " or ",
                        _ => ", ",
                    });
                    said.push(answer.key);
                }
                said.into()
            }
            _ => "".into(),
        }
    }
}

/// What ends the label of a question of `kind`: its keys. Nothing for another prompt.
pub(crate) fn question_end(kind: Kind) -> Cow<'static, str> {
    match kind {
        Kind::Question { third: None, .. } => QUESTION_END.into(),
        Kind::Question { third: Some(_), .. } => QUESTION_END_THIRD.into(),
        Kind::Keyed { .. } => format!(" ({})", kind.keys_said()).into(),
        _ => "".into(),
    }
}

/// The columns and widths of a question's `keys` from column `at`, and of their verbs after them,
/// or none. A key it does not have takes no cells.
pub(super) fn keys_at(
    at: usize,
    keys: &[(&'static str, &'static str); MOST_KEYS],
    verbs: bool,
) -> [[(usize, usize); MOST_KEYS]; 2] {
    let gap = if verbs { KEY_GAP } else { 1 };
    let mut placed = [[(at, 0); MOST_KEYS]; 2];
    let mut column = at;
    for (index, (chip, verb)) in keys.iter().enumerate() {
        let shown = !chip.is_empty();
        if shown && index > 0 {
            column += gap;
        }
        let chip = cells_of(chip);
        let verb = if shown && verbs {
            cells_of(verb) + 1
        } else {
            0
        };
        placed[0][index] = (column, chip);
        placed[1][index] = (column + chip, verb);
        column += chip + verb;
    }
    placed
}

/// The cells a question's `keys` take, with their verbs or without.
pub(super) fn keys_cells(keys: &[(&'static str, &'static str); MOST_KEYS], verbs: bool) -> usize {
    let [_, last] = keys_at(0, keys, verbs);
    last[MOST_KEYS - 1].0 + last[MOST_KEYS - 1].1
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWERS: &[KeyAnswer] = &[
        KeyAnswer {
            key: 'y',
            chip: " y ",
            verb: "save",
        },
        KeyAnswer {
            key: '!',
            chip: " ! ",
            verb: "all",
        },
        KeyAnswer {
            key: 'q',
            chip: " q ",
            verb: "stop",
        },
    ];

    #[test]
    fn keys_of_its_own_are_named_and_placed_one_after_the_other() {
        let kind = Kind::Keyed {
            command: "x",
            answers: ANSWERS,
        };
        assert_eq!(question_end(kind), " (y, ! or q)");
        let keys = kind.keys();
        assert_eq!(keys_cells(&keys, false), 3 + 1 + 3 + 1 + 3);
        assert_eq!(keys_cells(&keys, true), 8 + 2 + 7 + 2 + 8);
        let [chips, verbs] = keys_at(4, &keys, true);
        assert_eq!(chips[..3], [(4, 3), (14, 3), (23, 3)]);
        assert_eq!(verbs[..3], [(7, 5), (17, 4), (26, 5)]);
        assert!(chips[3..].iter().chain(&verbs[3..]).all(|key| key.1 == 0));
    }
}
