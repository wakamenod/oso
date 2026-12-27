//! `moving-picture`: a made-up device whose picture moves, which a benchmark types beside (ADR
//! 0357, step 2).
//!
//! Must not depend on: the app; it only reads parameters.

use serde_json::{Map, Value};

use super::{UiOp, parse_size};

/// `moving-picture`'s size and whether it moves.
pub(super) fn parse(params: &Map<String, Value>) -> Result<UiOp, String> {
    let side = |name: &str| {
        let side = parse_size(params, "moving-picture", name)?;
        u32::try_from(side).map_err(|_| format!("moving-picture's \"{name}\" is too large"))
    };
    let moves = (params.get("moves").and_then(Value::as_bool))
        .ok_or("moving-picture needs a boolean \"moves\"")?;
    Ok(UiOp::MovingPicture {
        size: (side("width")?, side("height")?),
        moves,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{UiOp, parse};

    #[test]
    fn a_moving_picture_needs_its_size_and_whether_it_moves() {
        let parsed = |params: serde_json::Value| parse(params.as_object().unwrap());
        assert_eq!(
            parsed(json!({ "width": 1206, "height": 2622, "moves": true })),
            Ok(UiOp::MovingPicture {
                size: (1206, 2622),
                moves: true
            })
        );
        assert!(parsed(json!({ "width": 1206, "height": 2622 })).is_err());
        assert!(parsed(json!({ "width": 1_u64 << 32, "height": 1, "moves": false })).is_err());
    }
}
