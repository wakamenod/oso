//! Tests of how long a save waits for its formatting, and what ends the wait (ADR 0343).
//!
//! Must not depend on: the window system, the servers' threads or the clock's pace.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;

use super::{Now, Waiting, no_formatting};

fn waiting(asked: Instant, said: bool) -> Waiting {
    let mut editor = Editor::default();
    Waiting {
        server: (PathBuf::from("/nowhere"), "dart".to_owned()),
        buffer: editor.add_buffer(Buffer::from_text("a.dart", "")),
        revision: 7,
        serial: 1,
        asked,
        said,
    }
}

#[test]
fn a_save_says_it_formats_after_200_ms_and_goes_on_after_a_second() {
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let quiet = waiting(start, false);
    assert_eq!(quiet.at(after(199), 7), Now::Wait);
    assert_eq!(quiet.at(after(200), 7), Now::Say);
    assert_eq!(quiet.due(), after(200));
    let said = waiting(start, true);
    assert_eq!(said.at(after(999), 7), Now::Wait, "said once");
    assert_eq!(said.due(), after(1000));
    assert_eq!(said.at(after(1000), 7), Now::Overdue);
    assert_eq!(
        quiet.at(after(1000), 7),
        Now::Overdue,
        "a late wake says nothing"
    );
}

#[test]
fn an_edit_ends_the_wait_at_once_whatever_the_time() {
    let start = Instant::now();
    for ms in [0, 500, 5000] {
        let now = start + Duration::from_millis(ms);
        assert_eq!(waiting(start, false).at(now, 8), Now::Changed, "{ms}");
    }
}

#[test]
fn no_formatting_means_syntax_errors_only_of_darts_server() {
    assert_eq!(no_formatting("dart"), "syntax errors");
    assert_eq!(no_formatting("clangd"), "clangd gave no formatting");
}
