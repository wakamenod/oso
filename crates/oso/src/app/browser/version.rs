//! `oso-version`, as Emacs's `emacs-version`: one line with oso's version, its number if it is a
//! dist (ADR 0212), and the CEF and Chromium it runs. Once the framework is loaded, its
//! `cef_version_info` gives them; before, or if it never loads, the bundle's `cef-version` says
//! what it holds, read with the dist number by the updater's thread at start, before anything
//! can swap the bundle. Nothing loads CEF for this, and the UI thread reads no file.
//!
//! Must not depend on: files or CEF's state beyond the versions handed here.

use std::path::Path;

use oso_browser::update;
use oso_core::buffer::{EditError, Replacement};
use oso_core::editor::Editor;

use crate::app::App;

/// What the bundle this process came from said at start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bundle {
    /// Its number as a dist, if it is one.
    pub dist: Option<u32>,
    /// Its `Contents/Resources/cef-version`, as `146.0.6+gabcdef0+chromium-146.0.7680.65`.
    pub cef: Option<String>,
}

/// What `app`, the bundle this process came from, says of itself. Reads files: never on the UI
/// thread.
pub fn read_bundle(app: &Path) -> Bundle {
    Bundle {
        dist: update::dist_number(app),
        cef: update::installed_version(app),
    }
}

/// The versions `oso-version` says, as the host learns them.
#[derive(Debug, Default)]
pub(super) struct Versions {
    /// What the bundle said at start, once the updater's thread read it.
    bundle: Option<Bundle>,
    /// The CEF and Chromium versions of the framework loaded, once it loaded.
    loaded: Option<(String, String)>,
}

impl App {
    /// The updater's thread read what the bundle says at start.
    pub(in crate::app) fn note_bundle(&mut self, bundle: Bundle) {
        self.browser.versions.bundle = Some(bundle);
    }

    /// The framework loaded, and says it is these CEF and Chromium versions.
    pub(super) fn note_loaded_version(&mut self, loaded: Option<(String, String)>) {
        self.browser.versions.loaded = loaded;
    }

    /// `oso-version`: says the line, or with `insert` puts it in at the selected window's
    /// cursors.
    pub(super) fn version_request(&mut self, insert: bool) {
        let versions = &self.browser.versions;
        let line = line(
            env!("CARGO_PKG_VERSION"),
            versions.bundle.as_ref(),
            versions
                .loaded
                .as_ref()
                .map(|(c, ch)| (c.as_str(), ch.as_str())),
        );
        say(&mut self.editor, line, insert);
        self.request_redraw();
    }
}

/// Says `line` in the echo area and `*Messages*`, or with `insert` puts it in at each cursor of
/// the selected window, which end after it, as Emacs's `insert` leaves point.
fn say(editor: &mut Editor, line: String, insert: bool) {
    if !insert {
        editor.message(line);
        return;
    }
    let window = editor.window();
    let buffer = window.buffer();
    let edits: Vec<Replacement<'_>> = (window.selections.iter())
        .map(|selection| Replacement {
            range: selection.cursor..selection.cursor,
            text: &line,
        })
        .collect();
    if let Err(e) = editor.apply_edits(buffer, &edits) {
        let why = match e {
            EditError::ReadOnly(_) => e.to_string(),
            _ => format!("The version could not be put in: {e}"),
        };
        editor.echo(why);
    }
}

/// The line: `oso 0.1.0 (dist-3), CEF 160.0.2+g958fac9, Chromium 160.0.8195.7`. The versions
/// the framework `loaded` gives come first, with the commit the bundle's `cef-version` names
/// when its numbers are the same; else the bundle's, said not loaded; else neither.
fn line(oso: &str, bundle: Option<&Bundle>, loaded: Option<(&str, &str)>) -> String {
    let dist = bundle
        .and_then(|bundle| bundle.dist)
        .map_or_else(String::new, |n| format!(" (dist-{n})"));
    let held = bundle
        .and_then(|bundle| bundle.cef.as_deref())
        .and_then(split_cef);
    let browser = match (loaded, held) {
        (Some((cef, chromium)), Some((held_cef, held_chromium)))
            if held_chromium == chromium && commit_of(held_cef, cef).is_some() =>
        {
            format!("CEF {held_cef}, Chromium {chromium}")
        }
        (Some((cef, chromium)), _) => format!("CEF {cef}, Chromium {chromium}"),
        (None, Some((cef, chromium))) => format!("CEF {cef}, Chromium {chromium} (not loaded)"),
        (None, None) => "CEF not loaded".to_owned(),
    };
    format!("oso {oso}{dist}, {browser}")
}

/// `146.0.6+gabcdef0+chromium-146.0.7680.65` as `146.0.6+gabcdef0` and `146.0.7680.65`.
fn split_cef(version: &str) -> Option<(&str, &str)> {
    version.split_once("+chromium-")
}

/// The commit `held`, as `146.0.6+gabcdef0`, names after the numbers `cef`, as `146.0.6`.
fn commit_of<'a>(held: &'a str, cef: &str) -> Option<&'a str> {
    held.strip_prefix(cef)?.strip_prefix('+')
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, Status};

    use super::{Bundle, line, say};
    use crate::commands::kept_messages;

    fn bundle(dist: Option<u32>, cef: Option<&str>) -> Bundle {
        Bundle {
            dist,
            cef: cef.map(str::to_owned),
        }
    }

    const HELD: &str = "160.0.2+g958fac9+chromium-160.0.8195.7";

    #[test]
    fn the_loaded_versions_come_first_with_the_bundles_commit_when_they_agree() {
        let held = bundle(Some(3), Some(HELD));
        assert_eq!(
            line("0.1.0", Some(&held), Some(("160.0.2", "160.0.8195.7"))),
            "oso 0.1.0 (dist-3), CEF 160.0.2+g958fac9, Chromium 160.0.8195.7"
        );
        // A bundle swapped after start, or a framework that is not the bundle's: what is loaded.
        assert_eq!(
            line("0.1.0", Some(&held), Some(("161.0.1", "161.0.8200.1"))),
            "oso 0.1.0 (dist-3), CEF 161.0.1, Chromium 161.0.8200.1"
        );
        assert_eq!(
            line("0.1.0", Some(&held), Some(("160.0.20", "160.0.8195.7"))),
            "oso 0.1.0 (dist-3), CEF 160.0.20, Chromium 160.0.8195.7",
            "a prefix of the numbers is not the same version"
        );
        assert_eq!(
            line("0.1.0", None, Some(("160.0.2", "160.0.8195.7"))),
            "oso 0.1.0, CEF 160.0.2, Chromium 160.0.8195.7"
        );
    }

    #[test]
    fn before_cef_loads_the_bundle_says_what_it_holds_else_nothing_is_loaded() {
        assert_eq!(
            line("0.1.0", Some(&bundle(None, Some(HELD))), None),
            "oso 0.1.0, CEF 160.0.2+g958fac9, Chromium 160.0.8195.7 (not loaded)"
        );
        assert_eq!(
            line("0.1.0", Some(&bundle(Some(12), None)), None),
            "oso 0.1.0 (dist-12), CEF not loaded"
        );
        assert_eq!(line("0.1.0", None, None), "oso 0.1.0, CEF not loaded");
        // `installed_version` checked the file; one without Chromium's part is not said.
        assert_eq!(
            line("0.1.0", Some(&bundle(None, Some("160.0.2+g958fac9"))), None),
            "oso 0.1.0, CEF not loaded"
        );
    }

    fn echo(editor: &Editor) -> String {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status.echo
    }

    fn text(editor: &Editor) -> String {
        editor.current().1.text().to_string()
    }

    #[test]
    fn the_line_is_said_and_kept_or_put_in_before_point() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "ab"));
        say(&mut editor, "oso 0.1.0, CEF not loaded".to_owned(), false);
        assert_eq!(text(&editor), "ab", "only said");
        assert_eq!(echo(&editor), "oso 0.1.0, CEF not loaded");
        assert_eq!(
            kept_messages(&editor).last().map(String::as_str),
            Some("oso 0.1.0, CEF not loaded")
        );

        say(&mut editor, "oso 0.1.0".to_owned(), true);
        assert_eq!(text(&editor), "oso 0.1.0ab");
        let point = editor.window().selections.primary().cursor;
        assert_eq!(
            point,
            "oso 0.1.0".len(),
            "point ends after it, as Emacs's insert"
        );
    }

    #[test]
    fn a_read_only_buffer_is_left_as_it_is_and_says_so() {
        // An invalid byte makes a buffer read-only.
        let mut editor = Editor::with_buffer(Buffer::from_bytes("t", b"ab\xE9\n"));
        say(&mut editor, "oso 0.1.0".to_owned(), true);
        assert_eq!(text(&editor), "ab\u{FFFD}\n");
        assert_eq!(echo(&editor), "Buffer is read-only");
    }
}
