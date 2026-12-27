//! A call's questions answered together in one float (ADR 0310): each question's picks or the
//! person's own words, the spot the float's mark is on, and the answers once every question has
//! one.
//!
//! Must not depend on: the app, the UI, the clock or the gate; the caller checks a send, and a pick
//! that sends, before it asks this.
//!
//! - The spots are, in order, each question's options and its `Other` row, then `Send`, which a
//!   call of one single-choice question has none of: there a pick sends. A question may have no
//!   options, and then its own words are its answer, so such a call has a `Send`.
//! - Taking an option of a single-choice question replaces its pick and drops its own words, and
//!   own words drop its pick. Taking an option of a multi one toggles it, and own words are added
//!   to its picks: neither drops the other.
//! - A question is answered by its picks in the options' order, then its own words, joined by
//!   `", "` as the CLI reads them.

#[cfg(test)]
mod tests;

use crate::sessions::driver::event::ask::{Choices, QuestionAnswer};
use crate::sessions::native::rows::Answered;

/// Where the float's mark is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// On `option` of `question`, both from 0.
    Option { question: usize, option: usize },
    /// On the `Other` row of this question.
    Other(usize),
    /// On the `Send` row.
    Send,
}

impl Spot {
    /// The question it is in: none on `Send`.
    pub fn question(self) -> Option<usize> {
        match self {
            Self::Option { question, .. } | Self::Other(question) => Some(question),
            Self::Send => None,
        }
    }
}

/// What a key in the float came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// An option of a single-choice question was taken.
    Taken,
    /// An option of a multi-choice question was toggled.
    Toggled,
    /// The pick of a call of one single-choice question was taken, and sends.
    Sends,
    /// The `Other` row of this question was taken: its prompt reads the person's words.
    Other(usize),
    /// `Send` was taken.
    Send,
    /// The question at the mark has no option of this number, from 1.
    NoOption(usize),
    /// Nothing: no question at the mark.
    Nothing,
}

/// The first spot of `asked`, the question `question`.
fn first(asked: &Choices, question: usize) -> Spot {
    match asked.options.is_empty() {
        true => Spot::Other(question),
        false => Spot::Option {
            question,
            option: 0,
        },
    }
}

/// A call's questions and what the person picked of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picks {
    asked: Vec<Choices>,
    /// Each question's options picked, by their index, in the options' order.
    picked: Vec<Vec<usize>>,
    /// Each question's own words: in place of a single-choice question's pick, after a multi one's
    /// picks.
    own: Vec<Option<String>>,
    spot: Spot,
}

impl Picks {
    /// `asked`, nothing picked, the mark on the first spot.
    pub fn new(asked: Vec<Choices>) -> Self {
        let count = asked.len();
        let spot = asked.first().map_or(Spot::Send, |asked| first(asked, 0));
        Self {
            asked,
            picked: vec![Vec::new(); count],
            own: vec![None; count],
            spot,
        }
    }

    /// The questions.
    pub fn asked(&self) -> &[Choices] {
        &self.asked
    }

    /// Where the mark is.
    pub fn spot(&self) -> Spot {
        self.spot
    }

    /// Whether a pick sends, as there is no `Send`: a call of one single-choice question.
    pub fn sends_on_pick(&self) -> bool {
        matches!(&self.asked[..], [one] if !one.multi && !one.options.is_empty())
    }

    /// Whether `option` of `question` is picked.
    pub fn picked(&self, question: usize, option: usize) -> bool {
        self.picked
            .get(question)
            .is_some_and(|picked| picked.contains(&option))
    }

    /// The person's own words for `question`, if any.
    pub fn own(&self, question: usize) -> Option<&str> {
        self.own.get(question)?.as_deref()
    }

    /// Every spot, in the float's order.
    pub fn spots(&self) -> Vec<Spot> {
        let mut spots = Vec::new();
        for (question, asked) in self.asked.iter().enumerate() {
            spots.extend((0..asked.options.len()).map(|option| Spot::Option { question, option }));
            spots.push(Spot::Other(question));
        }
        if !self.sends_on_pick() {
            spots.push(Spot::Send);
        }
        spots
    }

    /// Moves the mark `by` spots on, back if negative, stopping at the ends. Whether it moved.
    pub fn move_spot(&mut self, by: isize) -> bool {
        let spots = self.spots();
        let at = spots
            .iter()
            .position(|&spot| spot == self.spot)
            .unwrap_or(0);
        let to = at
            .saturating_add_signed(by)
            .min(spots.len().saturating_sub(1));
        self.go(spots.get(to).copied())
    }

    /// Moves the mark to the first spot of the question `by` questions on, back if negative,
    /// stopping at the first and the last. From `Send`, back goes to the last question. Whether
    /// it moved.
    pub fn jump(&mut self, by: isize) -> bool {
        let last = self.asked.len().saturating_sub(1);
        let to = match self.spot.question() {
            Some(question) => question.saturating_add_signed(by).min(last),
            None if by < 0 => last.saturating_add_signed(by + 1),
            None => return false,
        };
        self.go_to(to)
    }

    /// Puts the mark on `spot`, if it is one of the float's, as a press on its row does. Whether it
    /// moved.
    pub fn mark(&mut self, spot: Spot) -> bool {
        let found = self.spots().contains(&spot);
        found && self.go(Some(spot))
    }

    /// Moves the mark to the first spot of `question`. Whether it moved.
    pub fn go_to(&mut self, question: usize) -> bool {
        let to = self.asked.get(question).map(|asked| first(asked, question));
        self.go(to)
    }

    fn go(&mut self, to: Option<Spot>) -> bool {
        match to {
            Some(spot) if spot != self.spot => {
                self.spot = spot;
                true
            }
            _ => false,
        }
    }

    /// `RET` or `SPC` at the mark.
    pub fn take(&mut self) -> Step {
        match self.spot {
            Spot::Option { question, option } => self.choose(question, option),
            Spot::Other(question) => Step::Other(question),
            Spot::Send => Step::Send,
        }
    }

    /// A digit, `number` from 1: option `number` of the question at the mark, as `RET` on it. The
    /// mark goes to it.
    pub fn pick(&mut self, number: usize) -> Step {
        let Some(question) = self.spot.question() else {
            return Step::Nothing;
        };
        let options = self
            .asked
            .get(question)
            .map_or(0, |asked| asked.options.len());
        if number == 0 || number > options {
            return Step::NoOption(number);
        }
        let option = number - 1;
        self.spot = Spot::Option { question, option };
        self.choose(question, option)
    }

    fn choose(&mut self, question: usize, option: usize) -> Step {
        let (Some(asked), Some(picked)) = (self.asked.get(question), self.picked.get_mut(question))
        else {
            return Step::Nothing;
        };
        if option >= asked.options.len() {
            return Step::Nothing;
        }
        if asked.multi {
            match picked.iter().position(|&at| at == option) {
                Some(at) => {
                    picked.remove(at);
                }
                None => {
                    picked.push(option);
                    picked.sort_unstable();
                }
            }
            return Step::Toggled;
        }
        *picked = vec![option];
        self.own[question] = None;
        match self.sends_on_pick() {
            true => Step::Sends,
            false => Step::Taken,
        }
    }

    /// The person's own words for `question`, from its `Other` prompt: they replace a single-choice
    /// question's pick, and are added to a multi one's picks. Blank words take the own answer away
    /// and keep the picks. Whether anything changed.
    pub fn set_own(&mut self, question: usize, text: &str) -> bool {
        let Some(own) = self.own.get_mut(question) else {
            return false;
        };
        let text = text.trim();
        if text.is_empty() {
            return own.take().is_some();
        }
        if own.as_deref() == Some(text) {
            return false;
        }
        *own = Some(text.to_owned());
        if !self.asked[question].multi {
            self.picked[question].clear();
        }
        true
    }

    /// The answer to `question` in one text, once it has one: its picks, then its own words.
    pub fn answer(&self, question: usize) -> Option<String> {
        self.given_to(question).map(|given| given.joined())
    }

    /// The answer to `question`, its picks and its own words apart, once it has one.
    fn given_to(&self, question: usize) -> Option<QuestionAnswer> {
        let asked = self.asked.get(question)?;
        let picked: Vec<String> = (self.picked.get(question)?.iter())
            .filter_map(|&at| asked.options.get(at).map(|(label, _)| label.clone()))
            .collect();
        let own = self.own(question).map(str::to_owned);
        (!picked.is_empty() || own.is_some()).then(|| QuestionAnswer {
            question: asked.question.clone(),
            picked,
            own,
        })
    }

    /// The answer to every question, once each has one: what the agent is told.
    pub fn given(&self) -> Option<Vec<QuestionAnswer>> {
        (0..self.asked.len())
            .map(|question| self.given_to(question))
            .collect()
    }

    /// How many questions have an answer.
    pub fn answered_count(&self) -> usize {
        (0..self.asked.len())
            .filter(|&question| self.answer(question).is_some())
            .count()
    }

    /// The first question with no answer yet.
    pub fn unanswered(&self) -> Option<usize> {
        (0..self.asked.len()).find(|&question| self.answer(question).is_none())
    }

    /// Each question whole and its answer, once each has one: what the call's row keeps (ADR 0182, "Answered").
    pub fn answered(&self) -> Option<Vec<Answered>> {
        (self.asked.iter().enumerate())
            .map(|(question, asked)| {
                Some(Answered {
                    header: asked.header.clone(),
                    question: asked.question.clone(),
                    options: asked.options.clone(),
                    answer: self.answer(question)?,
                })
            })
            .collect()
    }
}
