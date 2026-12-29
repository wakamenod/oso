//! The font families the themes name (ADR 0376), each list in the order it is tried: a family
//! with Japanese at two cells first, then the Latin font it was merged from. oso ships none of
//! them.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

pub(super) const BIZ: &[&str] = &["BIZ UDGothic"];
pub(super) const COMMIT: &[&str] = &["Commit Mono Square", "Commit Mono"];
pub(super) const GEIST: &[&str] = &["Geist Mono Square", "Geist Mono"];
pub(super) const GO: &[&str] = &["Go Mono Square UD", "Go Mono"];
pub(super) const JETBRAINS: &[&str] = &["JB Mono Square", "JetBrains Mono"];
pub(super) const OPEN: &[&str] = &["OpenMono Square", "OpenMono"];
pub(super) const OXO: &[&str] = &["Oxo Mono Square", "IBM Plex Mono"];
pub(super) const PENCIL: &[&str] = &["Pencil Mono Square", "PT Mono"];
