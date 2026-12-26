//! Whether a place in a PHP file is in PHP or in the HTML around it (ADR 0366): the nearest `<?` or `?>`
//! before it says so.
//!
//! Must not depend on: `editor`, `window` or `command`; it reads a display snapshot backward.
//!
//! - `<?xml` is no tag of PHP's.
//! - A `?>` in a string ends the PHP here, though not for PHP itself. One in a `//` comment ends it for
//!   both.

use super::{LOOKBACK, Parts, SHARE};
use crate::display_map::DisplaySnapshot;
use crate::motion::WalkBudget;
use crate::sexp::{ScanError, Table, charge};

/// What the `?` at `at` starts, between the bytes `before` and `after`: HTML after `?>`, PHP after `<?`
/// but in `<?xml`, or neither.
fn table_from(
    display: &DisplaySnapshot,
    at: usize,
    before: Option<u8>,
    after: Option<u8>,
) -> Option<Table> {
    if after == Some(b'>') {
        return Some(Table::Html);
    }
    if before != Some(b'<') {
        return None;
    }
    let name = at + 1..display.len().min(at + 4);
    let xml = (display.text_in(name).flat_map(str::bytes)).eq(*b"xml");
    (!xml).then_some(Table::Php)
}

/// The nearest tag that ends at `end` or before it, as the place of its `?` and the table of what
/// follows it: `None` if there is none after `floor`.
fn tag_before(
    display: &DisplaySnapshot,
    end: usize,
    floor: usize,
    budget: &mut WalkBudget,
) -> Result<Option<(usize, Table)>, ScanError> {
    // The first byte of what follows the piece at hand, and the one after it.
    let (mut next, mut then) = (None, None);
    let mut at = end;
    for piece in display.text_before(end) {
        let bytes = piece.as_bytes();
        let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
            continue;
        };
        // A `?` there waited for the byte before it.
        if next == Some(b'?')
            && let Some(table) = table_from(display, at, Some(last), then)
        {
            return Ok(Some((at, table)));
        }
        if at <= floor {
            return Ok(None);
        }
        if end - at > LOOKBACK {
            // The command stops there, whatever it had left to read.
            charge(budget, usize::MAX)?;
        }
        charge(budget, bytes.len().div_ceil(SHARE))?;
        at -= bytes.len();
        let mut upto = if bytes.contains(&b'?') {
            bytes.len()
        } else {
            0
        };
        while let Some(found) = bytes[..upto].iter().rposition(|&b| b == b'?') {
            upto = found;
            let before = found.checked_sub(1).map(|before| bytes[before]);
            let after = bytes.get(found + 1).copied().or(next);
            if let Some(table) = table_from(display, at + found, before, after) {
                return Ok(Some((at + found, table)));
            }
        }
        then = bytes.get(1).copied().or(next);
        next = Some(first);
    }
    Ok(None)
}

impl Parts {
    /// The table of the PHP or the HTML that holds `offset`.
    pub(super) fn php(
        &mut self,
        display: &DisplaySnapshot,
        offset: usize,
    ) -> Result<Table, ScanError> {
        let budget = &mut self.budget;
        let tag = match self.read {
            Some((upto, tag)) if upto <= offset => {
                tag_before(display, offset, upto, budget)?.or(tag)
            }
            _ => tag_before(display, offset, 0, budget)?,
        };
        self.read = Some((offset, tag));
        Ok(tag.map_or(Table::Html, |(_, table)| table))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sexp::Syntax;
    use crate::sexp::tests::display;

    /// The letter of the part at each byte of `text` and at its end: `p` or `h`.
    fn parts(text: &str) -> String {
        let display = display(text);
        let syntax = Syntax::new(&display, None, Table::Php);
        let mut kept = Parts::new();
        (0..=text.len())
            .map(|at| {
                let one = syntax.at(at, &mut WalkBudget::new()).unwrap().table();
                // Read in order, with what was read before kept, it is the same.
                assert_eq!(syntax.at_with(at, &mut kept).unwrap().table(), one, "{at}");
                match one {
                    Table::Php => 'p',
                    Table::Html => 'h',
                    other => panic!("{other:?}"),
                }
            })
            .collect()
    }

    #[test]
    fn the_nearest_tag_before_a_place_says_which_it_is() {
        assert_eq!(parts("a<?php b ?>c"), "hhhpppppppphh");
        assert_eq!(parts("<?=$a?><?php"), "hhppppphhpppp");
        // Nor what only looks like one.
        assert_eq!(parts("<?$a?->b??c<d?1:2"), "hhpppppppppppppppp");
        assert_eq!(parts("<?xml a?>b"), "hhhhhhhhhhh");
        assert_eq!(parts("<?xm"), "hhppp");
        assert_eq!(parts(""), "h");
    }

    /// The text's pieces end anywhere: a tag may stand across two of them, or start one.
    #[test]
    fn a_tag_across_the_texts_pieces_is_found() {
        for before in 0..700 {
            let text = format!("{}<?=a?>b<?xml", "x".repeat(before));
            let found = parts(&text);
            assert_eq!(&found[before..], "hhpppphhhhhhh", "{before}");
        }
    }

    #[test]
    fn php_that_starts_too_far_back_is_not_known() {
        let text = format!("<?php\n{}", "$a = $b ?? 1;\n".repeat(300_000));
        let display = display(&text);
        let syntax = Syntax::new(&display, None, Table::Php);
        let at = |offset| (syntax.at(offset, &mut WalkBudget::new())).map(|s| s.table());
        assert_eq!(at(1 << 20), Ok(Table::Php));
        assert_eq!(at(text.len()), Err(ScanError::TooFar));
    }
}
