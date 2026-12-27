//! Tests of the lines around each one found (ADR 0368).
//!
//! Must not depend on: `app`, winit or the GPU.

use std::sync::Arc;

use oso_core::project::BLOCK;

use super::*;

/// What stands around each line of `text` that holds `needle`, handed over in blocks of whole
/// lines of at least `size` bytes, as the text itself has it.
fn check(text: &str, size: usize) {
    let hasher = LineHasher::default();
    let mut near = Near::new(&hasher);
    let mut lines: Vec<ResultLine> = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        let rest = &text[offset..];
        let end = (rest.get(size - 1..))
            .and_then(|from| from.find('\n'))
            .map_or(rest.len(), |at| size + at);
        let block = &rest[..end];
        let mut start = 0;
        for line in block.split_inclusive('\n') {
            if line.contains("needle") {
                near.found((offset + start) as u64);
                let bytes = line.trim_end_matches(['\n', '\r']).as_bytes();
                lines.push(ResultLine::new(Arc::from("a"), 9, bytes, 0..1, false));
            }
            start += line.len();
        }
        near.searched(block.as_bytes(), offset as u64, &mut lines);
        offset += end;
    }
    let all: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let expected: Vec<Neighbours> = (0..all.len())
        .filter(|&at| all[at].contains("needle"))
        .map(|at| Neighbours {
            before: at.checked_sub(1).map(|at| hasher.of(all[at].as_bytes())),
            after: all.get(at + 1).map(|line| hasher.of(line.as_bytes())),
        })
        .collect();
    let found: Vec<Neighbours> = lines.iter().map(ResultLine::neighbours).collect();
    assert_eq!(found, expected, "{text:?} in blocks of {size}");
}

#[test]
fn each_line_found_has_the_lines_around_it_wherever_a_block_ends() {
    for text in [
        "needle",
        "needle\n",
        "a\nneedle\nb\n",
        "a\nneedle\nneedle two\nb",
        "a\n\nneedle\n\n",
        "a\r\nneedle\r\nb\r\n",
        "\u{feff}a\nneedle\nb\n",
        "\u{feff}needle\nneedle\n",
        "needle\na\nb\nc\nneedle\nd\nneedle\n",
    ] {
        for size in 1..=text.len() {
            check(text, size);
        }
    }
}

#[test]
fn a_file_of_many_blocks_has_them_too() {
    let text = "one needle\ntwo\nthree\n".repeat(BLOCK / 8);
    check(&text, BLOCK);
}
