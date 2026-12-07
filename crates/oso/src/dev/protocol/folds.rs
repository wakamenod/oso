//! The control socket's `fold` and `unfold` methods (ADR 0229) and `set-blocks` (ADR 0250): how
//! their parameters are read.
//!
//! Must not depend on: the app or the editor; the app carries the op out.

use std::ops::Range;

use serde_json::{Map, Value};

use super::{UiOp, parse_size};

/// The most ranges one `fold` request may fold: enough that a benchmark folds a buffer of
/// 100,000 headings in a few requests (ADR 0229), and a bound on one request's work besides
/// the line's length.
pub(super) const MAX_FOLD_RANGES: usize = 65_536;

/// The parameters of `fold` and `unfold`: a range's byte offsets, `start` and `end`, and for
/// `fold` its placeholder, Emacs's `...` if none is given. `fold` takes `ranges`, pairs of
/// offsets, in their place, at most [`MAX_FOLD_RANGES`] of them.
pub(super) fn parse_fold(method: &str, params: &Map<String, Value>) -> Result<UiOp, String> {
    let range = |params| -> Result<Range<usize>, String> {
        Ok(parse_size(params, method, "start")?..parse_size(params, method, "end")?)
    };
    if method == "unfold" {
        let Range { start, end } = range(params)?;
        return Ok(UiOp::Unfold { start, end });
    }
    let ranges = match params.get("ranges") {
        None => vec![range(params)?],
        Some(Value::Array(ranges)) if ranges.len() <= MAX_FOLD_RANGES => ranges
            .iter()
            .map(|pair| {
                let pair = pair.as_array().map(Vec::as_slice);
                let offset = |value: &Value| value.as_u64().and_then(|v| usize::try_from(v).ok());
                match pair {
                    Some([start, end]) => offset(start).zip(offset(end)),
                    _ => None,
                }
                .map(|(start, end)| start..end)
                .ok_or_else(|| "each of fold's \"ranges\" is [start, end]".to_owned())
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(format!(
                "fold's \"ranges\" is an array of at most {MAX_FOLD_RANGES} pairs"
            ));
        }
    };
    let placeholder = match params.get("placeholder") {
        None | Some(Value::Null) => "...".to_owned(),
        Some(Value::String(placeholder)) => placeholder.clone(),
        Some(_) => return Err("fold's \"placeholder\" is a string".into()),
    };
    Ok(UiOp::Fold {
        ranges,
        placeholder,
    })
}

/// The parameters of `set-blocks`: the buffer lines `start..end` whose blocks it puts anew, and
/// `blocks`, pairs of a line and its block's height in physical pixels (ADR 0246), at most
/// [`MAX_FOLD_RANGES`] of them.
pub(super) fn parse_set_blocks(params: &Map<String, Value>) -> Result<UiOp, String> {
    let lines =
        parse_size(params, "set-blocks", "start")?..parse_size(params, "set-blocks", "end")?;
    let blocks = match params.get("blocks") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(blocks)) if blocks.len() <= MAX_FOLD_RANGES => blocks
            .iter()
            .map(|pair| {
                let pair = pair.as_array().map(Vec::as_slice);
                let number = |value: &Value| value.as_u64();
                match pair {
                    Some([line, height]) => number(line)
                        .and_then(|line| usize::try_from(line).ok())
                        .zip(number(height).and_then(|height| u32::try_from(height).ok())),
                    _ => None,
                }
                .ok_or_else(|| "each of set-blocks's \"blocks\" is [line, px]".to_owned())
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(format!(
                "set-blocks's \"blocks\" is an array of at most {MAX_FOLD_RANGES} pairs"
            ));
        }
    };
    Ok(UiOp::SetBlocks { lines, blocks })
}
