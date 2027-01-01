//! Tests of the keys in a Vue component (ADR 0367, step 5): `TAB` and `indent-region` by its rules,
//! `RET` between brackets and between a start tag and its end tag, and typed closers.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::languages_tests::{editor_with, ret};
use super::tests::{LIMIT, command, marked};
use crate::buffer::Mode;
use crate::editor::{Editor, IndentOnSave};
use crate::indent::{Settings, Style};
use crate::selection::{Selection, SelectionSet};

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

#[test]
fn tab_and_indent_region_reindent_a_component() {
    let before = "<template>\n<p\n|:a=\"b\"/>\n</template>\n";
    let (mut editor, id) = editor_with(Mode::Vue, two(), before);
    command(&mut editor, Editor::indent_for_tab).unwrap();
    assert_eq!(
        marked(&editor, id),
        "<template>\n<p\n  |:a=\"b\"/>\n</template>\n"
    );
    let flat = "<script>\nif (a) {\nb()\n}\n</script>\n<template>\n<p :a=\"{\nb: 1,\n}\">\n{{ c }}\n\
                <template #d>\n<br>\n</template>\n</p>\n</template>\n<style>\n.e {\nf: g;\n}\n</style>\n";
    let (mut editor, id) = editor_with(Mode::Vue, two(), &format!("|{flat}"));
    let all = Selection {
        cursor: flat.len(),
        mark: Some(0),
        goal: None,
    };
    editor.windows[0].selections = SelectionSet::from_parts(vec![all], 0).unwrap();
    command(&mut editor, |editor| editor.indent_region(None, LIMIT)).unwrap();
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        "<script>\nif (a) {\n  b()\n}\n</script>\n<template>\n  <p :a=\"{\n    b: 1,\n  }\">\n    {{ c }}\n    \
         <template #d>\n      <br>\n    </template>\n  </p>\n</template>\n<style>\n.e {\n  f: g;\n}\n</style>\n"
    );
}

#[test]
fn ret_and_typed_closers_in_a_component() {
    for (before, after) in [
        ("<script>\nf(|)", "<script>\nf(\n  |\n)"),
        (
            "<template>\n  <Link>|</Link>",
            "<template>\n  <Link>\n    |\n  </Link>",
        ),
        ("<template>\n  {{|}}", "<template>\n  {{\n    |\n  }}"),
        (
            "<template>\n  <a :b=\"{|}\"",
            "<template>\n  <a :b=\"{\n    |\n  }\"",
        ),
        ("<script>|</script>", "<script>\n|\n</script>"),
    ] {
        let (mut editor, id) = editor_with(Mode::Vue, two(), before);
        ret(&mut editor);
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
    for (before, after) in [
        ("<style>\n.a {\n  b: c;\n  }|", "<style>\n.a {\n  b: c;\n}|"),
        ("<template>\n  <p>\n    </|", "<template>\n  <p>\n  </|"),
    ] {
        let (mut editor, id) = editor_with(Mode::Vue, two(), before);
        command(&mut editor, Editor::indent_typed_closers).unwrap();
        assert_eq!(marked(&editor, id), after, "{before:?}");
    }
}

/// A save of the whole file puts the lines of code where they belong, in a value over several lines with its
/// steps, keeps what is text, and moves nothing the next time.
#[test]
fn a_save_of_a_whole_component_is_stable() {
    let flat = "<script setup>\n    const a = `one\n   two\n     ${b}`\n    /* c\n       d */\n    go()\n</script>\n\
                <template>\n<Card title=\"e\n f\"\n:class=\"{\ng: [\n1,\n],\n}\"\n@click=\"\nif (h) {\ngo(`i\n  j`)\n}\n\"\n>\n\
                <!-- k\n       l -->\n<pre>\n   m\n n\n</pre>\n{{\ngo({\no: 1,\n})\n}}\n</Card>\n</template>\n";
    let right = "<script setup>\nconst a = `one\n   two\n     ${b}`\n/* c\n   d */\ngo()\n</script>\n\
                 <template>\n  <Card title=\"e\n f\"\n    :class=\"{\n      g: [\n        1,\n      ],\n    }\"\n    @click=\"\n      \
                 if (h) {\n        go(`i\n  j`)\n      }\n    \"\n  >\n    \
                 <!-- k\n           l -->\n    <pre>\n   m\n n\n</pre>\n    {{\n      go({\n        o: 1,\n      })\n    }}\n  </Card>\n</template>\n";
    assert_eq!(saved(flat), [right, right]);
    assert_eq!(saved(right), [right, right]);
    // Attributes in line with the first go one level in, once.
    let lined = "<template>\n  <Order v-if=\"a\"\n         :b=\"c\"\n  />\n</template>\n";
    let level = "<template>\n  <Order v-if=\"a\"\n    :b=\"c\"\n  />\n</template>\n";
    assert_eq!(saved(lined), [level, level]);
}

/// `text` as a save writes it with every line reindented (`[save] indent = "all"`), once and twice.
fn saved(text: &str) -> [std::string::String; 2] {
    let (mut editor, id) = editor_with(Mode::Vue, two(), &format!("|{text}"));
    editor.set_indent_on_save(IndentOnSave::All);
    [(); 2].map(|()| {
        editor.reindent_for_save(id);
        editor.buffer(id).unwrap().text().to_string()
    })
}

/// The lines of `text` without the blanks they start with.
fn unindented(text: &str) -> Vec<&str> {
    let blank = |c| matches!(c, ' ' | '\t' | '\r');
    text.split('\n')
        .map(|line| line.trim_start_matches(blank))
        .collect()
}

const PIECES: [&str; 49] = [
    "<style lang=\"scss\">",
    "\n</style>\n",
    "#{",
    "\n",
    "\n",
    "\n",
    "\n  ",
    "\n     ",
    " ",
    "<template>",
    "</template>",
    "<script lang=\"ts\">",
    "<script>",
    "</script>",
    "<style>",
    "</style>",
    "<i18n>",
    "</i18n>",
    "<template lang=\"pug\">",
    "{{",
    "}}",
    "<p :a=\"",
    "<p b=\"",
    "<p",
    ":c='",
    "\"",
    "'",
    "`",
    "${",
    "}",
    "{",
    "(",
    ")",
    "[",
    "]",
    ">",
    "/>",
    "</p>",
    "<br>",
    "<pre>",
    "</pre>",
    "<!--",
    "-->",
    "/*",
    "*/",
    "//",
    "a",
    "&&",
    ".d",
];

/// A component with every kind of line that has a place, its parts' tags at the edge.
const RIGHT: &str = r#"<script setup lang="ts">
const a = [
  1,
]
switch (b) {
  case 1:
    go()
}
</script>
<template>
  <Link
    :class="{
      on: c > 1,
    }"
    @click="
      if (d) {
        go(1)
      }
    "
  >
    <template #name="{ e }">
      <br>
      {{ e
        .f }}
    </template>
    {{
      g ? 'h' : `i`
    }}
  </Link>
</template>
<style lang="scss">
.j {
  &:hover {
    k: l;
  }
}
</style>
"#;

proptest! {
    /// Whatever a component is cut to, a save changes the blanks at lines' starts alone, and the next
    /// one nothing.
    #[test]
    fn saving_twice_is_saving_once(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..40)) {
        let text = pieces.concat();
        let [once, twice] = saved(&text);
        prop_assert_eq!(unindented(&once), unindented(&text));
        prop_assert_eq!(twice, once);
    }
    /// A component that is right is what a save makes of its lines, wherever each started.
    #[test]
    fn a_save_finds_every_lines_place(blanks in prop::collection::vec(0..14usize, RIGHT.lines().count())) {
        let lines = RIGHT.lines().zip(blanks);
        let text: std::string::String =
            lines.map(|(line, blanks)| format!("{}{}\n", " ".repeat(blanks), line.trim_start())).collect();
        prop_assert_eq!(saved(&text), [RIGHT, RIGHT]);
    }
}
