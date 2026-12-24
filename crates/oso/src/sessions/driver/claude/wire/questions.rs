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
//! - A question is its answer's key, which the CLI looks up whole: one over [`MAX_ASKED`] bytes
//!   cannot be asked, nor the call it is in (ADR 0180).
//! - The answers give the whole input back, so every other field that holds something is read, of an
//!   option, a question or the request. Not Claude's own `answers`, nor its `annotations`
//!   on them, which are never sent.

use serde_json::Value;

use super::request::holding;
use crate::sessions::driver::event::ask::{
    Choices, MAX_ASKED, MAX_OPTIONS, MAX_QUESTIONS, Of, Part, Unasked,
};
use crate::sessions::driver::event::call::MAX_INPUT;

/// The questions of an `AskUserQuestion`'s `input`, whole, or why they are not asked.
pub fn questions(input: &Value) -> Result<Vec<Choices>, Unasked> {
    let listed = (input.get("questions").and_then(Value::as_array)).ok_or(Unasked::Unread)?;
    if listed.len() > MAX_QUESTIONS {
        return Err(Unasked::Questions(listed.len()));
    }
    let mut asked: Vec<Choices> = Vec::with_capacity(listed.len());
    let mut room = MAX_INPUT;
    for question in listed {
        let one = one(question, &mut room)?;
        // Its answer is looked up by its text.
        if asked.iter().any(|other| other.question == one.question) {
            return Err(Unasked::Alike);
        }
        asked.push(one);
    }
    let last = asked.last_mut().ok_or(Unasked::Unread)?;
    let own = ["questions", "answers", "annotations"];
    (last.others).extend(others(input, &own, Of::Request, &mut room));
    Ok(asked)
}

/// The fields of `value` but its `own` that hold something, each `of` it.
fn others(
    value: &Value,
    own: &[&str],
    of: Of,
    room: &mut usize,
) -> impl Iterator<Item = (Of, Part)> {
    let fields = value.as_object().map(|value| holding(value, own, room));
    (fields.unwrap_or_default().into_iter()).map(move |field| (of, field))
}

/// One question as the tool has it, whole: a text and options, each with a label, none the same.
fn one(question: &Value, room: &mut usize) -> Result<Choices, Unasked> {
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
    let own = ["question", "header", "options", "multiSelect"];
    let mut beside: Vec<(Of, Part)> = others(question, &own, Of::Question, room).collect();
    for (at, option) in listed.iter().enumerate() {
        let label = text(option, "label", true)?;
        if label.trim().is_empty() {
            return Err(Unasked::Unread);
        }
        if options.iter().any(|(other, _)| *other == label) {
            return Err(Unasked::Alike);
        }
        options.push((label, text(option, "description", false)?));
        let own = ["label", "description"];
        beside.extend(others(option, &own, Of::Option(at), room));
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
    Ok(Choices {
        question: asked,
        header: text(question, "header", false)?,
        options,
        multi,
        others: beside,
    })
}
