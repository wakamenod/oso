//! The completion popup's order (ADR 0238, as Corfu's `corfu-move-to-front` `prefix`): an exact
//! match of the input first, then the matches whose text starts with it, then the rest, each in
//! the order given.
//!
//! Must not depend on: `editor`; the popup says when, after each input it matches.
//!
//! The test is case-sensitive, as Emacs's `completion-ignore-case` is nil by default, whatever
//! the matcher's smart case. Matching narrows over the matches in the order they show, so the
//! two groups are put back in the order given each time, not kept from the input before.
//!
//! The wheel scrolls the popup's rows here too, as only the popup's are (ADR 0269).

use super::Candidates;
use super::merge::exact_in;

impl Candidates {
    /// Puts the matches whose text starts with the input matched last ahead of the rest, each
    /// group in the order given, and an exact match first of all, for a list in the order given
    /// ([`Candidates::in_given_order`]). Nothing changes while nothing is typed or the order is
    /// already so, so the selection stays.
    pub(crate) fn prefix_first(&mut self) {
        debug_assert!(self.given_order, "for a list in the order given");
        let Some(input) = self.input.as_deref().filter(|input| !input.is_empty()) else {
            return;
        };
        let starts = |index: &u32| self.items[*index as usize].text().starts_with(input);
        // In the order given an index's place is the index itself (`in_given_order`).
        let (mut front, mut back): (Vec<u32>, Vec<u32>) =
            self.matches.iter().copied().partition(starts);
        front.sort_unstable();
        back.sort_unstable();
        if front.iter().chain(&back).eq(self.matches.iter()) {
            return;
        }
        front.append(&mut back);
        self.matches = front.into();
        self.exact = exact_in(&self.items, &self.matches, Some(input));
    }

    /// Puts the matches `score` gives a score ahead of the rest, the lowest score first, a tie
    /// in the order they show, and the rest after them as they show, for a list in the order
    /// given (ADR 0295): the items the person chose before. An exact match of the input still
    /// shows first of all. Call it after [`Candidates::prefix_first`].
    pub(crate) fn chosen_first(&mut self, score: impl Fn(usize) -> Option<i64>) {
        debug_assert!(self.given_order, "for a list in the order given");
        let mut chosen: Vec<(i64, usize, u32)> = (self.matches.iter().enumerate())
            .filter_map(|(place, &index)| Some((score(index as usize)?, place, index)))
            .collect();
        if chosen.is_empty() {
            return;
        }
        chosen.sort_unstable();
        let mut order: Vec<u32> = chosen.iter().map(|&(_, _, index)| index).collect();
        let mut taken = vec![false; self.items.len()];
        for &index in &order {
            taken[index as usize] = true;
        }
        order.extend(self.matches.iter().filter(|&&index| !taken[index as usize]));
        if order.iter().eq(self.matches.iter()) {
            return;
        }
        self.matches = order.into();
        let input = self.input.as_deref().filter(|input| !input.is_empty());
        self.exact = exact_in(&self.items, &self.matches, input);
    }

    /// Puts the matches that `own` says are the person's own and that start with the input ahead of the
    /// rest, both as they show; an exact match of the input still shows before one that is not (ADR
    /// 0383). Nothing changes while nothing is typed. Call it after [`Candidates::chosen_first`].
    pub(crate) fn own_first(&mut self, own: impl Fn(usize) -> bool) {
        debug_assert!(self.given_order, "for a list in the order given");
        let Some(input) = self.input.as_deref().filter(|input| !input.is_empty()) else {
            return;
        };
        if !self.matches.iter().any(|&index| own(index as usize)) {
            return;
        }
        let mut order: Vec<u32> = self.matches.to_vec();
        order.sort_by_key(|&index| {
            let text = self.items[index as usize].text();
            (
                text != input,
                !(own(index as usize) && text.starts_with(input)),
            )
        });
        if order.iter().eq(self.matches.iter()) {
            return;
        }
        self.matches = order.into();
        self.exact = exact_in(&self.items, &self.matches, Some(input));
    }

    /// Moves the `rows` rows shown `by` rows, down the list for a positive `by`, no further than
    /// its first and last rows, and keeps the selection among them, as point stays in a
    /// window's view: for the wheel over the popup (ADR 0269). Whether they moved.
    pub(crate) fn scroll(&mut self, by: isize, rows: usize) -> bool {
        let last = self.matches.len().saturating_sub(rows);
        let top = self.top.saturating_add_signed(by).min(last);
        if rows == 0 || top == self.top {
            return false;
        }
        self.top = top;
        if !self.on_input && !self.matches.is_empty() {
            let bottom = (top + rows).min(self.matches.len()) - 1;
            let kept = self.selected.clamp(top, bottom);
            if kept != self.selected {
                self.select(kept);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
