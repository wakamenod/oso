//! The web menu (ADR 0253), on `C-c w` in a build with the browser only: the side's list of
//! pages, opening an address or a search, the bookmarks, the calendar in a float (`c`), and
//! hiding or showing the side's browser area.
//!
//! Must not depend on: `dispatch`, `app` or winit; menus are data.

use super::{BuiltInMenu, exit};

/// The web menu: `C-u` reaches its heads, so `C-u C-c w t` lists every page (ADR 0117).
pub(super) const WEB: BuiltInMenu = BuiltInMenu {
    name: "web",
    title: "Web",
    groups: &[
        (
            "Pages",
            &[
                exit("t", "browser-list-pages", "pages"),
                exit("w", "browser-open", "open or search"),
                exit("b", "browser-list-bookmarks", "bookmarks"),
                exit("c", "browser-calendar", "calendar"),
            ],
        ),
        (
            "Area",
            &[exit("q", "window-toggle-side-windows", "hide or show")],
        ),
    ],
    describe: None,
};
