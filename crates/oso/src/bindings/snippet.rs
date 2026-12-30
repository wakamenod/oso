//! The keys that go between a snippet's stops (ADR 0379), a layer above the buffer's while
//! some are left to fill in and the cursor is in the snippet. The completion popup's keys come
//! before them while it is open.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// The layer's keys.
const SNIPPET: &[(&str, &str)] = &[
    ("TAB", "snippet-next"),
    ("S-TAB", "snippet-previous"),
    ("C-g", "snippet-quit"),
];

/// The keymap of a snippet being filled in (ADR 0379). Empty for a registry without its commands, as
/// in tests that bring their own.
pub fn snippet_keymap(registry: &Registry) -> Keymap {
    Keymap::from_table(registry, SNIPPET).unwrap_or_default()
}
