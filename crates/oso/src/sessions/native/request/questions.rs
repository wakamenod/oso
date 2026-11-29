//! A native session's questions as requests (ADR 0182, "Questions"): an `AskUserQuestion`'s
//! questions as `wire` reads them, a block a question within a block's bounds, and the answers as
//! the person gives them, one question at a time, with the history of their own words.
//!
//! Must not depend on: threads, the stream or the UI; the caller gives the input and the keys'
//! meaning, and keeps the history in memory.

#[cfg(test)]
pub(crate) mod fuzz_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::VecDeque;

use serde_json::Value;

use super::body::MAX_LINES;
use super::{Block, Request};
use crate::sessions::native::rows::Answered;
pub use crate::sessions::native::wire::card::{Asked, MAX_ASKED};
use crate::sessions::native::wire::card::{MAX_OPTIONS, MAX_QUESTIONS};
pub use crate::sessions::native::wire::questions::Unasked;
use crate::sessions::native::wire::questions::questions;
use crate::sessions::native::wire::tools::MAX_INPUT;

impl Unasked {
    /// Why, in oso's words: the bounds of a block are a request's.
    pub fn words(self) -> String {
        match self {
            Self::Large => format!(
                "its input is over {} KiB, or cannot be read",
                MAX_INPUT >> 10
            ),
            Self::Unread => "oso could not read its questions".to_owned(),
            Self::Alike => {
                "two of its questions, or of a question's options, are the same".to_owned()
            }
            Self::Joined => {
                "a question that takes several has a label that holds \", \", which joins them"
                    .to_owned()
            }
            Self::Questions(count) => {
                format!("it asks {count} questions, more than {MAX_QUESTIONS}")
            }
            Self::Options(count) => {
                format!("a question offers {count} options, more than {MAX_OPTIONS}")
            }
            Self::Long => format!("a question is over {} KiB", MAX_ASKED >> 10),
            Self::Tall => format!("a question is over {MAX_LINES} lines"),
        }
    }
}

/// The questions of an `AskUserQuestion`'s `input`, `None` if it was over what a request carries,
/// and each one's block; or why they are not asked.
pub fn read(input: Option<&Value>) -> Result<(Questions, Vec<Block>), Unasked> {
    let asked = questions(input.ok_or(Unasked::Large)?)?;
    let of = asked.len();
    let blocks = (asked.iter().enumerate())
        .map(|(at, one)| Block::question(one, (at + 1, of)).ok_or(Unasked::Tall))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((Questions::new(asked), blocks))
}

/// An `AskUserQuestion` asked as requests, one question at a time (ADR 0182, "Questions"): its
/// questions and their answers, the block of the one answered now and what of it was read, and the
/// blocks of those after it. The block shown is always that of the question answered now.
#[derive(Debug)]
pub struct Asking {
    questions: Questions,
    /// The question answered now: its block, and what of it was read.
    request: Request,
    /// The blocks of the questions after it, the next first.
    later: VecDeque<Block>,
}

impl Asking {
    /// `questions`, with a block each, from the first; `None` with no block.
    pub fn new(questions: Questions, blocks: Vec<Block>) -> Option<Self> {
        let mut later = VecDeque::from(blocks);
        let first = later.pop_front()?;
        Some(Self {
            questions,
            request: Request::new(first),
            later,
        })
    }

    /// The questions and their answers.
    pub fn questions(&self) -> &Questions {
        &self.questions
    }

    /// The block of the question answered now, and what of it was read.
    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn request_mut(&mut self) -> &mut Request {
        &mut self.request
    }

    /// Carries `step` out on the questions: as the next question is asked, its block comes in place
    /// of the one answered, nothing of it read.
    pub fn step(&mut self, step: impl FnOnce(&mut Questions) -> Step) -> Step {
        let step = step(&mut self.questions);
        if step == Step::Next
            && let Some(next) = self.later.pop_front()
        {
            self.request = Request::new(next);
        }
        debug_assert!(
            step == Step::Done
                || matches!(self.request.block.kind, super::Kind::Question { at, .. }
                    if at == self.questions.place().0),
            "the block shown is the question answered now"
        );
        step
    }
}

/// Where the mark of a question's choices is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// On the option of this index.
    Option(usize),
    /// On the answer input.
    Input,
}

/// An `AskUserQuestion`'s questions, answered one at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Questions {
    asked: Vec<Asked>,
    /// The question answered now.
    at: usize,
    /// Each question's answer, once given.
    answers: Vec<Option<String>>,
    /// The options chosen of a question that takes several, by their index.
    picked: Vec<usize>,
    /// Where the mark of the question answered now is.
    mark: Mark,
}

/// What a key in a question came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The next question is asked.
    Next,
    /// Every question is answered: send them.
    Done,
    /// An option of a question that takes several was chosen or unchosen.
    Toggled,
    /// Nothing changed: no such option, or none chosen yet.
    Nothing,
    /// Those marked were to be given, and none is.
    Unmarked,
    /// An own answer was to be given, and it holds nothing.
    Blank,
}

impl Questions {
    /// `asked`, none of it answered.
    pub fn new(asked: Vec<Asked>) -> Self {
        let answers = vec![None; asked.len()];
        Self {
            asked,
            at: 0,
            answers,
            picked: Vec::new(),
            mark: Mark::Option(0),
        }
    }

    /// The question answered now.
    pub fn current(&self) -> Option<&Asked> {
        self.asked.get(self.at)
    }

    /// All the questions.
    #[cfg(test)]
    pub fn asked(&self) -> &[Asked] {
        &self.asked
    }

    /// Which question is answered now, from 1, and of how many.
    pub fn place(&self) -> (usize, usize) {
        let of = self.asked.len();
        ((self.at + 1).min(of), of)
    }

    /// Where the mark is.
    pub fn mark(&self) -> Mark {
        self.mark
    }

    /// Moves the mark `by` options on, back if negative: past the last, to the input; from the
    /// input back, to the last. Whether it moved.
    pub fn move_mark(&mut self, by: isize) -> bool {
        let options = self.current().map_or(0, |asked| asked.options.len());
        // The input is one past the last option.
        let at = match self.mark {
            Mark::Option(at) => at,
            Mark::Input => options,
        };
        let to = at.saturating_add_signed(by).min(options);
        let mark = match to == options {
            true => Mark::Input,
            false => Mark::Option(to),
        };
        let moved = mark != self.mark;
        self.mark = mark;
        moved
    }

    /// Puts the mark on the input, as the person types. Whether it moved.
    pub fn mark_input(&mut self) -> bool {
        let moved = self.mark != Mark::Input;
        self.mark = Mark::Input;
        moved
    }

    /// `TAB`: marks or unmarks the option the mark is on, of a question that takes several.
    pub fn toggle(&mut self) -> Step {
        let Mark::Option(index) = self.mark else {
            return Step::Nothing;
        };
        match self.current() {
            Some(asked) if asked.multi => self.choose_index(index),
            _ => Step::Nothing,
        }
    }

    /// `RET` on an option: takes it, or gives those marked of a question that takes several. On
    /// the input it takes nothing.
    pub fn take(&mut self) -> Step {
        let (Mark::Option(index), Some(asked)) = (self.mark, self.current()) else {
            return Step::Nothing;
        };
        match asked.multi {
            true if self.picked.is_empty() => Step::Unmarked,
            true => self.confirm(),
            false => self.choose_index(index),
        }
    }

    /// `C-c C-c`: the person's own answer, `text`, from the input alone; those marked are not
    /// given.
    pub fn give(&mut self, text: &str) -> Step {
        if self.mark != Mark::Input || self.current().is_none() {
            return Step::Nothing;
        }
        match text.trim().is_empty() {
            true => Step::Blank,
            false => self.own(text),
        }
    }

    /// Whether option `index` is marked, of a question that takes several.
    pub fn marked(&self, index: usize) -> bool {
        self.picked.contains(&index)
    }

    /// How many options are marked.
    pub fn marked_count(&self) -> usize {
        self.picked.len()
    }

    /// The person chose the option at `index`.
    fn choose_index(&mut self, index: usize) -> Step {
        let Some(asked) = self.current() else {
            return Step::Nothing;
        };
        if index >= asked.options.len() {
            return Step::Nothing;
        }
        if asked.multi {
            match self.picked.iter().position(|&picked| picked == index) {
                Some(at) => {
                    self.picked.remove(at);
                }
                None => self.picked.push(index),
            }
            return Step::Toggled;
        }
        let label = asked.options[index].0.clone();
        self.record(label)
    }

    /// `RET`: a question that takes several is answered with those chosen, in the options'
    /// order.
    fn confirm(&mut self) -> Step {
        let Some(asked) = self.current().filter(|asked| asked.multi) else {
            return Step::Nothing;
        };
        if self.picked.is_empty() {
            return Step::Nothing;
        }
        let mut picked = self.picked.clone();
        picked.sort_unstable();
        let labels: Vec<&str> = (picked.iter())
            .filter_map(|&index| asked.options.get(index).map(|(label, _)| label.as_str()))
            .collect();
        let answer = labels.join(", ");
        self.record(answer)
    }

    /// The person answered the question in their own words.
    fn own(&mut self, text: &str) -> Step {
        let text = text.trim();
        if text.is_empty() || self.current().is_none() {
            return Step::Nothing;
        }
        self.record(text.to_owned())
    }

    fn record(&mut self, answer: String) -> Step {
        if let Some(slot) = self.answers.get_mut(self.at) {
            *slot = Some(answer);
        }
        self.picked.clear();
        self.mark = Mark::Option(0);
        self.at += 1;
        match self.at < self.asked.len() {
            true => Step::Next,
            false => Step::Done,
        }
    }

    /// Each question whole and its answer, once all are answered: what the bridge is told, and
    /// what the call's row keeps (ADR 0182, "Answered").
    pub fn answered(&self) -> Option<Vec<Answered>> {
        (self.asked.iter().zip(&self.answers))
            .map(|(asked, answer)| {
                Some(Answered {
                    header: asked.header.clone(),
                    question: asked.question.clone(),
                    options: asked.options.clone(),
                    answer: answer.clone()?,
                })
            })
            .collect()
    }

    /// What the choices say under 20 cells: which question of how many is answered now.
    pub(crate) fn title(&self) -> String {
        match self.asked.len() {
            0 | 1 => "Claude asks".to_owned(),
            count => format!("Claude asks {}/{count}", (self.at + 1).min(count)),
        }
    }
}

/// The most own answers a session's history keeps.
pub const MAX_KEPT: usize = 32;
/// The most bytes of an own answer it keeps: a longer one is not, rather than cut.
pub const MAX_KEPT_TEXT: usize = 8 << 10;

/// Where a walk of a session's own answers goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walked {
    /// The answer this far back, from 0, the newest.
    To(usize),
    /// What the input held before the walk.
    Before,
    /// Nowhere: what the echo area says.
    Edge(&'static str),
}

/// A session's own answers, the newest first, in memory only: never one that holds a secret.
#[derive(Debug, Default, Clone)]
pub struct History {
    kept: VecDeque<String>,
}

impl History {
    /// Keeps `text`, unless it is `secret`, blank, too long or the newest already. Whether it
    /// did.
    pub fn keep(&mut self, text: &str, secret: bool) -> bool {
        // Measured before it is looked through: an input may be a paste of any size.
        let kept = !secret
            && text.len() <= MAX_KEPT_TEXT
            && !text.trim().is_empty()
            && self.kept.front().is_none_or(|newest| newest != text);
        if kept {
            self.kept.truncate(MAX_KEPT - 1);
            self.kept.push_front(text.to_owned());
        }
        kept
    }

    /// Where `count` answers on from `from` goes, back if positive, as `M-p` and `M-n` walk it:
    /// `from` is how far back the walk is, none before it starts.
    pub fn walk(&self, from: Option<usize>, count: isize) -> Walked {
        let to = match from {
            None if count > 0 => count.unsigned_abs() - 1,
            None => return Walked::Edge("No later own answer"),
            Some(back) => match back.checked_add_signed(count) {
                Some(to) => to,
                // Past the newest, what the input held before the walk.
                None => return Walked::Before,
            },
        };
        match (to < self.kept.len(), self.kept.is_empty()) {
            (true, _) => Walked::To(to),
            (false, true) => Walked::Edge("No own answer given yet"),
            (false, false) => Walked::Edge("No earlier own answer"),
        }
    }

    /// The answer `nth` back, from 0, the newest.
    pub fn back(&self, nth: usize) -> Option<&str> {
        self.kept.get(nth).map(String::as_str)
    }

    /// How many it keeps.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.kept.len()
    }
}
