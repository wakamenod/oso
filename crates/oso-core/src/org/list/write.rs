//! Writing a plain list back after its items move (ADR 0228, Org's `TAB` indentation), as Org
//! 9.8's `org-list-write-struct` does: each item indented by its parent's column and bullet,
//! ordered bullets counted again, checkboxes of parents set from their children, and the
//! lines under an item shifted with it.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did
//!   (`cycle/corpus.txt`, made by `cycle/corpus.el`); no Org Lisp is copied.
//! - The list's lines are changed as Emacs changes them, with tabs where Emacs's
//!   `indent-tabs-mode` puts them, and the cursors move as Emacs moves its markers. The
//!   result is the changed part of each changed line only, so marks and folds elsewhere stay.
//! - Costs the list's lines, a few passes over its items.

use std::collections::HashMap;
use std::ops::Range;

pub(crate) use lines::Lines;
use lines::columns;
pub(crate) use structure::{
    Entry, has_child, indented, item_line, next, outdented, parents, prevs,
};

mod lines;
mod structure;

/// The items read so far, for the last of them that ends past an offset: only those no later
/// item ends at or past, so their ends fall from the first to the last.
#[derive(Default)]
struct Ending {
    /// (end, position), ends falling.
    items: Vec<(usize, usize)>,
}

impl Ending {
    fn push(&mut self, end: usize, pos: usize) {
        while self.items.last().is_some_and(|&(last, _)| last <= end) {
            self.items.pop();
        }
        self.items.push((end, pos));
    }

    /// The position of the last item read that ends past `offset`.
    fn past(&self, offset: usize) -> Option<usize> {
        let count = self.items.partition_point(|&(end, _)| end > offset);
        count.checked_sub(1).map(|last| self.items[last].1)
    }
}

/// `bullet` with one space after it, as `org-list-bullet-string`.
fn bullet_string(bullet: &str) -> String {
    let word = bullet
        .find(|c: char| c.is_whitespace())
        .unwrap_or(bullet.len());
    if word == 0 {
        return bullet.to_owned();
    }
    let rest = bullet[word..].trim_start_matches([' ', '\t']);
    format!("{} {rest}", &bullet[..word])
}

/// The first run of digits in `text`.
fn digits(text: &str) -> Option<Range<usize>> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let length = text[start..].bytes().take_while(u8::is_ascii_digit).count();
    Some(start..start + length)
}

/// `bullet` counted on by one, as `org-list-inc-bullet-maybe`.
fn next_bullet(bullet: &str) -> String {
    if let Some(range) = digits(bullet) {
        let number: u128 = bullet[range.clone()].parse().unwrap_or(u128::MAX - 1);
        let mut next = bullet.to_owned();
        next.replace_range(range, &(number + 1).to_string());
        return next;
    }
    if let Some(at) = bullet.find(|c: char| c.is_ascii_alphabetic()) {
        let mut next = bullet.to_owned();
        let letter = char::from(bullet.as_bytes()[at] + 1);
        next.replace_range(at..=at, &letter.to_string());
        return next;
    }
    bullet.to_owned()
}

/// Sets each entry's indentation from its parent's: its column and the length of its
/// bullet, or `bullet_size` for every bullet; an entry with no parent goes where the first
/// does. As `org-list-struct-fix-ind`.
fn fix_ind(entries: &mut [Entry], parents: &[Option<usize>], bullet_size: Option<usize>) {
    let Some(top) = entries.first().map(|entry| entry.ind) else {
        return;
    };
    for index in 1..entries.len() {
        entries[index].ind = match parents[index] {
            Some(parent) => {
                bullet_size.unwrap_or(entries[parent].bullet.len()) + entries[parent].ind
            }
            None => top,
        };
    }
}

/// Sets each entry's end from the indentations now, as `org-list-struct-fix-item-end`.
fn fix_item_end(entries: &mut [Entry]) {
    let starts: HashMap<usize, usize> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.pos, index))
        .collect();
    // Where items or text could end an item, as (indentation, offset).
    let mut ends: Vec<(usize, usize)> = Vec::with_capacity(entries.len() * 2);
    let mut ending = Ending::default();
    for entry in entries.iter() {
        if !starts.contains_key(&entry.end) {
            // An end at text belongs to the last item ending past it.
            let up = ending.past(entry.end).map(|pos| &entries[starts[&pos]]);
            ends.push((up.map_or(0, |up| up.ind + 2), entry.end));
        }
        ends.push((entry.ind, entry.pos));
        ending.push(entry.end, entry.pos);
    }
    ends.sort_by_key(|&(_, pos)| pos);
    // Each item ends at the first end past it indented no more than it; from the last item
    // back, the ends past it that no nearer one indented as little or less hides.
    let mut nearest: Vec<(usize, usize)> = Vec::new();
    let mut next = ends.len();
    for entry in entries.iter_mut().rev() {
        while next > 0 && ends[next - 1].1 > entry.pos {
            next -= 1;
            let (ind, end) = ends[next];
            while nearest.last().is_some_and(|&(top, _)| top >= ind) {
                nearest.pop();
            }
            nearest.push((ind, end));
        }
        let fits = nearest.partition_point(|&(ind, _)| ind <= entry.ind);
        if let Some(last) = fits.checked_sub(1) {
            entry.end = nearest[last].1;
        }
    }
}

/// Counts ordered bullets again, from the first of each sub-list, keeping counters, and
/// gives each unordered item the bullet of the one before it; one space after each. As
/// `org-list-struct-fix-bul` with letters off, Org's default.
fn fix_bul(entries: &mut [Entry], prevs: &[Option<usize>]) {
    for index in 0..entries.len() {
        let prev = prevs[index].map(|prev| entries[prev].bullet.clone());
        let entry = &entries[index];
        let counter = entry
            .counter
            .as_deref()
            .filter(|counter| digits(counter).is_some());
        let bullet = match (prev, counter) {
            (Some(prev), Some(counter)) if digits(&prev).is_some() => {
                let mut bullet = prev.clone();
                bullet.replace_range(digits(&prev).unwrap_or_default(), counter);
                bullet
            }
            (Some(prev), _) => next_bullet(&prev),
            (None, Some(counter)) if digits(&entry.bullet).is_some() => {
                let mut bullet = entry.bullet.clone();
                bullet.replace_range(digits(&entry.bullet).unwrap_or_default(), counter);
                bullet
            }
            (None, _) => {
                let first = entry
                    .bullet
                    .find(|c: char| c.is_ascii_alphanumeric())
                    .map(|at| {
                        let length = if entry.bullet.as_bytes()[at].is_ascii_digit() {
                            digits(&entry.bullet[at..]).map_or(1, |run| run.len())
                        } else {
                            1
                        };
                        at..at + length
                    });
                let mut bullet = entry.bullet.clone();
                if let Some(range) = first {
                    bullet.replace_range(range, "1");
                }
                bullet
            }
        };
        entries[index].bullet = bullet_string(&bullet);
    }
}

/// Sets the checkbox of each parent that has one from its children's, the deepest first, as
/// `org-list-struct-fix-box` with no order required.
fn fix_box(entries: &mut [Entry], parents: &[Option<usize>]) {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    for (child, parent) in parents.iter().enumerate() {
        if let Some(parent) = parent {
            children[*parent].push(child);
        }
    }
    let mut boxed: Vec<usize> = (0..entries.len())
        .filter(|&parent| !children[parent].is_empty() && entries[parent].checkbox.is_some())
        .collect();
    boxed.sort_by_key(|&parent| std::cmp::Reverse(entries[parent].ind));
    for parent in boxed {
        let has = |mark: &str| {
            children[parent]
                .iter()
                .any(|&child| entries[child].checkbox.as_deref() == Some(mark))
        };
        let mark = if has("[ ]") && has("[X]") || has("[-]") {
            Some("[-]")
        } else if has("[X]") {
            Some("[X]")
        } else if has("[ ]") {
            Some("[ ]")
        } else {
            None
        };
        if let Some(mark) = mark {
            entries[parent].checkbox = Some(mark.to_owned());
        }
    }
}

/// Writes the list back after its parents became `parents`, `old` its entries before, as
/// `org-list-write-struct`: `entries` are fixed, and `lines` changed to match.
pub(crate) fn write(
    entries: &mut [Entry],
    parents: &[Option<usize>],
    old: &[Entry],
    lines: &mut Lines,
) {
    fix_ind(entries, parents, Some(2));
    fix_item_end(entries);
    let prevs = prevs(entries);
    fix_bul(entries, &prevs);
    fix_ind(entries, parents, None);
    fix_box(entries, parents);
    apply(entries, old, lines);
}

/// The edits that turn `old` into `new`, texts with the same lines: per changed line, its
/// changed part only, in order.
pub(crate) fn line_edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let mut edits = Vec::new();
    let (mut at_old, mut at_new) = (0, 0);
    // Past the lines alike at the start, which most are.
    let same = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let skip = old[..same].rfind('\n').map_or(0, |i| i + 1);
    // And how much alike they end.
    let tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    at_old += skip;
    at_new += skip;
    while at_old < old.len() || at_new < new.len() {
        let end_old = old[at_old..].find('\n').map_or(old.len(), |i| at_old + i);
        let end_new = new[at_new..].find('\n').map_or(new.len(), |i| at_new + i);
        let (line_old, line_new) = (&old[at_old..end_old], &new[at_new..end_new]);
        if line_old != line_new {
            let prefix = line_old
                .bytes()
                .zip(line_new.bytes())
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = line_old[prefix..]
                .bytes()
                .rev()
                .zip(line_new[prefix..].bytes().rev())
                .take_while(|(a, b)| a == b)
                .count();
            edits.push((
                at_old + prefix..end_old - suffix,
                line_new[prefix..line_new.len() - suffix].to_owned(),
            ));
        }
        // The rest alike: done.
        if old.len() - end_old <= tail && old.len() - end_old == new.len() - end_new {
            break;
        }
        at_old = end_old + 1;
        at_new = end_new + 1;
    }
    edits
}

/// Changes `lines` from `old` to `entries`, as `org-list-struct-apply-struct`: the lines under
/// each item shifted as its bullet's text moved, then each changed item's first line.
fn apply(entries: &[Entry], old: &[Entry], lines: &mut Lines) {
    let index_of: HashMap<usize, usize> = old
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.pos, index))
        .collect();
    // The first item, in order, to end at each offset.
    let mut first_ending: HashMap<usize, usize> = HashMap::with_capacity(old.len());
    let mut bounds: Vec<usize> = Vec::with_capacity(old.len() * 2);
    let mut ending = Ending::default();
    for before in old {
        bounds.push(before.pos);
        if !index_of.contains_key(&before.end) {
            bounds.push(before.end);
        }
        first_ending.entry(before.end).or_insert(before.pos);
        ending.push(before.end, before.pos);
    }
    bounds.sort_unstable();
    bounds.dedup();
    // Slices of lines shifted alike: (end, start, shift, the item's indentation there).
    let mut slices: Vec<(usize, usize, isize, Option<usize>)> = Vec::with_capacity(bounds.len());
    for pair in bounds.windows(2) {
        let (up, down) = (pair[0], pair[1]);
        if let Some(&index) = index_of.get(&up) {
            let (before, after) = (&old[index], &entries[index]);
            // An item's text moves as its bullet's end does.
            let shift = (after.ind + after.bullet.len()).cast_signed()
                - (before.ind + before.bullet.len()).cast_signed();
            slices.push((down, up, shift, Some(after.ind)));
        } else {
            // Text after an item's child: its least indented line goes where that child is.
            let ind = first_ending
                .get(&up)
                .and_then(|pos| index_of.get(pos))
                .map_or(0, |&index| entries[index].ind);
            let least = least_indentation(lines, up, down);
            slices.push((down, up, ind.cast_signed() - least.cast_signed(), None));
        }
    }
    for &(down, up, shift, ind) in slices.iter().rev() {
        if shift != 0 {
            shift_body(lines, down, up, shift, ind);
        }
        if let Some(&index) = index_of.get(&up)
            && entries[index] != old[index]
        {
            modify_item(lines, &entries[index], &old[index]);
        }
    }
}

/// The least indentation of the lines from `up` to `down` with text, the inside of blocks and
/// drawers aside, or a very large number if none has text.
fn least_indentation(lines: &Lines, up: usize, down: usize) -> usize {
    let mut least = usize::MAX / 2;
    let mut row = lines.row(up);
    let last = lines.starts.partition_point(|&start| start < down);
    while row < last {
        let line = &lines.lines[row];
        if !line.trim().is_empty() {
            least = least.min(columns(
                &line[..line.len() - line.trim_start_matches([' ', '\t']).len()],
            ));
            let closing = block_closing(line);
            let skip_to = |is_end: &dyn Fn(&str) -> bool| {
                (row + 1..last).find(|&next| is_end(&lines.lines[next]))
            };
            if let Some(closing) = closing {
                if let Some(end) = skip_to(&|text: &str| is_block_end(text, &closing)) {
                    row = end;
                }
            } else if is_drawer(line)
                && let Some(end) = skip_to(&|text: &str| text.trim().eq_ignore_ascii_case(":END:"))
            {
                row = end;
            }
        }
        row += 1;
    }
    least
}

/// For a line that opens a block at its very start, `#+BEGIN_NAME` or `#+BEGIN:`, what its
/// closing line has after `#+END`.
fn block_closing(line: &str) -> Option<String> {
    if !line.get(..7)?.eq_ignore_ascii_case("#+begin") {
        return None;
    }
    match line.as_bytes().get(7) {
        Some(b':') => Some(":".to_owned()),
        Some(b'_') => {
            let name: String = line[8..]
                .chars()
                .take_while(|c| !c.is_whitespace())
                .collect();
            (!name.is_empty()).then(|| format!("_{name}"))
        }
        _ => None,
    }
}

fn is_block_end(line: &str, closing: &str) -> bool {
    let text = line
        .trim_start_matches([' ', '\t'])
        .trim_end_matches([' ', '\t']);
    text.len() == 5 + closing.len()
        && text[..5].eq_ignore_ascii_case("#+END")
        && text[5..].eq_ignore_ascii_case(closing)
}

/// Whether `line` is a drawer's first line, `:NAME:` alone.
fn is_drawer(line: &str) -> bool {
    let text = line
        .trim_start_matches([' ', '\t'])
        .trim_end_matches([' ', '\t']);
    text.len() > 2
        && text.starts_with(':')
        && text.ends_with(':')
        && text[1..text.len() - 1]
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Shifts the lines with text from the last before `down` back to `up` by `shift` columns,
/// never to `ind` or before, an item's line at `up` aside, as Org's `shift-body-ind`.
fn shift_body(lines: &mut Lines, down: usize, up: usize, shift: isize, ind: Option<usize>) {
    let up_row = lines.row(up);
    let mut row = lines.starts.partition_point(|&start| start < down);
    // Back over blank lines to the last with text.
    while row > 0 && lines.lines[row - 1].trim().is_empty() {
        row -= 1;
    }
    let Some(mut row) = row.checked_sub(1) else {
        return;
    };
    let floor = ind.map_or(0, |ind| ind + 1);
    loop {
        if row < up_row || (row == up_row && item_line(&lines.lines[row]).is_some()) {
            break;
        }
        let line = &lines.lines[row];
        if !line.trim().is_empty() {
            let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
            let current = columns(&line[..blank]).cast_signed();
            let column = (current + shift)
                .max(floor.cast_signed())
                .max(0)
                .cast_unsigned();
            lines.indent_line_to(row, column);
        }
        if row == 0 {
            break;
        }
        row -= 1;
    }
}

/// Rewrites the first line of an item that changed: its bullet, its checkbox, then its
/// indentation, as Org's `modify-item`.
fn modify_item(lines: &mut Lines, entry: &Entry, old: &Entry) {
    let row = lines.row(entry.pos);
    let new_bullet = bullet_string(&entry.bullet);
    if old.bullet != new_bullet {
        let Some(parts) = item_line(&lines.lines[row]) else {
            return;
        };
        let bullet = parts.bullet;
        // A cursor in the bullet keeps the blanks after it.
        let line = lines.lines[row].clone();
        let keep = lines
            .cursors_on(row)
            .find(|column| bullet.start <= **column && **column <= bullet.end)
            .map(|&mut column| {
                let count = line[column..]
                    .bytes()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                line[column..column + count].to_owned()
            })
            .unwrap_or_default();
        lines.delete(row, bullet.clone());
        lines.insert(row, bullet.start, &new_bullet, true);
        lines.insert(row, bullet.start + new_bullet.len(), &keep, false);
    }
    let Some(parts) = item_line(&lines.lines[row]) else {
        return;
    };
    let old_box = parts
        .checkbox
        .clone()
        .map(|range| lines.lines[row][range].to_owned());
    match (&old_box, &entry.checkbox) {
        (old, new) if old == new => {}
        (Some(_), Some(new)) => {
            let range = parts.checkbox.clone().unwrap_or_default();
            lines.replace(row, range, new);
        }
        (Some(_), None) => {
            let range = parts.checkbox.clone().unwrap_or_default();
            let line = &lines.lines[row];
            let blank = line[..range.start]
                .bytes()
                .rev()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
            lines.delete(row, range.start - blank..range.end);
        }
        (None, Some(new)) => match parts.counter {
            Some(counter) => lines.insert(row, counter.end + 1, new, false),
            None => lines.insert(row, parts.bullet.end, &format!("{new} "), false),
        },
        (None, None) => {}
    }
    let line = &lines.lines[row];
    let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
    if columns(&line[..blank]) != entry.ind {
        lines.delete(row, 0..blank);
        lines.indent_from_start(row, entry.ind);
    }
}
