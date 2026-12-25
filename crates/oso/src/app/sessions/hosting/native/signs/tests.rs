//! Which places a frame draws as pictures: those of the rows in view, where the buffer has them, and
//! none with marks as text.
//!
//! Must not depend on: a picture's shape, or a process.

use serde_json::json;

use super::super::markdown::tests::native;
use super::*;
use crate::sessions::driver::claude::wire::parse;

/// A session of ten calls, each on a file of its own and apart from the others by a reply.
fn session(editor: &mut Editor, pictures: bool) -> NativeSessions {
    let mut native = native(editor.add_native_session_buffer("*claude: s*"));
    native.signs = Signs::new(pictures);
    for at in 0..10 {
        let id = format!("t{at}");
        let line = json!({"type": "assistant", "message": {"id": id, "content": [
            {"type": "text", "text": format!("Now {at}.")},
            {"type": "tool_use", "id": id, "name": "Read",
                "input": {"file_path": format!("/w/{at}.rs")}},
        ]}});
        let changes = native.rows.apply(parse(line.to_string().as_bytes()));
        let _ = draw(editor, &mut native, changes);
    }
    let mut natives = NativeSessions::default();
    natives.map.insert(7, native);
    natives
}

/// The files whose icons are between `shown`, each with the buffer's text from its place on.
fn files(editor: &Editor, natives: &NativeSessions, shown: Range<usize>) -> Vec<(String, String)> {
    let buffer = natives.map[&7].buffer;
    let text = editor.buffer(buffer).unwrap().text().to_string();
    let mut files = Vec::new();
    let mut before = None;
    natives.signs_in(buffer, shown, |at, sign| {
        assert!(before.replace(at) < Some(at), "in order");
        if let Sign::File(path) = sign {
            let line = text[at..].lines().next().unwrap();
            files.push((path.clone(), line.to_owned()));
        }
    });
    files
}

#[test]
fn the_signs_of_the_rows_in_view_are_where_the_buffer_has_them() {
    let mut editor = Editor::default();
    let natives = session(&mut editor, true);
    let native = &natives.map[&7];
    let all = files(&editor, &natives, 0..usize::MAX);
    let wanted: Vec<_> = (0..10)
        .map(|at| (format!("/w/{at}.rs"), format!("   {at}.rs")))
        .collect();
    assert_eq!(all, wanted);
    // From one call's row to its end, that call's alone.
    let (at, _) = native.signs.rows.iter().nth(4).unwrap();
    let shown = native.placed.start(*at)..native.placed.start(at + 1);
    assert_eq!(files(&editor, &natives, shown), wanted[4..5]);
    // Another buffer has none.
    let other = editor.add_native_session_buffer("*claude: other*");
    natives.signs_in(other, 0..usize::MAX, |at, _| panic!("a sign at {at}"));
}

#[test]
fn another_setting_draws_the_calls_again() {
    let mut editor = Editor::default();
    let mut natives = session(&mut editor, true);
    let mut as_text = Editor::default();
    let plain = session(&mut as_text, false);
    let text = |editor: &Editor, natives: &NativeSessions| {
        let buffer = natives.map[&7].buffer;
        editor.buffer(buffer).unwrap().text().to_string()
    };
    let with_pictures = text(&editor, &natives);
    let native = natives.map.get_mut(&7).unwrap();
    assert!(!sync(&mut editor, native, true));
    assert!(sync(&mut editor, native, false));
    assert_eq!(files(&editor, &natives, 0..usize::MAX), []);
    assert_eq!(text(&editor, &natives), text(&as_text, &plain));
    assert!(sync(&mut editor, natives.map.get_mut(&7).unwrap(), true));
    assert_eq!(text(&editor, &natives), with_pictures);
}
