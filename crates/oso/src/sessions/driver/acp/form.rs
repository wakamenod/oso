//! `elicitation/create`: a form the agent asks the person to fill, such as its questions, and
//! oso's answer (ADR 0341).
//!
//! Must not depend on: threads or the UI; plain functions over a parsed value.
//!
//! - Only a form is served, as oso offers nothing else: a request to open an address is refused.
//! - A form's fields are read whole or not at all. A field left out could be one the agent needs, or one
//!   the person should know is asked. One whose fields cannot be read is open all the same, for the
//!   driver to decline: what an agent does after an error is not known.
//! - A parsed object does not keep its keys' order, and the order is the order to ask in, so
//!   the keys are read once more from the line ([`keys`]).
//! - What the schema asks of a value is read as far as a prompt can help with it; the agent
//!   checks the answer itself.

use serde_json::{Map, Value, json};

use super::fields::{List, MAX_FIELD, Text, id, list, string, text};
use super::{Id, name, result_line};

/// The most fields of a form: more than a question's float has room for, so that what is over that can say
/// how many there are.
pub const MAX_FIELDS: usize = 256;
/// The most choices of a field.
pub const MAX_CHOICES: usize = 256;

/// A form to fill.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub id: Id,
    /// The session it is about, if it is about one.
    pub session: Option<String>,
    /// The tool call that asks, if it says.
    pub call: Option<String>,
    pub message: Text,
    /// Its fields, in the form's order; `None` if they cannot be read.
    pub fields: Option<Vec<Field>>,
}

/// A field of a form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    pub title: Text,
    pub description: Text,
    pub required: bool,
    pub takes: Takes,
}

/// What a field takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Takes {
    /// Text, of the format it names, such as `email`.
    Text {
        format: Option<String>,
    },
    /// One of these.
    One(Vec<Choice>),
    /// Any of these, so many at least and at most.
    Many {
        choices: Vec<Choice>,
        least: Option<u64>,
        most: Option<u64>,
    },
    Integer,
    Number,
    Flag,
}

/// A choice of a field: what is sent, and what is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub title: Text,
    pub description: Text,
}

/// What the person gave a field.
#[derive(Clone, Debug, PartialEq)]
pub enum Given {
    Text(String),
    Many(Vec<String>),
    Integer(i64),
    Number(f64),
    Flag(bool),
}

impl Form {
    /// The line that sends what the person gave, by the fields' keys; a key that is none of
    /// the form's, or a number that is not finite, is left out.
    pub fn accept(&self, given: &[(String, Given)]) -> String {
        let known = |key: &str| self.fields.iter().flatten().any(|field| field.key == key);
        let content: Map<String, Value> = (given.iter())
            // JSON has no number that is not finite.
            .filter(|(_, given)| !matches!(given, Given::Number(number) if !number.is_finite()))
            .filter(|(key, _)| known(key))
            .map(|(key, given)| {
                let value = match given {
                    Given::Text(text) => json!(text),
                    Given::Many(many) => json!(many),
                    Given::Integer(number) => json!(number),
                    Given::Number(number) => json!(number),
                    Given::Flag(flag) => json!(flag),
                };
                (key.clone(), value)
            })
            .collect();
        result_line(&self.id, &json!({ "action": "accept", "content": content }))
    }

    /// The line that says the person will not answer.
    pub fn decline(&self) -> String {
        result_line(&self.id, &json!({ "action": "decline" }))
    }

    /// The line that says the form was put away with no choice made.
    pub fn cancel(&self) -> String {
        result_line(&self.id, &json!({ "action": "cancel" }))
    }
}

/// The parameters of the form that `line` asks for; `None` for another mode.
pub(super) fn read(request: &Id, params: &Map<String, Value>, line: &[u8]) -> Option<Form> {
    if string(params, "mode") != Some("form") {
        return None;
    }
    Some(Form {
        id: request.clone(),
        session: id(params, "sessionId"),
        call: id(params, "toolCallId"),
        message: text(params, "message", MAX_FIELD).unwrap_or_default(),
        fields: fields(params, line),
    })
}

/// The fields of the form that `line` asks for, whose parameters are `params`; `None` if one of them
/// cannot be read.
fn fields(params: &Map<String, Value>, line: &[u8]) -> Option<Vec<Field>> {
    let schema = params.get("requestedSchema")?.as_object()?;
    let none = Map::new();
    let properties = match schema.get("properties") {
        None | Some(Value::Null) => &none,
        Some(properties) => properties.as_object()?,
    };
    if properties.len() > MAX_FIELDS {
        return None;
    }
    let required = schema.get("required").and_then(Value::as_array);
    let required = |key: &str| {
        required.is_some_and(|keys| keys.iter().any(|other| other.as_str() == Some(key)))
    };
    let mut fields = (properties.iter())
        .map(|(key, field)| read_field(key, required(key), field.as_object()?))
        .collect::<Option<Vec<_>>>()?;
    let keys = keys(line);
    fields.sort_by_key(|field| keys.iter().position(|key| *key == field.key));
    Some(fields)
}

/// Where a form's fields are in its line.
const FIELDS: [&str; 3] = ["params", "requestedSchema", "properties"];

/// The keys of the form's fields in the order of `line`, which was read as JSON before: each
/// once, and at most [`MAX_FIELDS`].
fn keys(line: &[u8]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // The key under way at each level, none in a list.
    let mut path: Vec<Option<String>> = Vec::new();
    let mut at = 0;
    while let Some(byte) = line.get(at) {
        let start = at;
        at += 1;
        match byte {
            b'{' | b'[' => path.push(None),
            b'}' | b']' => drop(path.pop()),
            b'"' => {
                while line.get(at).is_some_and(|byte| *byte != b'"') {
                    at += if line[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
                let next = line.get(at..).unwrap_or_default().trim_ascii_start();
                // Only a key has a colon after it. Deeper ones are not looked at.
                if next.first() != Some(&b':') || path.len() > FIELDS.len() + 1 {
                    continue;
                }
                let key = serde_json::from_slice::<String>(&line[start..at]).ok();
                let within = path.iter().rev().skip(1).rev().map(Option::as_deref);
                let new = key.as_ref().filter(|key| !found.contains(key));
                if found.len() < MAX_FIELDS && within.eq(FIELDS.map(Some)) {
                    found.extend(new.cloned());
                }
                if let Some(level) = path.last_mut() {
                    *level = key;
                }
            }
            _ => {}
        }
    }
    found
}

fn read_field(key: &str, required: bool, field: &Map<String, Value>) -> Option<Field> {
    let count = |key: &str| field.get(key).and_then(Value::as_u64);
    Some(Field {
        key: super::fields::usable(key)?.to_owned(),
        title: text(field, "title", MAX_FIELD).unwrap_or_default(),
        description: text(field, "description", MAX_FIELD).unwrap_or_default(),
        required,
        takes: match string(field, "type")? {
            "string" => match choices(field, "oneOf")? {
                Some(choices) => Takes::One(choices),
                None => Takes::Text {
                    format: string(field, "format").map(name),
                },
            },
            "array" => Takes::Many {
                choices: choices(field.get("items")?.as_object()?, "anyOf")??,
                least: count("minItems"),
                most: count("maxItems"),
            },
            "integer" => Takes::Integer,
            "number" => Takes::Number,
            "boolean" => Takes::Flag,
            _ => return None,
        },
    })
}

/// The choices of `field`, titled in `titled` or plain in `enum`: `Some(None)` when it has
/// neither, `None` when one of them cannot be read.
fn choices(field: &Map<String, Value>, titled: &str) -> Option<Option<Vec<Choice>>> {
    let given = |key: &str| field.get(key).is_some_and(|value| !value.is_null());
    if given(titled) {
        let List { read, unread } = list(field, titled, MAX_CHOICES, |choice| {
            let value = string(choice, "const")?;
            Some(Choice {
                value: sent(value)?,
                title: text(choice, "title", MAX_FIELD).unwrap_or_else(|| shown(value)),
                description: text(choice, "description", MAX_FIELD).unwrap_or_default(),
            })
        })?;
        return (unread == 0).then_some(Some(read));
    }
    if !given("enum") {
        return Some(None);
    }
    let values = field.get("enum")?.as_array()?;
    if values.len() > MAX_CHOICES {
        return None;
    }
    let plain = values.iter().map(|value| {
        let value = value.as_str()?;
        Some(Choice {
            value: sent(value)?,
            title: shown(value),
            description: Text::default(),
        })
    });
    plain.collect::<Option<Vec<_>>>().map(Some)
}

/// A choice's value, which may be a label in any script, whole; `None` when it is too long.
fn sent(value: &str) -> Option<String> {
    (value.len() <= MAX_FIELD).then(|| value.to_owned())
}

fn shown(value: &str) -> Text {
    Text::new(value, MAX_FIELD)
}
