//! Commands that change the case of words and regions, as Emacs's `upcase-word`,
//! `downcase-word`, `capitalize-word`, `upcase-region`, `downcase-region` and
//! `capitalize-region` (ADR 0214).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and does not know its keys.
//!
//! - The case maps are Unicode's, with no locale: `char::to_uppercase` and
//!   `char::to_lowercase`, a final sigma by its context ([`final_sigma`]), and titlecase from
//!   [`titlecase`], which std lacks. A character whose map has another length, `ß` to `SS`,
//!   becomes that text; text with no case, as Japanese, stays.
//! - Each works at every cursor of the selected window (ADR 0007), as one edit, so one undo
//!   step. Ranges that overlap are changed once, as one. Only what changes is replaced, cut at
//!   every cursor and mark, so that each lands where it was in the text around it, and a range
//!   that does not change is no edit.
//! - A word is what `forward-word` finds (ADR 0058): `fooBar` is two.

use std::ops::Range;

use oso_core::buffer::{EditError, Replacement};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::display_map::DisplaySnapshot;
use oso_core::motion::{TOO_MUCH, WalkBudget};
use oso_core::rope::Rope;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::sum_tree::Bias;
use oso_core::word;

use super::MAX_INSERT;
use super::mark::NO_MARK;

/// The case commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "upcase-word",
        doc: "Convert the word after every cursor to upper case, and move past it.\n\nWith N, convert N words. With a negative N, convert the words before point, and leave point where it is. Words are as `forward-word` finds them. Case follows Unicode, so a character may become several, as `ß` becomes `SS`; text with no case, as Japanese, stays as it is.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: upcase_word,
        state: None,
    },
    Command {
        name: "downcase-word",
        doc: "Convert the word after every cursor to lower case, and move past it.\n\nWith N, convert N words. With a negative N, convert the words before point, and leave point where it is. Words are as `forward-word` finds them. Case follows Unicode, and a capital sigma at a word's end becomes a final sigma.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: downcase_word,
        state: None,
    },
    Command {
        name: "capitalize-word",
        doc: "Capitalize the word after every cursor, and move past it.\n\nThe first character of the word, or the one at point inside a word, becomes title case, and the rest lower case. With N, capitalize N words. With a negative N, capitalize the words before point, and leave point where it is. Words are as `forward-word` finds them, so `fooBar` is two.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: capitalize_word,
        state: None,
    },
    Command {
        name: "upcase-region",
        doc: "Convert the region of every cursor to upper case.\n\nPoint and the mark stay at their places in the text. Case follows Unicode, so a character may become several, as `ß` becomes `SS`. Without a mark, signal \"No mark set in this buffer\".",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: upcase_region,
        state: None,
    },
    Command {
        name: "downcase-region",
        doc: "Convert the region of every cursor to lower case.\n\nPoint and the mark stay at their places in the text. Case follows Unicode, and a capital sigma at a word's end becomes a final sigma. Without a mark, signal \"No mark set in this buffer\".",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: downcase_region,
        state: None,
    },
    Command {
        name: "capitalize-region",
        doc: "Capitalize every word in the region of every cursor.\n\nThe first character of each word, and of the region, becomes title case, and the rest lower case. Words are as `forward-word` finds them. Point and the mark stay at their places in the text. Without a mark, signal \"No mark set in this buffer\".",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: capitalize_region,
        state: None,
    },
];

/// The signal for ranges that hold, or would become, more text than one command inserts.
const TOO_MUCH_TEXT: &str = "Too much text to change case";

/// How far around a range its context is read, for a final sigma: enough for a letter and a
/// few marks or apostrophes.
const CONTEXT: usize = 32;

/// What a command does to the case of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Up,
    Down,
    /// Title case at the start of each word, lower case in the rest.
    Capitalize,
}

fn upcase_word(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    case_words(ctx, args.count(), Case::Up)
}

fn downcase_word(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    case_words(ctx, args.count(), Case::Down)
}

fn capitalize_word(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    case_words(ctx, args.count(), Case::Capitalize)
}

fn upcase_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    case_regions(ctx, Case::Up)
}

fn downcase_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    case_regions(ctx, Case::Down)
}

fn capitalize_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    case_regions(ctx, Case::Capitalize)
}

/// One cursor's change: the text it changes, and where its cursor goes, both before the edit.
struct Change {
    range: Range<usize>,
    to: usize,
}

/// Changes `n` words from every cursor, as Emacs's `casify-word`: forward, point goes past
/// them; backward, it stays. If the words take more reading than a command may do, nothing
/// changes and it signals "Count too large".
fn case_words(ctx: &mut Ctx<'_>, n: isize, case: Case) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if let Some(reason) = buffer.read_only() {
        return Err(EditError::ReadOnly(reason).into());
    }
    let display = buffer.display();
    let mut budget = WalkBudget::for_cursors(window.selections.len());
    let changes: Vec<Change> = (window.selections.iter())
        .map(|selection| {
            let from = selection.cursor;
            let to = word::move_words(&display, from, n, &mut budget);
            Change {
                range: from.min(to)..from.max(to),
                to: if n > 0 { to } else { from },
            }
        })
        .collect();
    if budget.is_spent() {
        return Err(CommandError::new(TOO_MUCH));
    }
    change_case(ctx, &display, &changes, case, budget)
}

/// Changes the region of every cursor, which must all have a mark. Point and the mark stay.
fn case_regions(ctx: &mut Ctx<'_>, case: Case) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if let Some(reason) = buffer.read_only() {
        return Err(EditError::ReadOnly(reason).into());
    }
    let set = &window.selections;
    if set.iter().any(|selection| selection.mark.is_none()) {
        return Err(CommandError::new(NO_MARK));
    }
    let display = buffer.display();
    let changes: Vec<Change> = (set.iter())
        .map(|selection| Change {
            range: selection.range(),
            to: selection.cursor,
        })
        .collect();
    let budget = WalkBudget::for_cursors(set.len());
    change_case(ctx, &display, &changes, case, budget)
}

/// Makes `changes` in the selected window's buffer, one per cursor in its order, as one edit,
/// then puts each cursor at its `to` and each mark where it was, in the text after it.
fn change_case(
    ctx: &mut Ctx<'_>,
    display: &DisplaySnapshot,
    changes: &[Change],
    case: Case,
    mut budget: WalkBudget,
) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    let rope = buffer.text();
    let ranges = merged(changes.iter().map(|change| change.range.clone()));
    let read = ranges
        .iter()
        .try_fold(0usize, |sum, range| sum.checked_add(range.len()));
    if read.is_none_or(|bytes| bytes > MAX_INSERT) {
        return Err(CommandError::new(TOO_MUCH_TEXT));
    }
    // Every cursor, mark and place a cursor goes cuts the edits, so that none is inside one.
    let mut cuts: Vec<usize> = (window.selections.iter())
        .flat_map(|selection| [Some(selection.cursor), selection.mark])
        .flatten()
        .chain(changes.iter().map(|change| change.to))
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut edits = Vec::new();
    let mut written = 0usize;
    for range in &ranges {
        let starts = match case {
            Case::Capitalize => word_starts(display, range.clone(), &mut budget),
            Case::Up | Case::Down => Vec::new(),
        };
        if budget.is_spent() {
            return Err(CommandError::new(TOO_MUCH));
        }
        let text = Around::read(rope, range.clone());
        for (edit_range, edit_text) in text.edits(case, &starts, &cuts) {
            written = written.saturating_add(edit_text.len());
            edits.push((edit_range, edit_text));
        }
        if written > MAX_INSERT {
            return Err(CommandError::new(TOO_MUCH_TEXT));
        }
    }
    // Where each cursor and mark goes, in the text after the edit.
    let primary = window.selections.primary_index();
    let places: Vec<Selection> = (window.selections.iter())
        .zip(changes)
        .map(|(selection, change)| Selection {
            mark: selection.mark.map(|mark| shifted(&edits, mark)),
            ..Selection::at(shifted(&edits, change.to))
        })
        .collect();
    if edits.is_empty() {
        let mut place = places.iter();
        let outcome = ctx.editor.current_mut().0.selections.update(|selection| {
            if let Some(place) = place.next() {
                selection.move_to(place.cursor);
            }
            Ok::<(), ()>(())
        });
        if outcome.changed {
            ctx.request_redraw();
        }
        return Ok(());
    }
    let replacements: Vec<Replacement<'_>> = (edits.iter())
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    let id = window.buffer();
    ctx.editor.apply_edits(id, &replacements)?;
    ctx.request_redraw();
    // The edit may have moved cursors together that the places keep apart, so they replace
    // its selections, as it left the region hidden, with the mark ring it moved.
    let selections = &mut ctx.editor.current_mut().0.selections;
    if let Some(placed) = SelectionSet::from_parts(places, primary) {
        *selections = placed.with_ring(*selections.mark_ring());
    }
    Ok(())
}

/// `ranges`, sorted, with those that overlap joined. Empty ones go; ranges that only touch stay
/// apart, so that each starts a word for `capitalize`.
fn merged(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = ranges.filter(|range| !range.is_empty()).collect();
    ranges.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}

/// Where `offset`, at no edit's inside, is after `edits`, which are sorted and apart.
fn shifted(edits: &[(Range<usize>, String)], offset: usize) -> usize {
    let before = edits.partition_point(|(range, _)| range.end <= offset);
    edits[..before]
        .iter()
        .fold(offset, |at, (range, text)| at + text.len() - range.len())
}

/// Where the words in `range` start, past its own start, in order.
fn word_starts(
    display: &DisplaySnapshot,
    range: Range<usize>,
    budget: &mut WalkBudget,
) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let end = word::forward_word(display, at, budget);
        if end <= at || budget.is_spent() {
            break;
        }
        let start = word::backward_word(display, end, budget);
        if budget.is_spent() || start >= range.end {
            break;
        }
        if start > range.start {
            starts.push(start);
        }
        at = end;
    }
    starts
}

/// A range's text, with a little of what is around it for a final sigma.
struct Around {
    text: String,
    /// Where the range is in `text`.
    inner: Range<usize>,
    /// The range's offset in the buffer.
    start: usize,
}

impl Around {
    fn read(rope: &Rope, range: Range<usize>) -> Self {
        let from = rope.clip_offset(range.start.saturating_sub(CONTEXT), Bias::Left);
        let to = rope.clip_offset(
            range.end.saturating_add(CONTEXT).min(rope.len()),
            Bias::Left,
        );
        let text: String = rope.chunks_in_range(from..to).collect();
        let inner = range.start - from..range.end - from;
        Self {
            text,
            inner,
            start: range.start,
        }
    }

    /// The replacements that give the range `case`: runs from a character that changes to
    /// the last that does, with those between copied, cut at `cuts`. `starts` are where words
    /// start past the range's start, which `Case::Capitalize` titles as it does the range's
    /// start.
    fn edits(&self, case: Case, starts: &[usize], cuts: &[usize]) -> Vec<(Range<usize>, String)> {
        let mut edits = Vec::new();
        // The run open now: where it starts and ends, its text, and what is unchanged after it.
        let mut run: Option<(usize, usize, String)> = None;
        let mut same = String::new();
        let mut cut = cuts.partition_point(|&at| at <= self.start);
        let mut start = starts.iter().peekable();
        let mut mapped = String::new();
        for (index, c) in self.text[self.inner.clone()].char_indices() {
            let at = self.start + index;
            if cuts.get(cut) == Some(&at) {
                cut += 1;
                if let Some((from, to, text)) = run.take() {
                    edits.push((from..to, text));
                }
                same.clear();
            }
            let titled = index == 0 || start.next_if(|&&s| s <= at).is_some_and(|&s| s == at);
            // What `c` becomes, or nothing if it stays. ASCII, the most of most text, takes a
            // shorter way.
            mapped.clear();
            let upper = case == Case::Up || (case == Case::Capitalize && titled);
            if c.is_ascii() {
                let to = if upper {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                };
                if to != c {
                    mapped.push(to);
                }
            } else {
                match case {
                    Case::Up => mapped.extend(c.to_uppercase()),
                    Case::Capitalize if titled => titlecase(c, &mut mapped),
                    Case::Down | Case::Capitalize => {
                        lowercase(&self.text, self.inner.start + index, c, &mut mapped);
                    }
                }
                if mapped.chars().eq(std::iter::once(c)) {
                    mapped.clear();
                }
            }
            let end = at + c.len_utf8();
            if mapped.is_empty() {
                if run.is_some() {
                    same.push(c);
                }
                continue;
            }
            match &mut run {
                Some((_, to, text)) => {
                    text.push_str(&same);
                    text.push_str(&mapped);
                    *to = end;
                }
                None => run = Some((at, end, mapped.clone())),
            }
            same.clear();
        }
        if let Some((from, to, text)) = run {
            edits.push((from..to, text));
        }
        edits
    }
}

/// Pushes the lower case of `c`, at `at` in `text`, onto `out`.
fn lowercase(text: &str, at: usize, c: char, out: &mut String) {
    if c == 'Σ' && final_sigma(text, at) {
        out.push('ς');
    } else {
        out.extend(c.to_lowercase());
    }
}

/// Whether a capital sigma at `at` in `text` ends a word, as Unicode's Final_Sigma: a cased
/// letter before it and none after it, past characters case ignores.
fn final_sigma(text: &str, at: usize) -> bool {
    let before = text[..at].chars().rev().find(|&c| !case_ignorable(c));
    let after = text[at + 'Σ'.len_utf8()..]
        .chars()
        .find(|&c| !case_ignorable(c));
    before.is_some_and(cased) && !after.is_some_and(cased)
}

/// Whether `c` has a case, as Unicode's Cased: upper, lower or title case.
fn cased(c: char) -> bool {
    c.is_uppercase() || c.is_lowercase() || is_title(c)
}

/// Whether `c` is a title case letter (Unicode's Lt), which titlecases to itself.
fn is_title(c: char) -> bool {
    matches!(
        c,
        '\u{01C5}'
            | '\u{01C8}'
            | '\u{01CB}'
            | '\u{01F2}'
            | '\u{1F88}'..='\u{1F8F}'
            | '\u{1F98}'..='\u{1F9F}'
            | '\u{1FA8}'..='\u{1FAF}'
            | '\u{1FBC}'
            | '\u{1FCC}'
            | '\u{1FFC}'
    )
}

/// Whether case looks past `c` for a final sigma, as Unicode's Case_Ignorable does: most
/// combining marks, apostrophes, the full stop and colon, and the invisible joiners. Close to
/// the property, which std does not give, and enough for Greek.
fn case_ignorable(c: char) -> bool {
    matches!(
        c,
        '\'' | '.'
            | ':'
            | '^'
            | '`'
            | '\u{00AD}'
            | '\u{00B7}'
            | '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{2024}'
            | '\u{2027}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Pushes the title case of `c` onto `out`: its upper case, but for the characters whose
/// title case differs, from Unicode's data: Georgian letters keep theirs, Greek letters with
/// a iota below keep it below, and digraphs and ligatures put only their first letter in
/// capitals (`ǆ` to `ǅ`, `ß` to `Ss`).
fn titlecase(c: char, out: &mut String) {
    let code = u32::from(c);
    match code {
        // Mkhedruli: their upper case is Mtavruli, which titles do not use.
        0x10D0..=0x10FA | 0x10FD..=0x10FF => out.push(c),
        // A Greek letter with ypogegrammeni, to the one with prosgegrammeni.
        0x1F80..=0x1FAF => out.push(char::from_u32(code | 0x8).unwrap_or(c)),
        _ => match TITLES.binary_search_by_key(&c, |&(from, _)| from) {
            Ok(index) => out.push_str(TITLES[index].1),
            Err(_) => out.extend(c.to_uppercase()),
        },
    }
}

/// The other characters whose title case is not their upper case, sorted (Unicode 17).
const TITLES: &[(char, &str)] = &[
    ('\u{00DF}', "Ss"),
    ('\u{01C4}', "\u{01C5}"),
    ('\u{01C5}', "\u{01C5}"),
    ('\u{01C6}', "\u{01C5}"),
    ('\u{01C7}', "\u{01C8}"),
    ('\u{01C8}', "\u{01C8}"),
    ('\u{01C9}', "\u{01C8}"),
    ('\u{01CA}', "\u{01CB}"),
    ('\u{01CB}', "\u{01CB}"),
    ('\u{01CC}', "\u{01CB}"),
    ('\u{01F1}', "\u{01F2}"),
    ('\u{01F2}', "\u{01F2}"),
    ('\u{01F3}', "\u{01F2}"),
    ('\u{0587}', "\u{0535}\u{0582}"),
    ('\u{1FB2}', "\u{1FBA}\u{0345}"),
    ('\u{1FB3}', "\u{1FBC}"),
    ('\u{1FB4}', "\u{0386}\u{0345}"),
    ('\u{1FB7}', "\u{0391}\u{0342}\u{0345}"),
    ('\u{1FBC}', "\u{1FBC}"),
    ('\u{1FC2}', "\u{1FCA}\u{0345}"),
    ('\u{1FC3}', "\u{1FCC}"),
    ('\u{1FC4}', "\u{0389}\u{0345}"),
    ('\u{1FC7}', "\u{0397}\u{0342}\u{0345}"),
    ('\u{1FCC}', "\u{1FCC}"),
    ('\u{1FF2}', "\u{1FFA}\u{0345}"),
    ('\u{1FF3}', "\u{1FFC}"),
    ('\u{1FF4}', "\u{038F}\u{0345}"),
    ('\u{1FF7}', "\u{03A9}\u{0342}\u{0345}"),
    ('\u{1FFC}', "\u{1FFC}"),
    ('\u{FB00}', "Ff"),
    ('\u{FB01}', "Fi"),
    ('\u{FB02}', "Fl"),
    ('\u{FB03}', "Ffi"),
    ('\u{FB04}', "Ffl"),
    ('\u{FB05}', "St"),
    ('\u{FB06}', "St"),
    ('\u{FB13}', "\u{0544}\u{0576}"),
    ('\u{FB14}', "\u{0544}\u{0565}"),
    ('\u{FB15}', "\u{0544}\u{056B}"),
    ('\u{FB16}', "\u{054E}\u{0576}"),
    ('\u{FB17}', "\u{0544}\u{056D}"),
];

#[cfg(test)]
mod tests;
