//! `browser_fill` (ADR 0276, step 3): several fields of an agent's page filled by one fixed act,
//! all or none, then one click or the last field's form sent; and what the acts' refusals say.
//!
//! Must not depend on: CEF's own types; the browser crate writes the call.
//!
//! - Every field's node, and the one to click, is resolved in the page's isolated world before
//!   the act; the act checks each before it sets any (`fillAll` in `agent.js`), so a refused
//!   field fills none, and the reply names each refused one by its ref.
//! - The reply says, for each field, `kept`: whether it still holds what was put in it once the
//!   page settled, never what it holds; `null` once a new document came.
//! - `*Browser log*` gets one row: how many fields, each one's character count, and its click or
//!   submit; never what was typed.

use serde_json::{Value, json};

use super::acting::Act;
use crate::app::App;

/// The refusals of a fixed act, by the name its answer gives, and what the agent is told.
pub(super) const REFUSALS: [(&str, &str); 8] = [
    ("gone", "the node is gone: read the page again"),
    (
        "hidden",
        "the node is not shown: it has no size on the page",
    ),
    (
        "covered",
        "something else covers the node's middle: scroll, or read the page again",
    ),
    ("notField", "the node is no field one types in"),
    (
        "guarded",
        "the person lent this page: a password or a payment card field is theirs to fill",
    ),
    (
        "frame",
        "the node holds another document: act on a node inside it, if a read gives one",
    ),
    (
        "elsewhere",
        "the page shows another address now: see browser_pages",
    ),
    (
        "noOption",
        "the select has no option of that value or label",
    ),
];

/// The fields of a `browser_fill`, by their refs and with their texts, the DOM nodes of the
/// fields and then of the one to click, once found, and what follows the fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Fill {
    pub(super) refs: Vec<usize>,
    pub(super) texts: Vec<String>,
    pub(super) nodes: Vec<i64>,
    pub(super) click: Option<usize>,
    pub(super) enter: bool,
}

impl Fill {
    /// A fill of `fields`, each a ref and its text, then a click on `click` or the form sent if
    /// `enter`; its nodes found later.
    pub(in crate::app) fn new(
        fields: Vec<(usize, String)>,
        click: Option<usize>,
        enter: bool,
    ) -> Self {
        let (refs, texts) = fields.into_iter().unzip();
        Self {
            refs,
            texts,
            nodes: Vec::new(),
            click,
            enter,
        }
    }

    /// The refs of its fields, then of the node to click.
    pub(super) fn named(&self) -> impl Iterator<Item = usize> + '_ {
        self.refs.iter().copied().chain(self.click)
    }
}

impl App {
    /// What the fill at `at` answered, `said`, its word checked: refused, each field named, or
    /// done, logged, and waited on as every act is.
    pub(super) fn fill_done(&mut self, at: usize, fill: &Fill, said: &Value) {
        if let Some(failed) = said.get("failed").and_then(Value::as_array) {
            let why = failed_of(fill, failed);
            return self.act_failed(at, &why);
        }
        let flag = |name: &str| said.get(name).and_then(Value::as_bool) == Some(true);
        let done = if flag("clicked") {
            "filled and clicked"
        } else if flag("submitted") {
            "filled and submitted"
        } else if flag("entered") {
            "filled and entered"
        } else {
            "filled"
        };
        let logged = log_row(&fill.texts, done);
        let acting = &mut self.browser.agent.acting[at];
        acting.origin = super::settling::origin_of(said);
        let buffer = acting.buffer;
        self.agent_logged(buffer, &logged, "");
        self.act_settle(at, done);
    }
}

/// The fill's row in `*Browser log*`: how many fields, each text's character count and what
/// followed; never a text.
fn log_row(texts: &[String], done: &str) -> String {
    let counts: Vec<String> = (texts.iter())
        .map(|text| text.chars().count().to_string())
        .collect();
    let fields = if texts.len() == 1 { "field" } else { "fields" };
    format!(
        "browser_fill {} {fields} ({} characters), {done}",
        texts.len(),
        counts.join(", ")
    )
}

/// What the agent is told of a fill whose fields `failed` lists, each `[index, why]`: none was
/// filled, and each refused one's ref and why, the node to click past the fields.
fn failed_of(fill: &Fill, failed: &[Value]) -> String {
    let named: Vec<usize> = fill.named().collect();
    let mut said = Vec::new();
    for entry in failed.iter().take(named.len()) {
        let index = (entry.get(0).and_then(Value::as_u64)).and_then(|n| usize::try_from(n).ok());
        let name = entry.get(1).and_then(Value::as_str).unwrap_or_default();
        let (Some(index), Some((_, why))) = (
            index.filter(|&index| index < named.len()),
            REFUSALS.iter().find(|(refusal, _)| *refusal == name),
        ) else {
            continue;
        };
        let reference = named[index];
        let what = if index == fill.refs.len() {
            "the node to click"
        } else {
            "field"
        };
        said.push(format!("{what} {reference}: {why}"));
    }
    if said.is_empty() {
        return "no field was filled: the page could not be acted on".into();
    }
    format!("no field was filled; {}", said.join("; "))
}

/// The reply's `fields` of a fill: each field's ref and whether it kept its text, as `settle`
/// said, `null` if it did not.
pub(super) fn kept_fields(act: &Act, kept: Option<&[bool]>) -> Option<Value> {
    let Act::Fill(fill) = act else {
        return None;
    };
    let fields: Vec<Value> = (fill.refs.iter().enumerate())
        .map(|(at, reference)| {
            let kept = kept.and_then(|kept| kept.get(at)).copied();
            json!({ "ref": reference, "kept": kept })
        })
        .collect();
    Some(json!(fields))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::acting::Act;
    use super::{Fill, failed_of, kept_fields, log_row};

    fn fill() -> Fill {
        Fill::new(vec![(7, "Ada".into()), (8, "x".into())], Some(9), false)
    }

    #[test]
    fn a_refused_fill_names_each_field_by_its_ref() {
        let failed = json!([[1, "noOption"], [2, "covered"], [9, "gone"], [0, "script"]]);
        let said = failed_of(&fill(), failed.as_array().unwrap());
        assert_eq!(
            said,
            "no field was filled; field 8: the select has no option of that value or label; \
             the node to click 9: something else covers the node's middle: scroll, or read the \
             page again"
        );
        assert_eq!(
            failed_of(&fill(), &[]),
            "no field was filled: the page could not be acted on"
        );
    }

    #[test]
    fn a_fill_is_logged_by_its_counts_never_its_texts() {
        let texts = ["Ada".to_owned(), "パスワード".to_owned()];
        let row = log_row(&texts, "filled and clicked");
        assert_eq!(
            row,
            "browser_fill 2 fields (3, 5 characters), filled and clicked"
        );
        assert!(!row.contains("Ada"));
        assert_eq!(
            log_row(&texts[..1], "filled"),
            "browser_fill 1 field (3 characters), filled"
        );
    }

    #[test]
    fn each_field_says_whether_it_kept_its_text_and_never_its_value() {
        let act = Act::Fill(Box::new(fill()));
        assert_eq!(
            kept_fields(&act, Some(&[true, false])),
            Some(json!([{"ref": 7, "kept": true}, {"ref": 8, "kept": false}]))
        );
        assert_eq!(
            kept_fields(&act, None),
            Some(json!([{"ref": 7, "kept": null}, {"ref": 8, "kept": null}]))
        );
        assert_eq!(kept_fields(&Act::Click(1), Some(&[true])), None);
    }
}
