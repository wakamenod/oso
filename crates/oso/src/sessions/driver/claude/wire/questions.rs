//! What a question's request asks (ADR 0182, "Questions"): an `AskUserQuestion`'s questions, read
//! whole from the input the request carries, or why they cannot be asked.
//!
//! Must not depend on: `request`, `rows`, `render` or the UI; plain functions over a parsed value.
//!
//! - Nothing is cut: questions over a bound are denied unasked, as are those that cannot be read
//!   as the tool's, and those whose answers could not be told apart, two questions of the same
//!   text, as the CLI looks an answer up by it, two options of the same label, as the answer is
//!   the label, and a label that holds `, ` of a question that takes several, as the CLI joins
//!   those taken by it.

use serde_json::Value;

use super::card::{Asked, MAX_ASKED, MAX_OPTIONS, MAX_QUESTIONS};

/// Why questions are denied unasked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unasked {
    /// Its input is over what a request carries, or there is none.
    Large,
    /// Its input is not as the tool's.
    Unread,
    /// Two of its questions, or of a question's options, read the same.
    Alike,
    /// A question that takes several has a label that holds `, `, by which the CLI joins those
    /// taken: one taken could read as several.
    Joined,
    /// It asks this many questions.
    Questions(usize),
    /// A question offers this many options.
    Options(usize),
    /// A question's text is over [`MAX_ASKED`].
    Long,
    /// A question's block would be over the lines a block shows.
    Tall,
}

/// The questions of an `AskUserQuestion`'s `input`, whole, or why they are not asked.
pub fn questions(input: &Value) -> Result<Vec<Asked>, Unasked> {
    let listed = (input.get("questions").and_then(Value::as_array)).ok_or(Unasked::Unread)?;
    if listed.len() > MAX_QUESTIONS {
        return Err(Unasked::Questions(listed.len()));
    }
    let mut asked: Vec<Asked> = Vec::with_capacity(listed.len());
    for question in listed {
        let one = one(question)?;
        // Its answer is looked up by its text.
        if asked.iter().any(|other| other.question == one.question) {
            return Err(Unasked::Alike);
        }
        asked.push(one);
    }
    match asked.is_empty() {
        true => Err(Unasked::Unread),
        false => Ok(asked),
    }
}

/// One question as the tool has it, whole: a text and options, each with a label, none the same.
fn one(question: &Value) -> Result<Asked, Unasked> {
    let text = |value: &Value, key: &str, needed: bool| match value.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        None if !needed => Ok(String::new()),
        _ => Err(Unasked::Unread),
    };
    let asked = text(question, "question", true)?;
    if asked.len() > MAX_ASKED {
        return Err(Unasked::Long);
    }
    let listed = (question.get("options").and_then(Value::as_array)).ok_or(Unasked::Unread)?;
    if listed.len() > MAX_OPTIONS {
        return Err(Unasked::Options(listed.len()));
    }
    let mut options: Vec<(String, String)> = Vec::with_capacity(listed.len());
    for option in listed {
        let label = text(option, "label", true)?;
        if label.trim().is_empty() {
            return Err(Unasked::Unread);
        }
        if options.iter().any(|(other, _)| *other == label) {
            return Err(Unasked::Alike);
        }
        options.push((label, text(option, "description", false)?));
    }
    let multi = match question.get("multiSelect") {
        None => false,
        Some(Value::Bool(multi)) => *multi,
        Some(_) => return Err(Unasked::Unread),
    };
    if multi && options.iter().any(|(label, _)| label.contains(", ")) {
        return Err(Unasked::Joined);
    }
    if asked.trim().is_empty() || options.is_empty() {
        return Err(Unasked::Unread);
    }
    Ok(Asked {
        question: asked,
        header: text(question, "header", false)?,
        options,
        multi,
    })
}
