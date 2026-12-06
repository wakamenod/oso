//! What oso refused a page, as it tells oso (B4d): a scheme, a certificate, a permission, a new
//! tab or window, a chooser, an unchecked address, or what a lent page (B6c) or a file page
//! tried.
//!
//! Must not depend on: `runtime`; this only names.

use super::popups;

/// What oso refused a page (B4d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// An address of this scheme, in the main frame: plain letters, at most 32, or empty for
    /// one that is not plain.
    Scheme(String),
    /// A certificate error.
    Certificate,
    /// A permission, in words, such as "the camera".
    Permission(&'static str),
    /// A new tab, as with Cmd and a click.
    NewTab,
    /// A chooser of a folder, or of a file to save to (B4e).
    FileChooser,
    /// A new window, and why (B4e-2).
    Popup(popups::PopupRefused),
    /// An address in the main frame or a new window that oso could not check for
    /// `brave_sites`: cut before its host ended, or with a user or a password (B4f).
    Unchecked,
    /// What a page lent to an agent tried, in words, such as "a new window", within a second
    /// of the agent's act on it ([`crate::Cef::guard_page`], B6c).
    Guarded(&'static str),
    /// What a file page tried, which it may not, in words: "a site", "another address", "a new
    /// window" or "a download" (ADR 0206, "A listed file in a page: `W`").
    FilePage(&'static str),
}
