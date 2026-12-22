//! What a call's input asks the person, read from the input the request carries (ADR 0165, step
//! 2e-2): an `AskUserQuestion`'s questions' shape and bounds, which `questions` reads (ADR 0182),
//! and an `ExitPlanMode`'s plan, which its card shows.
//!
//! Must not depend on: `rows`, `render` or the UI; plain functions over a parsed value.
//!
//! - All of it is Claude's text, untrusted: a plan is cut to [`MAX_PLAN`] bytes, which says so.
//! - A question is its answer's key, which the CLI looks up whole: one over [`MAX_ASKED`] bytes
//!   cannot be asked, nor the call it is in (ADR 0180).

use serde_json::Value;

use super::capped;

/// The most questions one `AskUserQuestion` asks: the tool takes 1 to 4.
pub const MAX_QUESTIONS: usize = 4;
/// The most options a question offers: the tool takes 2 to 4, and its choices number 1 to 9.
pub const MAX_OPTIONS: usize = 9;
/// The most of a question's text, in bytes.
pub const MAX_ASKED: usize = 8 << 10;
/// The most of a plan kept, in bytes.
pub const MAX_PLAN: usize = 64 << 10;

/// One question an `AskUserQuestion` asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The question, whose text is also its answer's key.
    pub question: String,
    /// Its short label, if any.
    pub header: String,
    /// Each option's label and description.
    pub options: Vec<(String, String)>,
    /// It takes several options.
    pub multi: bool,
}

/// The plan an `ExitPlanMode`'s `input` gives, cut to [`MAX_PLAN`], and whether it was cut.
pub fn plan(input: &Value) -> Option<(String, bool)> {
    let plan = input.get("plan")?.as_str()?;
    let (kept, cut) = capped(plan, MAX_PLAN);
    Some((kept.to_owned(), cut))
}
