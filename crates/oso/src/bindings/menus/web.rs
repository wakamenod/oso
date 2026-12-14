//! The browser's menus, in a build with the browser only: the web menu and the page menu.
//!
//! Must not depend on: `dispatch`, `app` or winit; menus are data, and a describe function reads
//! only the editor.
//!
//! - The web menu (ADR 0253), on `C-c w`: the side's list of pages, opening an address or a
//!   search, the bookmarks, the calendar in a float (`c`), this run's downloads (`d`), and
//!   hiding or showing the side's browser area.
//! - The page menu (ADR 0313, the key card), on `?` over a page outside a field: the page's
//!   keys by what they do, each head running its command, under a line saying the page's
//!   security, site and path.

use oso_core::buffer::PageSecurity;
use oso_core::editor::Editor;
use oso_core::menu::{Notes, Open};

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
                exit("d", "browser-downloads", "downloads"),
            ],
        ),
        (
            "Area",
            &[exit("q", "window-toggle-side-windows", "hide or show")],
        ),
    ],
    describe: None,
};

/// The page menu, the key card: its heads are the page buffer's keys (`commands::browser::page`),
/// which a test checks.
pub(super) const PAGE: BuiltInMenu = BuiltInMenu {
    name: "page",
    title: "Page",
    groups: &[
        (
            "Move",
            &[
                exit("j", "browser-scroll-down", "down"),
                exit("k", "browser-scroll-up", "up"),
                exit("d", "browser-scroll-half-down", "half down"),
                exit("u", "browser-scroll-half-up", "half up"),
                exit("g g", "browser-scroll-top", "top"),
                exit("G", "browser-scroll-bottom", "bottom"),
            ],
        ),
        (
            "History",
            &[
                exit("H", "browser-back", "back"),
                exit("L", "browser-forward", "forward"),
                exit("r", "browser-reload", "reload"),
                exit("o", "browser-go", "go to"),
                exit("O", "browser-open", "open new"),
            ],
        ),
        (
            "Links",
            &[
                exit("f", "browser-link-hints", "follow"),
                exit("F", "browser-link-hints-new-page", "in a new page"),
                exit("w", "browser-copy-address", "copy address"),
                exit("&", "browser-open-in-brave", "in Brave"),
            ],
        ),
        (
            "Page",
            &[
                exit("/", "browser-find", "find"),
                exit("t", "browser-page-text", "text"),
                exit("D", "browser-bookmark-page", "bookmark"),
                exit("T", "browser-list-pages", "pages"),
                exit("J", "browser-downloads", "downloads"),
                exit("a", "browser-lend-page", "lend"),
            ],
        ),
        (
            "Zoom",
            &[
                exit("C-+", "browser-zoom-in", "in"),
                exit("C--", "browser-zoom-out", "out"),
                exit("C-0", "browser-zoom-reset", "100%"),
            ],
        ),
    ],
    describe: Some(describe_page),
};

/// The line under the page menu's title: the selected page's security, site and path, as its
/// modeline says them before it narrows (ADR 0313).
pub(super) fn describe_page(editor: &Editor, _: &Open) -> Notes {
    let (_, buffer) = editor.current();
    let line = buffer.page_line().map(|line| {
        let security = match line.security {
            PageSecurity::Unsaid => "",
            PageSecurity::Https => "https",
            PageSecurity::NotSecure => "not secure",
            PageSecurity::CertificateRefused => "certificate refused",
            PageSecurity::Failed => "failed",
            PageSecurity::Ended => "ended",
        };
        let site = format!("{}{}", line.origin, line.path);
        [security, site.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("  ")
    });
    Notes {
        line: line.filter(|line| !line.is_empty()),
        ..Notes::default()
    }
}
