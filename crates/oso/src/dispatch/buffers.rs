//! What `C-x b` and `C-x k` complete over: the buffers, most recent first, each with its place or
//! what it is (ADR 0088, ADR 0171, ADR 0330). `C-x b` lists after them the recent files no buffer
//! visits, as consult-buffer does, and `C-x C-r` lists the recent files (ADR 0148).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::{Buffer, BufferId, Mode, PageSecurity};
use oso_core::command::BufferPurpose;
use oso_core::complete::{Candidate, Picked, PickedKind, WORD_GAP};
use oso_core::editor::{AreaPage, Editor};
use oso_core::minibuffer;
use oso_core::window::Window;

use places::Places;

mod places;

/// The buffers a prompt read for `purpose` lists, in its order: for showing, as consult-buffer
/// has them (ADR 0171), those no window shows, the most recent first, then those other windows
/// show, then the current buffer, so that `RET` goes back to the one before, or in the browser
/// area the web pages alone ([`area_candidates`]); for killing, the current first, then those
/// the window showed before, the most recent first, then the rest.
pub(super) fn candidates(editor: &Editor, purpose: BufferPurpose) -> Arc<[Candidate]> {
    if purpose == BufferPurpose::Switch && editor.area_selected() {
        return area_candidates(editor);
    }
    let order = match purpose {
        BufferPurpose::Switch => by_visibility(editor),
        BufferPurpose::Kill => by_window(editor),
    };
    // The user's by id, so that a thousand buffers are not each looked for through the list;
    // the few internal ones listed are looked for so.
    let users: HashMap<BufferId, &Buffer> = editor.buffers().collect();
    let places = Places::of(editor);
    let buffers = order.into_iter().filter_map(|id| {
        let buffer = users.get(&id).copied().or_else(|| editor.buffer(id))?;
        Some(row(editor, &places, id, buffer))
    });
    if purpose == BufferPurpose::Kill {
        return buffers.collect();
    }
    let visited = visited(editor);
    let files = (editor.recent_files().iter())
        .filter(|path| !visited.contains(path.as_path()))
        .map(|path| {
            let picked = recent_place(editor, &places, path).with_word(NOT_OPEN);
            let row = Candidate::picked(editor.recent_file_row(path), "", picked);
            row.of_kind(PickedKind::File)
        });
    buffers.chain(files).collect()
}

/// The buffers by recency, as `consult--buffer-sort-visibility` sorts `buffer-list`: those no
/// window shows, then those another window shows, then the current one (ADR 0171).
fn by_visibility(editor: &Editor) -> Vec<BufferId> {
    let current = editor.tiled().0.buffer();
    let shown: HashSet<BufferId> = editor.windows().map(Window::buffer).collect();
    let order = editor.buffers_by_recency();
    let has_current = order.contains(&current);
    let (visible, mut hidden): (Vec<BufferId>, Vec<BufferId>) = order
        .into_iter()
        .filter(|id| *id != current)
        .partition(|id| shown.contains(id));
    hidden.extend(visible);
    hidden.extend(has_current.then_some(current));
    hidden
}

/// What `C-x b` lists in the browser area (ADR 0234, amended 2026-12-28): the person's web pages,
/// those of the space in front first, then the others, whose rows name their space. In each
/// part, as [`by_visibility`] has them, the current page last in its own, so that `RET` never
/// takes another space's page while this one has no other.
fn area_candidates(editor: &Editor) -> Arc<[Candidate]> {
    let pages: HashMap<BufferId, &AreaPage> = (editor.area_pages().iter())
        .map(|page| (page.buffer, page))
        .collect();
    let places = Places::of(editor);
    let (here, elsewhere): (Vec<_>, Vec<_>) = (by_visibility(editor).into_iter())
        .filter_map(|id| Some((id, *pages.get(&id)?, editor.buffer(id)?)))
        .partition(|(_, page, _)| page.elsewhere.is_none());
    (here.into_iter().chain(elsewhere))
        .map(|(id, page, buffer)| match &page.elsewhere {
            None => row(editor, &places, id, buffer),
            Some(space) => row_of(buffer, page_of(space), None),
        })
        .collect()
}

/// The buffers `C-x k` lists: the current one, those its window showed before, the most recent
/// first, then the rest by recency (ADR 0088). The current one is listed first even where no
/// buffer list holds it: a review's buffer, whose kill closes the review (ADR 0122), an internal
/// buffer `kill-buffer` keeps, or a docked session's composer, which it keeps too; else `RET`
/// would kill the buffer shown before it.
fn by_window(editor: &Editor) -> Vec<BufferId> {
    let window = editor.tiled().0;
    let listed = editor.buffers_by_recency();
    let mut unseen: HashSet<BufferId> = listed.iter().copied().collect();
    unseen.insert(window.buffer());
    let shown = std::iter::once(window.buffer()).chain(window.places().map(|(id, _)| id));
    shown
        .chain(listed.iter().copied())
        .filter(|id| unseen.remove(id))
        .collect()
}

/// What a recent file's row in `C-x b` says after its place (ADR 0148, ADR 0330).
const NOT_OPEN: &str = "not open";

/// What a recent file's row in `C-x C-r` says when a buffer visits it.
const OPEN: &str = "open";

/// What the row of the recent file `path` says: its place.
fn recent_place(editor: &Editor, places: &Places<'_>, path: &Path) -> Picked {
    Picked::place(places.start_in(&editor.recent_file_row(path), path))
}

/// The files the buffers visit, but those the agent channel is still opening, which a visit
/// does not take either (`Editor::request_visit`).
fn visited(editor: &Editor) -> HashSet<&Path> {
    (editor.buffers())
        .filter(|(_, buffer)| !buffer.agent_pending())
        .filter_map(|(_, buffer)| buffer.path())
        .collect()
}

/// The recent files `C-x C-r` lists, the most recent first and the current buffer's last, so
/// that `RET` opens the one before; `open` when a buffer visits one (ADR 0148).
pub(super) fn recent_candidates(editor: &Editor) -> Arc<[Candidate]> {
    let current = editor.current().1.path();
    let (others, last): (Vec<&PathBuf>, Vec<&PathBuf>) =
        (editor.recent_files().iter()).partition(|path| Some(path.as_path()) != current);
    let visited = visited(editor);
    let places = Places::of(editor);
    others
        .into_iter()
        .chain(last)
        .map(|path| {
            let open = visited.contains(path.as_path());
            let picked = recent_place(editor, &places, path);
            let picked = picked.with_word_giving_way(if open { OPEN } else { "" });
            Candidate::picked(editor.recent_file_row(path), "", picked).of_kind(PickedKind::File)
        })
        .collect()
}

/// What a modified buffer's row says right after its name, as its header does.
const MODIFIED: &str = "●";

/// The row of `buffer`: its name, `●` if it is modified, then its place, or what it is if it
/// visits no file, and a word where there is more to know. An `&` is matched against its mode
/// and its file's whole path, after a `*` if it is modified (ADR 0330).
fn row(editor: &Editor, places: &Places<'_>, id: BufferId, buffer: &Buffer) -> Candidate {
    let fact = match buffer.path() {
        Some(path) => places.of_directory(path.parent().unwrap_or(path)),
        None => kind(editor, places, id, buffer),
    };
    let path = (buffer.path()).map(|path| abbreviated(path, editor.home()));
    row_of(buffer, fact, path)
}

/// [`row`], with `fact` as what is said after its name, and the path an `&` matches.
fn row_of(buffer: &Buffer, fact: String, path: Option<String>) -> Candidate {
    let mode = buffer.mode().name();
    let said = match path {
        Some(path) => format!("{mode}  {path}"),
        None if fact == mode => mode.to_owned(),
        None => format!("{mode}  {fact}"),
    };
    let picked = Picked::fact(fact).with_word(word(buffer));
    let row = if buffer.is_modified() {
        let picked = picked.with_state(MODIFIED);
        Candidate::picked(buffer.name(), &format!("*  {said}"), picked)
    } else {
        Candidate::picked(buffer.name(), &said, picked)
    };
    row.of_kind(picked_kind(buffer))
}

/// What the mark of `buffer`'s row says it is: none for one that visits a file or is of the
/// person's with none.
pub(crate) fn picked_kind(buffer: &Buffer) -> PickedKind {
    match buffer.mode() {
        _ if buffer.path().is_some() => PickedKind::File,
        Mode::NativeSession | Mode::Sessions => PickedKind::Session,
        Mode::Terminal if buffer.hosts_session() => PickedKind::Session,
        Mode::Terminal => PickedKind::Terminal,
        Mode::Directory => PickedKind::Directory,
        Mode::Page => PickedKind::Page,
        Mode::GitStatus => PickedKind::Changes,
        _ if buffer.is_internal() => PickedKind::List,
        _ => PickedKind::File,
    }
}

/// What a buffer that visits no file is: a terminal or a session and the place of its directory,
/// the place a listing lists, a web page, one of oso's logs, a buffer of the person's with no
/// file, or its mode's name.
fn kind(editor: &Editor, places: &Places<'_>, id: BufferId, buffer: &Buffer) -> String {
    let directory = || places.of_directory(&editor.default_directory(id));
    match buffer.mode() {
        Mode::NativeSession => format!("session · {}", directory()),
        Mode::Terminal if buffer.hosts_session() => format!("session · {}", directory()),
        Mode::Terminal => format!("terminal · {}", directory()),
        Mode::Directory => directory(),
        Mode::Page => PAGE.to_owned(),
        Mode::Fundamental if !buffer.is_internal() => "no file".to_owned(),
        // Of oso's own, the person goes between its logs alone.
        Mode::Fundamental if editor.buffer_named(buffer.name()) == Some(id) => "log".to_owned(),
        mode => mode.name().to_owned(),
    }
}

/// What a web page's row says it is, before the word of its security: no other row says it, as a
/// place starts with `~/`, `/` or the name of a project, which is never taken where it could read
/// as this and its word.
const PAGE: &str = "web page";

/// The most cells of a space's name in a page's row.
const SPACE_CELLS: usize = 24;

/// What the row of a page that `space` has says it is: `web page · NAME`, its security after it.
/// A name that could read as that word, or as more than one, is not said, so that no space can be
/// named to make a page's row read as a secure one's.
fn page_of(space: &str) -> String {
    let space = space.trim();
    let lower = space.to_lowercase();
    let misread = space.is_empty()
        || space.contains(WORD_GAP.trim())
        || (SECURITY_WORDS.iter().chain(&["loading"])).any(|word| lower.starts_with(word));
    if misread {
        return format!("{PAGE}{WORD_GAP}another space");
    }
    let (cut, more) = minibuffer::cut_to(space, SPACE_CELLS);
    format!("{PAGE}{WORD_GAP}{cut}{more}")
}

/// What a page's row says of its security, by [`word`].
const SECURITY_WORDS: [&str; 6] = [
    "security not known",
    "https",
    "not secure",
    "certificate refused",
    "failed",
    "ended",
];

/// What there is to know of `buffer` past its place: that it is loading, or whether a page is
/// secure, which is said for every page, so that none reads as secure by a word left out.
fn word(buffer: &Buffer) -> &'static str {
    if buffer.loading().is_some() {
        return "loading";
    }
    if !buffer.is_page() {
        return "";
    }
    let said = buffer
        .page_line()
        .map_or(PageSecurity::Unsaid, |line| line.security);
    SECURITY_WORDS[match said {
        PageSecurity::Unsaid => 0,
        PageSecurity::Https => 1,
        PageSecurity::NotSecure => 2,
        PageSecurity::CertificateRefused => 3,
        PageSecurity::Failed => 4,
        PageSecurity::Ended => 5,
    }]
}

/// A size as `ls -h` writes it: `812`, `1.2k`, `34M`.
pub(crate) fn size(bytes: usize) -> String {
    const UNITS: [&str; 4] = ["k", "M", "G", "T"];
    if bytes < 1024 {
        return bytes.to_string();
    }
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024 * 1024 && unit + 1 < UNITS.len() {
        value /= 1024;
        unit += 1;
    }
    // Tenths of the unit, shown only below ten.
    let tenths = value * 10 / 1024;
    if tenths < 100 {
        format!("{}.{}{}", tenths / 10, tenths % 10, UNITS[unit])
    } else {
        format!("{}{}", tenths / 10, UNITS[unit])
    }
}

/// `path` with the home directory written as `~`.
pub(crate) fn abbreviated(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn sizes_read_as_ls_h_writes_them() {
        assert_eq!(size(812), "812");
        assert_eq!(size(1024), "1.0k");
        assert_eq!(size(1300), "1.2k");
        assert_eq!(size(34 * 1024 * 1024), "34M");
        assert_eq!(size(10 * 1024), "10k");
    }

    #[test]
    fn the_home_directory_is_written_as_a_tilde() {
        let home = PathBuf::from("/home/me");
        let at = |path: &str| abbreviated(Path::new(path), Some(&home));
        assert_eq!(at("/home/me/notes/a.md"), "~/notes/a.md");
        assert_eq!(at("/home/me"), "~");
        assert_eq!(at("/home/meadow/a.md"), "/home/meadow/a.md");
        assert_eq!(abbreviated(Path::new("/a"), None), "/a");
    }

    #[test]
    fn showing_lists_the_current_buffer_last_and_killing_first() {
        let mut editor = Editor::default();
        let other = editor.add_buffer(Buffer::from_text("other", "x"));
        editor.show(other);
        let names = |purpose| -> Vec<String> {
            candidates(&editor, purpose)
                .iter()
                .map(|candidate| candidate.text().to_owned())
                .collect()
        };
        assert_eq!(
            names(BufferPurpose::Switch),
            ["*scratch*", "*Messages*", "other"]
        );
        assert_eq!(
            names(BufferPurpose::Kill),
            ["other", "*scratch*", "*Messages*"]
        );
    }

    #[test]
    fn showing_lists_the_hidden_first_then_those_other_windows_show_and_killing_the_window_s() {
        let mut editor = Editor::default();
        let [a, b, _] = ["a", "b", "c"].map(|name| editor.add_buffer(Buffer::from_text(name, "x")));
        editor.show(a);
        editor.show(b);
        let other = editor
            .split_window(oso_core::frame::Way::Down, false)
            .unwrap();
        editor.show_in(other, a);
        let names = |purpose| -> Vec<String> {
            candidates(&editor, purpose)
                .iter()
                .map(|candidate| candidate.text().to_owned())
                .collect()
        };
        // The order is b, a, `*scratch*`, `*Messages*`, c; a shows below, and b is current.
        assert_eq!(
            names(BufferPurpose::Switch),
            ["*scratch*", "*Messages*", "c", "a", "b"]
        );
        assert_eq!(
            names(BufferPurpose::Kill),
            ["b", "a", "*scratch*", "*Messages*", "c"]
        );
    }
    #[test]
    fn killing_lists_a_review_first_when_it_is_current_and_a_kept_buffer_not() {
        use oso_core::buffer::Mode;

        let (mut editor, project) = crate::commands::review::tests::in_project(true);
        let file = editor.tiled().0.buffer();
        let (_, review) = editor.add_review(project, "*review: uncommitted oso*".into());
        editor.show(review);
        let names = |editor: &Editor| -> Vec<String> {
            candidates(editor, BufferPurpose::Kill)
                .iter()
                .map(|candidate| candidate.text().to_owned())
                .collect()
        };
        // `kill-buffer` closes a review: `C-x k RET` in it is that, not a kill of the file
        // shown before it.
        assert_eq!(
            names(&editor),
            ["*review: uncommitted oso*", "a.rs", "*Messages*"]
        );
        // `C-x b` lists it no more than before.
        let shown: Vec<String> = candidates(&editor, BufferPurpose::Switch)
            .iter()
            .map(|candidate| candidate.text().to_owned())
            .collect();
        assert!(
            !shown.iter().any(|name| name.starts_with("*review")),
            "{shown:?}"
        );
        // An internal buffer `kill-buffer` keeps is listed first too, so that `RET` says so
        // rather than kill the buffer shown before it.
        editor.show(file);
        let keys = editor.add_internal_buffer("*Review keys*", Mode::Fundamental);
        editor.show(keys);
        assert_eq!(names(&editor), ["*Review keys*", "a.rs", "*Messages*"]);
    }

    /// The text of `*Messages*`.
    fn messages(editor: &Editor) -> String {
        (editor.buffer(editor.messages_buffer()))
            .map(|buffer| buffer.text().to_string())
            .unwrap_or_default()
    }

    #[test]
    fn c_x_k_ret_in_a_kept_internal_buffer_says_it_is_kept_and_kills_nothing() {
        use oso_core::buffer::Mode;

        let (mut editor, _) = crate::commands::review::tests::in_project(true);
        let file = editor.tiled().0.buffer();
        let keys = editor.add_internal_buffer("*Review keys*", Mode::Fundamental);
        editor.show(keys);
        let mut d = super::super::Dispatcher::new();
        super::super::motion_tests::send(&mut d, &mut editor, "C-x k RET");
        assert!(editor.buffer(file).is_some(), "the file shown before stays");
        assert_eq!(editor.tiled().0.buffer(), keys);
        assert!(
            messages(&editor).contains("*Review keys* is kept"),
            "{}",
            messages(&editor)
        );
    }

    #[test]
    fn c_x_k_ret_in_a_docked_composer_says_it_is_kept_and_kills_nothing() {
        use oso_core::window::DockSlot;

        let (mut editor, _) = crate::commands::review::tests::in_project(true);
        let file = editor.tiled().0.buffer();
        let transcript = editor.add_native_session_buffer("*claude: s*");
        editor.show(transcript);
        let composer = editor.add_buffer(Buffer::from_text("*compose: s*", "draft"));
        editor.set_dock(transcript, DockSlot::Composer, Some(composer));
        let window = editor.dock_window(transcript, DockSlot::Composer).unwrap();
        editor.select_window(window);
        let mut d = super::super::Dispatcher::new();
        super::super::motion_tests::send(&mut d, &mut editor, "C-x k RET");
        assert!(editor.buffer(composer).is_some(), "the composer stays");
        assert!(editor.buffer(file).is_some(), "the file shown before stays");
        assert!(editor.buffer(transcript).is_some(), "the transcript stays");
        assert!(
            messages(&editor).contains("A session's composer is kept"),
            "{}",
            messages(&editor)
        );
    }
}
