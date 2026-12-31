//! What `textDocument/completion` answers, read within the bounds (ADR 0138, Completion in the
//! buffer, step 9): a `CompletionList` or a list of `CompletionItem`s, at most
//! [`COMPLETION_ITEMS_MAX`] kept, in the server's order by `sortText`, then as they came.
//!
//! Must not depend on: `server`, threads or processes; this reads values, and the session
//! thread places an item's range against the text the server has.
//!
//! - A label, a `filterText` and a detail are cut to their bounds; an item whose text to insert
//!   is past [`INSERT_TEXT_BYTES_MAX`] is dropped, as a cut one would insert the wrong text.
//! - A snippet is read by `snippet` (ADR 0379). Its stops are kept of a server told that oso takes
//!   snippets, at most [`SNIPPET_PLACES_KEPT_MAX`] places of an answer. From any other server its
//!   text goes in with its placeholders' text and no stops.
//! - A told server is also told that oso indents the lines of an item's text, unless the item says
//!   that they go in as they are ([`Offered::as_is`]). Any other server's go in as they are.
//! - A `textEdit` is read by its range, or an `InsertReplaceEdit` by its insert range, as the
//!   person's text after the cursor is kept; the session thread keeps a range only on the
//!   asked position's line and around it ([`Offered::range_around`]).
//! - An item whose text to insert holds a control character other than a tab or a line feed,
//!   or a carriage return, is dropped: what it inserts shows nowhere before it goes in.

use std::ops::Range;

use serde_json::{Value, json};

use crate::json::{array, integer_in, string};
use crate::limits::{
    ADDITIONAL_EDITS_BYTES_MAX, ADDITIONAL_EDITS_MAX, COMPLETION_ITEMS_MAX, DETAIL_BYTES_MAX,
    EXTRA_EDIT_LINES_MAX, INSERT_TEXT_BYTES_MAX, LABEL_BYTES_MAX, SNIPPET_PLACES_KEPT_MAX,
    SORT_TEXT_BYTES_MAX, TRIGGERS_MAX,
};
use crate::position::Position;

use super::published::range_of;

/// A completion as the server gave it, within the bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub label: String,
    /// Its `CompletionItemKind`, 1 to 25.
    pub kind: Option<u8>,
    pub detail: String,
    /// What the typed word is matched against: its `filterText`, else none, for the label.
    pub filter: Option<String>,
    /// Its `textEdit`'s range, as the server counts it, if it has one.
    pub range: Option<(Position, Position)>,
    /// The text it inserts: its edit's, else its `insertText`, else its label.
    pub text: String,
    /// The stops of `text`, if it is a snippet's ([`super::Snippet::stops`]), else none.
    pub stops: Vec<Vec<Range<usize>>>,
    /// What those of them that are a choice offer ([`super::Snippet::choices`]).
    pub choices: super::Choices,
    /// Whether the lines of `text` go in with the indentation they have, not that of where it goes.
    pub as_is: bool,
    /// Its `additionalTextEdits`, as the server counts their ranges (step 9b).
    pub extra: Vec<Extra>,
}

/// An edit a completion makes besides its own, such as rust-analyzer's added `use` line: its
/// range as the server counts it, and its text.
pub type Extra = (Position, Position, String);

/// What a server says of its completions in `initialize`'s result (step 9b): the characters
/// that ask for them at once, each one character, and whether it resolves an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completing {
    pub triggers: Vec<char>,
    pub resolves: bool,
}

/// What `initialize`'s result says of completion: no trigger characters and no resolve for a
/// server that says nothing of it.
pub fn completing(result: &Value) -> Completing {
    let provider = (result.get("capabilities"))
        .and_then(|capabilities| capabilities.get("completionProvider"))
        .filter(|provider| provider.is_object());
    let Some(provider) = provider else {
        return Completing::default();
    };
    let triggers = (provider.get("triggerCharacters"))
        .and_then(|triggers| array(triggers, TRIGGERS_MAX))
        .unwrap_or_default()
        .iter()
        .filter_map(|trigger| {
            let mut chars = trigger.as_str()?.chars();
            let first = chars.next()?;
            // One printable character, which typing can give.
            (chars.next().is_none() && !first.is_control() && !first.is_whitespace())
                .then_some(first)
        })
        .collect();
    Completing {
        triggers,
        resolves: provider.get("resolveProvider") == Some(&Value::Bool(true)),
    }
}

/// The edits `value`, an `additionalTextEdits` list, makes: at most
/// [`ADDITIONAL_EDITS_MAX`], with at most [`ADDITIONAL_EDITS_BYTES_MAX`] of text in all, each
/// replacing at most [`EXTRA_EDIT_LINES_MAX`] lines. A list past any, or one whose text holds a
/// control character other than a tab or a line feed, gives none: a part of it could leave the
/// text broken.
pub fn extra_edits(value: Option<&Value>) -> Vec<Extra> {
    let Some(given) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    if given.len() > ADDITIONAL_EDITS_MAX {
        return Vec::new();
    }
    let mut bytes = 0usize;
    let mut edits = Vec::with_capacity(given.len());
    for edit in given {
        let Some(((start, end), text)) = edit
            .get("range")
            .and_then(range_of)
            .zip(edit.get("newText").and_then(Value::as_str))
        else {
            return Vec::new();
        };
        bytes += text.len();
        let lines = end.line.saturating_sub(start.line);
        if bytes > ADDITIONAL_EDITS_BYTES_MAX || has_controls(text) || lines > EXTRA_EDIT_LINES_MAX
        {
            return Vec::new();
        }
        edits.push((start, end, text.to_owned()));
    }
    edits
}

/// Whether `text` holds a control character other than a tab or a line feed.
pub(super) fn has_controls(text: &str) -> bool {
    text.chars()
        .any(|c| c.is_control() && c != '\t' && c != '\n')
}

/// The items of `result`, a completion answer, at `at`, taken out of it as the server gave them,
/// for their resolve.
pub fn take_items(result: Value, at: &[usize]) -> Vec<Value> {
    let mut items = match result {
        Value::Array(items) => items,
        Value::Object(mut list) => match list.remove("items") {
            Some(Value::Array(items)) => items,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    at.iter()
        .map(|&at| items.get_mut(at).map(Value::take).unwrap_or_default())
        .collect()
}

/// The edits `result`, a resolved `CompletionItem`, makes besides its own.
pub fn resolved(result: &Value) -> Vec<Extra> {
    extra_edits(result.get("additionalTextEdits"))
}

impl Offered {
    /// Its range, if it is on the line of `at`, the position asked about, and around it, as the
    /// protocol says an edit's range must be: a range elsewhere is the server's mistake, and
    /// following it would edit text the person never sees.
    pub fn range_around(&self, at: Position) -> Option<(Position, Position)> {
        let (start, end) = self.range?;
        let around = start.line == at.line
            && end.line == at.line
            && start.character <= at.character
            && at.character <= end.character;
        around.then_some((start, end))
    }
}

/// What an answer offers, whether it says the list is incomplete, so that typing asks again,
/// and how many it left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionList {
    pub items: Vec<Offered>,
    /// Where each item was in the answer's list, for its `completionItem/resolve` (step 9b).
    pub at: Vec<usize>,
    pub incomplete: bool,
    pub left: usize,
}

/// The items `result` offers. `null` offers none. `snippets` says whether the server was told that
/// oso takes them, and so whether their stops are kept.
pub fn completed(result: &Value, snippets: bool) -> CompletionList {
    let (items, incomplete) = match result {
        Value::Array(_) => (result, false),
        Value::Object(list) => (
            list.get("items").unwrap_or(&Value::Null),
            list.get("isIncomplete") == Some(&Value::Bool(true)),
        ),
        _ => return CompletionList::default(),
    };
    let Some(given) = items.as_array() else {
        return CompletionList {
            incomplete,
            ..CompletionList::default()
        };
    };
    let kept = array(items, COMPLETION_ITEMS_MAX).unwrap_or_default();
    let mut read: Vec<(Option<String>, Offered, usize)> = (kept.iter().enumerate())
        .filter_map(|(at, value)| one(value, snippets).map(|(sort, item)| (sort, item, at)))
        .collect();
    let left = given.len() - read.len();
    // The server's order: by `sortText`, else the label, then as they came.
    read.sort_by(|(a, first, _), (b, second, _)| {
        let a = a.as_deref().unwrap_or(&first.label);
        let b = b.as_deref().unwrap_or(&second.label);
        a.cmp(b)
    });
    let mut places = 0usize;
    for (_, item, _) in &mut read {
        places += item.stops.iter().map(Vec::len).sum::<usize>();
        if places > SNIPPET_PLACES_KEPT_MAX {
            item.stops = Vec::new();
            item.choices = Vec::new();
        }
    }
    let at = read.iter().map(|(_, _, at)| *at).collect();
    CompletionList {
        items: read.into_iter().map(|(_, item, _)| item).collect(),
        at,
        incomplete,
        left,
    }
}

/// The string `value` holds, if it is one.
fn text_of(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

/// The `insertTextMode` of an item whose lines go in as they are, and that of one whose lines the
/// editor indents.
const AS_IS: i64 = 1;
const INDENTED: i64 = 2;

/// An item, with its `sortText`, from a server told that oso takes snippets, or not.
fn one(value: &Value, snippets: bool) -> Option<(Option<String>, Offered)> {
    let label = string(value.get("label")?, LABEL_BYTES_MAX)?.to_owned();
    let kind = value
        .get("kind")
        .and_then(|kind| integer_in(kind, 1..=25))
        .and_then(|kind| u8::try_from(kind).ok());
    let detail = text_of(value.get("detail"))
        .map(|detail| detail[..detail.floor_char_boundary(DETAIL_BYTES_MAX)].to_owned())
        .unwrap_or_default();
    let filter = value
        .get("filterText")
        .and_then(|filter| string(filter, LABEL_BYTES_MAX))
        .map(str::to_owned);
    let sort = value
        .get("sortText")
        .and_then(|sort| string(sort, SORT_TEXT_BYTES_MAX))
        .map(str::to_owned);
    let snippet = value.get("insertTextFormat").and_then(Value::as_i64) == Some(2);
    let as_is = !snippets || value.get("insertTextMode").and_then(Value::as_i64) == Some(AS_IS);
    let edit = value.get("textEdit");
    let range = edit.and_then(|edit| range_of(edit.get("range").or_else(|| edit.get("insert"))?));
    let text = match edit {
        // An edit with no range of either kind gives nothing to insert by.
        Some(edit) => text_of(edit.get("newText")).filter(|_| range.is_some())?,
        None => text_of(value.get("insertText")).unwrap_or(&label),
    };
    if text.len() > INSERT_TEXT_BYTES_MAX || has_controls(text) {
        return None;
    }
    // jdtls gives the whole snippet to match by, with the names of the arguments.
    let filter = filter.map(|filter| {
        let whole = snippet && filter == text;
        if whole {
            before_opener(text).to_owned()
        } else {
            filter
        }
    });
    let (text, stops, choices) = if snippet {
        let read = super::snippet::snippet(text);
        match snippets {
            true => (read.text, read.stops, read.choices),
            false => (read.text, Vec::new(), Vec::new()),
        }
    } else {
        (text.to_owned(), Vec::new(), Vec::new())
    };
    Some((
        sort,
        Offered {
            label,
            kind,
            detail,
            filter,
            range,
            text,
            stops,
            choices,
            as_is,
            extra: extra_edits(value.get("additionalTextEdits")),
        },
    ))
}

/// A snippet's `source` up to its first opener, stop or blank: the name it starts with. All of it if
/// it starts with none.
fn before_opener(source: &str) -> &str {
    let end = source.find(|c: char| "(<{$;".contains(c) || c.is_whitespace());
    match end {
        Some(end) if end > 0 => &source[..end],
        _ => source,
    }
}

/// The word an item's kind is shown as, as Corfu's kind margin names it.
pub fn kind_name(kind: u8) -> &'static str {
    match kind {
        1 => "text",
        2 => "method",
        3 => "function",
        4 => "constructor",
        5 => "field",
        6 => "variable",
        7 => "class",
        8 => "interface",
        9 => "module",
        10 => "property",
        11 => "unit",
        12 => "value",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        16 => "color",
        17 => "file",
        18 => "reference",
        19 => "folder",
        20 => "enum member",
        21 => "constant",
        22 => "struct",
        23 => "event",
        24 => "operator",
        25 => "type parameter",
        _ => "",
    }
}

/// Why completions are asked for, as the protocol's `triggerKind` (step 9b): invoked, by the
/// person's `C-M-i` or typing that rested, one of the server's trigger characters typed, or
/// typing on in a list the server said is incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Invoked {
    #[default]
    Invoked,
    Character(char),
    Incomplete,
}

/// What oso claims of completion: snippets, and lines it indents, only to a server whose entry says
/// so, `snippets` (ADR 0379), and the edits besides an item's own resolved (step 9b).
pub(super) fn claims(snippets: bool) -> Value {
    let mut claims = json!({
        "completionItem": {
            "snippetSupport": snippets,
            "insertReplaceSupport": true,
            "resolveSupport": {"properties": ["additionalTextEdits"]},
        },
        "contextSupport": true,
    });
    if snippets {
        claims["insertTextMode"] = json!(INDENTED);
        claims["completionItem"]["insertTextModeSupport"] = json!({"valueSet": [AS_IS, INDENTED]});
    }
    claims
}

/// The parameters of `textDocument/completion` at `position` in `uri`, asked as `invoked` says.
pub fn completion_params(uri: &str, position: Position, invoked: Invoked) -> Value {
    let mut params = super::position_params(uri, position);
    params["context"] = match invoked {
        Invoked::Invoked => json!({"triggerKind": 1}),
        Invoked::Character(c) => json!({"triggerKind": 2, "triggerCharacter": c.to_string()}),
        Invoked::Incomplete => json!({"triggerKind": 3}),
    };
    params
}

#[cfg(test)]
mod tests;
