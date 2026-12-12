//! The snapshot's, the formatter's, the writer's and the live rows' point, grid reference and
//! selection declarations in `ffi::snapshot`, against the linked library's type manifest (ADR
//! 0120, step 11; ADR 0121, Q6 as amended).
//!
//! Must not depend on: anything but `ffi` and the manifest helpers.

use std::mem::offset_of;

use super::super::ffi;
use super::super::ffi::snapshot as s;
use serde_json::Value;

use super::{check_enum, check_struct, number, types};

/// A union's or a tagged struct's size and alignment, which is what a call by value needs.
fn check_size<T>(types: &Value, name: &str) {
    let ty = &types[name];
    assert!(ty.is_object(), "{name} is not in the manifest");
    assert_eq!(number(&ty["size"]), size_of::<T>() as u64, "{name}'s size");
    assert_eq!(
        number(&ty["align"]),
        align_of::<T>() as u64,
        "{name}'s alignment"
    );
}

#[test]
fn snapshot_and_formatter_declarations_match_the_manifest() {
    let t = types();
    check_enum(
        &t,
        "GhosttyResult",
        &[
            ("INVALID_VALUE", s::INVALID_VALUE),
            ("IO_ERROR", s::IO_ERROR),
        ],
    );
    check_enum(
        &t,
        "GhosttyTerminalOption",
        &[("CONTINUATION_MAX_BYTES", s::OPT_CONTINUATION_MAX_BYTES)],
    );
    check_enum(
        &t,
        "GhosttySnapshotDecoderOption",
        &[
            (
                "MAX_CONTINUATION_BYTES",
                s::SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES,
            ),
            (
                "RETAIN_CONTINUATION",
                s::SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION,
            ),
            ("COMPRESS_HISTORY", s::SNAPSHOT_DECODER_OPT_COMPRESS_HISTORY),
            (
                "KITTY_IMAGE_STORAGE_LIMIT",
                s::SNAPSHOT_DECODER_OPT_KITTY_IMAGE_STORAGE_LIMIT,
            ),
        ],
    );
    check_enum(
        &t,
        "GhosttyFormatterOption",
        &[
            ("EMIT", s::FORMATTER_OPT_EMIT),
            ("UNWRAP", s::FORMATTER_OPT_UNWRAP),
            ("TRIM", s::FORMATTER_OPT_TRIM),
            ("EXTRAS", s::FORMATTER_OPT_EXTRAS),
            ("SELECTION", s::FORMATTER_OPT_SELECTION),
        ],
    );
    check_enum(
        &t,
        "GhosttyFormatterFormat",
        &[
            ("PLAIN", s::FORMATTER_FORMAT_PLAIN),
            ("VT", s::FORMATTER_FORMAT_VT),
        ],
    );
    check_struct::<s::Writer>(
        &t,
        "GhosttyWriter",
        &[
            ("write", offset_of!(s::Writer, write)),
            ("userdata", offset_of!(s::Writer, userdata)),
        ],
    );
    // The result codes oso-term already declares agree with the ones added here.
    assert_ne!(s::INVALID_VALUE, ffi::SUCCESS);
}

/// The point, grid reference and selection the live rows' read selects a row with (ADR 0121, Q6
/// as amended).
#[test]
fn live_row_declarations_match_the_manifest() {
    let t = types();
    check_enum(
        &t,
        "GhosttyPointTag",
        &[
            ("ACTIVE", s::POINT_TAG_ACTIVE),
            ("VIEWPORT", s::POINT_TAG_VIEWPORT),
            ("SCREEN", s::POINT_TAG_SCREEN),
        ],
    );
    check_enum(
        &t,
        "GhosttyTerminalData",
        &[
            ("COLS", s::DATA_COLS),
            ("ROWS", s::DATA_ROWS),
            ("CURSOR_X", s::DATA_CURSOR_X),
            ("CURSOR_Y", s::DATA_CURSOR_Y),
            ("TOTAL_ROWS", s::DATA_TOTAL_ROWS),
        ],
    );
    check_enum(
        &t,
        "GhosttyRowData",
        &[("SEMANTIC_PROMPT", s::ROW_DATA_SEMANTIC_PROMPT)],
    );
    check_enum(
        &t,
        "GhosttyRowSemanticPrompt",
        &[
            ("PROMPT", s::ROW_SEMANTIC_PROMPT),
            ("PROMPT_CONTINUATION", s::ROW_SEMANTIC_PROMPT_CONTINUATION),
        ],
    );
    check_enum(
        &t,
        "GhosttyCellData",
        &[("SEMANTIC_CONTENT", s::CELL_DATA_SEMANTIC_CONTENT)],
    );
    check_enum(
        &t,
        "GhosttyCellSemanticContent",
        &[("PROMPT", s::CELL_SEMANTIC_PROMPT)],
    );
    check_struct::<s::PointCoordinate>(
        &t,
        "GhosttyPointCoordinate",
        &[
            ("x", offset_of!(s::PointCoordinate, x)),
            ("y", offset_of!(s::PointCoordinate, y)),
        ],
    );
    check_size::<s::PointValue>(&t, "GhosttyPointValue");
    check_struct::<s::Point>(
        &t,
        "GhosttyPoint",
        &[
            ("tag", offset_of!(s::Point, tag)),
            ("value", offset_of!(s::Point, value)),
        ],
    );
    check_struct::<s::GridRef>(
        &t,
        "GhosttyGridRef",
        &[
            ("node", offset_of!(s::GridRef, node)),
            ("x", offset_of!(s::GridRef, x)),
            ("y", offset_of!(s::GridRef, y)),
        ],
    );
    check_struct::<s::Selection>(
        &t,
        "GhosttySelection",
        &[
            ("start", offset_of!(s::Selection, start)),
            ("end", offset_of!(s::Selection, end)),
            ("rectangle", offset_of!(s::Selection, rectangle)),
        ],
    );
}
