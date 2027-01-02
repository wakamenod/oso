//! The keys of a table through the [`Dispatcher`] (ADR 0384): sorting, a list's own keys, and smerge-mode's `C-c ^`
//! keys over them in a file with conflicts (ADR 0335).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; the host's thread is run here in place.

use oso_core::buffer::{Buffer, Mode};
use oso_core::csv::Separator;
use oso_core::editor::Editor;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

const CONFLICT: &str = "n,m\n<<<<<<< ours\n2,x\n=======\n1,y\n>>>>>>> theirs\n0,z\n";

fn on(text: &str) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_bytes("a.csv", text.as_bytes());
    assert!(buffer.set_mode(Mode::Csv) && buffer.choose_separator(Some(Separator::Comma)));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    (Dispatcher::new(), editor)
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// Sends `keys`, and makes the lists they ask for.
fn listed(d: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    send(d, editor, keys);
    for (list, ask) in editor.take_list_asks() {
        if let Some(ask) = ask {
            editor.rows_listed(list, ask.run(&|| false));
        }
    }
}

#[test]
fn a_list_has_letters_for_its_commands() {
    let (mut d, mut editor) = on("n,m\n2,x\n1,y\n");
    let table = editor.window().buffer();
    listed(&mut d, &mut editor, "C-c ^");
    assert_eq!(text(&editor), "n,m\n1,y\n2,x\n");
    listed(&mut d, &mut editor, "s");
    assert_eq!(text(&editor), "n,m\n2,x\n1,y\n");
    listed(&mut d, &mut editor, "/ x RET");
    assert_eq!(text(&editor), "n,m\n2,x\n");
    send(&mut d, &mut editor, "q");
    assert_eq!(editor.window().buffer(), table);
}

/// In a file with conflicts each of smerge-mode's keys does what it does elsewhere, and none of them sorts. Once the last
/// conflict is gone, `C-c ^` sorts again.
#[test]
fn smerge_s_keys_win_over_sorting_while_there_are_conflicts() {
    let (mut d, mut editor) = on(CONFLICT);
    let table = editor.window().buffer();
    assert!(editor.current().1.smerge());
    listed(&mut d, &mut editor, "C-c ^ n");
    assert_eq!(editor.window().buffer(), table, "no list");
    listed(&mut d, &mut editor, "C-c ^ l");
    assert_eq!(text(&editor), "n,m\n1,y\n0,z\n");
    assert!(!editor.current().1.smerge());
    listed(&mut d, &mut editor, "M-< C-c ^");
    assert!(editor.current().1.is_table_list());
    assert_eq!(text(&editor), "n,m\n0,z\n1,y\n");
}
