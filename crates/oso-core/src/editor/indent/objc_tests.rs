//! Tests of the keys in Objective-C (ADR 0364): `TAB` by its rules, `RET` in messages, blocks and a
//! `switch`, and a typed closer.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::{Settings, Style};

#[test]
fn tab_reindents_an_objective_c_line() {
    let cases = [
        // A part whose name is typed lines up by its colon.
        (
            "[self set:a\n|forKey:b];\n",
            "[self set:a\n   |forKey:b];\n",
        ),
        (
            "- (void)a:(int)a\n|bc:(int)b\n",
            "- (void)a:(int)a\n       |bc:(int)b\n",
        ),
        ("    |@end\n", "|@end\n"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::ObjectiveC, Settings::default(), before);
        command(&mut editor, Editor::indent_for_tab).unwrap();
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn ret_in_messages_blocks_and_a_switch() {
    let cases = [
        ("- (void)a {|}", "- (void)a {\n    |\n}"),
        ("    [a b:^{|}];", "    [a b:^{\n        |\n    }];"),
        ("    c = @[|];", "    c = @[\n        |\n    ];"),
        ("    switch (a) {|}", "    switch (a) {\n        |\n    }"),
        ("    [self set:a|", "    [self set:a\n          |"),
        ("@interface A : B|", "@interface A : B\n|"),
    ];
    for (before, after) in cases {
        let (mut editor, id) = editor_with(Mode::ObjectiveC, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after);
    }
}

#[test]
fn a_buffer_at_two_spaces_goes_two_in() {
    let two = Settings::new(2, Style::Spaces, 8).unwrap();
    let (mut editor, id) = editor_with(Mode::ObjectiveC, two, "- (void)a {\n  [b c:^{|");
    ret(&mut editor);
    assert_eq!(marked(&editor, id), "- (void)a {\n  [b c:^{\n    |");
}

#[test]
fn a_typed_closer_first_on_its_line_goes_under_its_opener() {
    let before = "- (void)a {\n    [b c:^{\n        d();\n        }|";
    let (mut editor, id) = editor_with(Mode::ObjectiveC, Settings::default(), before);
    command(&mut editor, Editor::indent_typed_closers).unwrap();
    assert_eq!(
        marked(&editor, id),
        "- (void)a {\n    [b c:^{\n        d();\n    }|"
    );
}
