//! Reading a file's indentation from its text (ADR 0392), as the loading thread does: files that
//! are right as they are, at another width, and with tabs, small and far past what is read.
//!
//! Must not depend on: crate internals; it uses only the public API, and the timing helpers of
//! `text_perf`.

use oso_core::buffer::Mode;
use oso_core::indent::from_text;
use oso_core::rope::Rope;

use super::super::MB;
use super::{costs, rust_file};

pub(super) fn from_text_costs() {
    let rules = Mode::Rust.indent_rules().expect("Rust has rules");
    let otherwise = Mode::Rust.default_indent();
    for size in [64 << 10, MB, 100 * MB] {
        let right = rust_file(size);
        let narrow = right.replace("    ", "  ");
        let tabs = right.replace("    ", "\t");
        for (label, text) in [("right", &right), ("narrow", &narrow), ("tabs", &tabs)] {
            let rope = Rope::from(text.as_str());
            let (p50, p99) = costs(50, || from_text(&rope, rules, otherwise));
            println!(
                "from the text, {:>6} KiB {label:<6} p50 {p50:>9.2?}  p99 {p99:>9.2?}",
                size >> 10
            );
        }
    }
}
