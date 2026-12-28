//! Pull diagnostics, as plain values (ADR 0192, step 4, amending ADR 0138): what `initialize`
//! says of a server's `diagnosticProvider`, what a `textDocument/diagnostic` sends, and what
//! its answer gives: a full report, its list read as `publishDiagnostics`' is, within the same
//! bounds, or word that the last one stands; and whether an error asks for the pull again.
//!
//! Must not depend on: `server`, threads or processes; this builds and reads values, and the
//! session thread decides when to pull and places the ranges against a text.

use serde_json::{Map, Value, json};

use super::published::{Reported, bounded};
use crate::limits::RESULT_ID_BYTES_MAX;

/// JSON-RPC's code for a request the server cancelled itself (`ServerCancelled`).
const SERVER_CANCELLED: i64 = -32802;

/// What `initialize`'s result says of pull diagnostics: whether the server answers them,
/// whether a document's can change with another's (`interFileDependencies`), and the
/// identifier its pulls give back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Pulling {
    pub(crate) offers: bool,
    pub(crate) inter_file: bool,
    pub(crate) identifier: Option<String>,
}

/// What `initialize`'s result says of pull diagnostics: none from a server that says nothing,
/// or that gives no options (the protocol has no bare `true` for them). An identifier longer
/// than [`RESULT_ID_BYTES_MAX`] is none, as a cut one would name another.
pub(crate) fn pulling(result: &Value) -> Pulling {
    let provider = result
        .get("capabilities")
        .and_then(|caps| caps.get("diagnosticProvider"));
    let Some(Value::Object(provider)) = provider else {
        return Pulling::default();
    };
    Pulling {
        offers: true,
        inter_file: provider.get("interFileDependencies") == Some(&Value::Bool(true)),
        identifier: (provider.get("identifier"))
            .and_then(Value::as_str)
            .filter(|identifier| identifier.len() <= RESULT_ID_BYTES_MAX)
            .map(str::to_owned),
    }
}

/// `textDocument/diagnostic`'s parameters: the document, the server's identifier if it gave
/// one, and the last result's id, if one is kept.
pub(crate) fn diagnostic_params(
    uri: &str,
    identifier: Option<&str>,
    previous: Option<&str>,
) -> Value {
    let mut params = Map::new();
    params.insert("textDocument".into(), json!({"uri": uri}));
    if let Some(identifier) = identifier {
        params.insert("identifier".into(), json!(identifier));
    }
    if let Some(previous) = previous {
        params.insert("previousResultId".into(), json!(previous));
    }
    Value::Object(params)
}

/// What a pull's answer gives: a full report, with the id that names it, or word that the
/// report of the id oso gave stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pulled {
    Full {
        result_id: Option<Box<str>>,
        diagnostics: Vec<Reported>,
    },
    Unchanged {
        result_id: Box<str>,
    },
}

/// A pull's answer, `None` if it does not read: a `full` one needs its `items`, an
/// `unchanged` one its `resultId`. The items are read as `publishDiagnostics`' are, within the
/// same bounds, those of a code in `left_out` left out; related documents are not read, as oso
/// does not claim them. A `resultId` past [`RESULT_ID_BYTES_MAX`] is none.
pub(crate) fn pulled(result: &Value, left_out: &[String]) -> Option<Pulled> {
    let result_id = (result.get("resultId"))
        .and_then(Value::as_str)
        .filter(|id| id.len() <= RESULT_ID_BYTES_MAX)
        .map(Box::from);
    match result.get("kind")?.as_str()? {
        "full" => Some(Pulled::Full {
            result_id,
            diagnostics: bounded(result.get("items")?.as_array()?, left_out),
        }),
        "unchanged" => Some(Pulled::Unchanged {
            result_id: result_id?,
        }),
        _ => None,
    }
}

/// Whether `message`, an answer, is the server's cancel that asks for the request again
/// (`ServerCancelled`, with `retriggerRequest`). Read before the answer is told apart, which
/// keeps only an error's code and message.
pub(crate) fn retriggered(message: &Value) -> bool {
    let Some(error) = message.get("error") else {
        return false;
    };
    let retry = (error.get("data")).and_then(|data| data.get("retriggerRequest"));
    error.get("code").and_then(Value::as_i64) == Some(SERVER_CANCELLED)
        && retry == Some(&Value::Bool(true))
}

#[cfg(test)]
mod tests;
