//! File pages (ADR 0206, "A listed file in a page: `W`"): a page oso opened on one HTML file of
//! the person's, its allowed address registered by its page before that address loads. What
//! such a page may load and ask is decided here, before any other rule of oso's.
//!
//! Must not depend on: `runtime`, which registers a file page through [`FilePages`].
//!
//! - Its main frame loads only its allowed address, compared whole after its fragment is cut,
//!   and never as a redirect; or `about:blank`, where its history starts. Anything else is
//!   refused and told, a site as a site.
//! - Every request of its browser is cancelled but its allowed address's, a `data:` one's and a
//!   `blob:` one's: no file from disk, no network.
//! - It opens no window and downloads nothing.
//! - An allowed address is `file:///` and a path of ASCII letters, digits, `-`, `.`, `_`, `~`,
//!   `/` and `%` escapes, within `ADDRESS_UNITS`: the app encodes it so, and it is checked again
//!   here.

use std::sync::{Mutex, PoisonError};

use super::PageId;
use super::display::ADDRESS_UNITS;

/// The file pages open, each with its allowed address.
#[derive(Default)]
pub(crate) struct FilePages(Mutex<Vec<(PageId, String)>>);

impl FilePages {
    /// Registers `page` as a file page that may load `address`.
    pub(crate) fn register(&self, page: PageId, address: String) {
        let mut pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        pages.retain(|(open, _)| *open != page);
        pages.push((page, address));
    }

    /// Forgets `page`, which closed.
    pub(crate) fn forget(&self, page: PageId) {
        let mut pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        pages.retain(|(open, _)| *open != page);
    }

    /// The address `page` may load, if it is a file page.
    pub(crate) fn allowed(&self, page: Option<PageId>) -> Option<String> {
        let page = page?;
        let pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (pages.iter()).find_map(|(open, address)| (*open == page).then(|| address.clone()))
    }
}

/// Whether `address` may be a file page's allowed address: `file:///` and a path of plain
/// bytes and `%` escapes, within [`ADDRESS_UNITS`].
pub(crate) fn may_open(address: &str) -> bool {
    let Some(path) = address.strip_prefix("file:///") else {
        return false;
    };
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte);
    let bytes = path.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let escape = bytes.get(at + 1..at + 3);
            if !escape.is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)) {
                return false;
            }
            at += 3;
        } else if plain(bytes[at]) {
            at += 1;
        } else {
            return false;
        }
    }
    address.len() <= ADDRESS_UNITS
}

/// `address` up to its first `#`: the fragment never names another file.
fn without_fragment(address: &str) -> &str {
    address
        .split_once('#')
        .map_or(address, |(before, _)| before)
}

/// Whether `address`, read whole if `whole`, is `allowed`, its fragment cut.
fn is_allowed(allowed: &str, address: &str, whole: bool) -> bool {
    whole && without_fragment(address) == allowed
}

/// Why a file page's main frame may not load `address`, read whole if `whole`, as a redirect if
/// `redirect`, with `allowed` its address; `None` if it may.
pub(crate) fn main_frame_refusal(
    allowed: &str,
    address: &str,
    whole: bool,
    redirect: bool,
) -> Option<&'static str> {
    if address == "about:blank" && !redirect {
        return None;
    }
    if is_allowed(allowed, address, whole) && !redirect {
        return None;
    }
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    let site = scheme.is_some_and(|scheme| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    });
    Some(if site { "a site" } else { "another address" })
}

/// Whether a request of a file page's browser may fetch `address`, read whole if `whole`, with
/// `allowed` its address: that address, or a `data:` or `blob:` one.
pub(crate) fn may_request(allowed: &str, address: &str, whole: bool) -> bool {
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    let inline = scheme.is_some_and(|scheme| {
        scheme.eq_ignore_ascii_case("data") || scheme.eq_ignore_ascii_case("blob")
    });
    inline || is_allowed(allowed, address, whole)
}

#[cfg(test)]
mod tests;
