//! Tests of the keys in a Blade template (ADR 0372, step 3): `TAB` and `indent-region` by its rules, `RET`
//! after a directive and before its end, and typed closers.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::languages_tests::{editor_with, ret};
use super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::Editor;
use crate::indent::Settings;
use crate::selection::{Selection, SelectionSet};

#[test]
fn tab_and_indent_region_reindent_a_template() {
    let (mut editor, id) =
        editor_with(Mode::Blade, Settings::default(), "@if ($a)\n|<p>\n@endif\n");
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(marked(&editor, id), "@if ($a)\n    |<p>\n@endif\n");

    let flat = "@section('a')\n<ul>\n@foreach ($b as $c)\n<li>{{ $c }}</li>\n@endforeach\n</ul>\n@php\n$d = [\n1,\n];\n@endphp\n@endsection\n";
    let (mut editor, id) = editor_with(Mode::Blade, Settings::default(), &format!("|{flat}"));
    let all = Selection {
        cursor: flat.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "@section('a')\n    <ul>\n        @foreach ($b as $c)\n            <li>{{ $c }}</li>\n        @endforeach\n    \
         </ul>\n    @php\n        $d = [\n            1,\n        ];\n    @endphp\n@endsection\n"
    );
}

#[test]
fn ret_and_typed_closers_in_a_template() {
    for (before, after) in [
        ("@if ($a)|", "@if ($a)\n    |"),
        ("@if ($a)\n    b\n    @endif|", "@if ($a)\n    b\n@endif\n|"),
        (
            "@if ($a)\n    b\n    @else|",
            "@if ($a)\n    b\n@else\n    |",
        ),
        (
            "@switch($a)\n@case(1)|",
            "@switch($a)\n    @case(1)\n        |",
        ),
        (
            "@section('a')\n    b\n    @overwrite|",
            "@section('a')\n    b\n@overwrite\n|",
        ),
        ("@include('a', [|])", "@include('a', [\n    |\n])"),
        (
            "<ul>\n    <li>|</li>",
            "<ul>\n    <li>\n        |\n    </li>",
        ),
        ("<p>\n    {{|}}", "<p>\n    {{\n        |\n    }}"),
    ] {
        let (mut editor, id) = editor_with(Mode::Blade, Settings::default(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    for (before, after) in [
        (
            "@if ($a)\n    <p>\n        </|",
            "@if ($a)\n    <p>\n    </|",
        ),
        ("@f([\n    1,\n    ]|", "@f([\n    1,\n]|"),
    ] {
        let (mut editor, id) = editor_with(Mode::Blade, Settings::default(), before);
        command(&mut editor, Editor::indent_typed_closers).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}
