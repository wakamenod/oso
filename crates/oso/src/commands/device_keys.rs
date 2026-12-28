//! What the dispatcher asks of the device pane's commands (ADR 0357, step 4), whose module is there
//! on macOS alone: the names of two, and the bound of a paste.
//!
//! Must not depend on: anything.

/// What `C-g` runs while a device has the keys, before any keymap.
pub(crate) const TAKE_BACK: &str = "device-take-back";
/// What `M-v` runs in a device's buffer.
pub(crate) const PASTE: &str = "device-paste";
/// The most bytes of text a device's pasteboard is given, and that oso takes from the clipboard
/// for it.
pub(crate) const MAX_PASTE: usize = 1024 * 1024;
