//! What a prompt keeps of what it reads besides its answer: the default the host gave it
//! (ADR 0138, step 14; ADR 0315, step 6), and what a date prompt's answer was last read as
//! (ADR 0193).
//!
//! Must not depend on: `editor`, `command` or `keymap`.

use crate::date::Date;

/// A prompt's default and how it is used (ADR 0315, step 6).
pub(crate) struct Offer {
    pub(crate) text: Box<str>,
    /// Whether `M-n` put it in the answer.
    pub(crate) in_answer: bool,
    pub(crate) by: OfferedBy,
}

/// How a prompt's default came, which says what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OfferedBy {
    /// `Editor::offer_prompt_default`: shown dim while the answer is empty, which `RET` then
    /// takes, and given by `M-n`.
    Offer,
    /// `Editor::fill_prompt`: the answer opens holding it, a value to edit, and `M-p` gives an
    /// empty one back. It is no default: an empty answer stays empty.
    Fill,
    /// `Editor::say_prompt_default`: shown dim while the answer is empty, which `RET` gives as
    /// it is, empty, for the command to take its own default; `M-n` walks the history.
    Say,
}

/// What a date prompt's answer was last read as (ADR 0193).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DateRead {
    /// The day its calendar selects: the last its answer named, or one a key moved to.
    pub(crate) selected: Date,
    /// The revision of its buffer that was read.
    pub(crate) read_at: u64,
    /// Whether the answer named a date then.
    pub(crate) named: bool,
}
