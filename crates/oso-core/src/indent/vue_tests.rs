//! Tests of a Vue component's rules (ADR 0367, step 5): scripts and styles at the edge, the template,
//! values and `{{ }}` as code, parts whose lines are kept, and what is being typed.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::nesting_tests::{fixed, new_line, row, two};
use super::{Answer, Budget, Line, vue};
use crate::rope::Rope;
use crate::test_time::costs_its_length;

#[test]
fn a_component_as_it_is_written() {
    fixed(
        vue,
        two(),
        r#"<script setup lang="ts" generic="T extends string">
import { ref } from 'vue'

const a = ref<Array<number>>([]) // </div>
function go(n: number) {
  switch (n) {
    case 1:
      return a
        .value
  }
}
</script>

<template>
  <div v-if="a < b && c > d" class="e">
    <Link>
      text {{ a < b ? 'x' : "y" }}
      <br>
      <Order
        v-for="(order, i) in orders"
        :key="order.id"
        @click="go(1)"
      >
        <template #name="{ word }">{{ word }}</template>
      </Order>
    </Link>
  </div>
</template>

<style scoped lang="scss">
.on {
  color: red;
  &:hover {
    color: blue;
  }
}
</style>
"#,
    );
}

/// The code of a value or a `{{ }}` over several lines goes one level in from the line it starts on.
#[test]
fn code_over_several_lines_in_the_template() {
    fixed(
        vue,
        two(),
        r#"<template>
  <a
    :class="{
      on: x > 1,
      off: [
        '}',
      ],
    }"
    @click="
      go(1);
      if (b) {
        go(2);
      }
    "
    v-if="a &&
      b"
  >
    {{
      go({
        a: 1,
      })
    }}
    <b :c='d("e")'>{{ f(
      1,
    ) }}</b>
    <i>g</i>
  </a>
</template>
"#,
    );
}

#[test]
fn a_value_that_is_no_code_and_parts_not_read_are_kept() {
    let text = "<template>\n  <p title=\"a\n b\">\n</p>\n</template>\n<i18n>\n{\n   \"a\": 1\n}\n  </i18n>\n\
                <template lang=\"pug\">\ndiv\n   p a\n</template>\n<style lang=stylus>\n.a\n  b c\n</style>\n";
    for kept in [2, 6, 7, 8, 11, 12, 15, 16] {
        assert_eq!(row(vue, two(), text, kept), Answer::Keep, "{kept}");
    }
    for (at, column) in [(3, 2), (9, 0), (13, 0), (17, 0)] {
        assert_eq!(row(vue, two(), text, at), Answer::Column(column), "{at}");
    }
}

#[test]
fn elements_in_a_tsx_script() {
    let script = |lang| {
        format!(
            "<script lang=\"{lang}\">\nconst a = (\n  <div>\n    <b />\n  </div>\n)\n</script>\n"
        )
    };
    fixed(vue, two(), &script("tsx"));
    fixed(vue, two(), &script("jsx"));
}

/// What is left open while it is typed ends with its value, or before the next tag or `{{`.
#[test]
fn what_is_being_typed_moves_nothing_after_it() {
    for open in [
        "{{ go(",
        "{{ 'a",
        "{{",
        "<i :a=\"go([\">b</i>",
        "<i :a=\"'\">b</i>",
    ] {
        for next in ["<b>c</b>", "{{ d }}", "<!-- e -->"] {
            fixed(
                vue,
                two(),
                &format!("<template>\n  <p>\n    {open}\n    {next}\n    f\n  </p>\n</template>\n"),
            );
        }
    }
}

#[test]
fn a_new_line_in_each_part() {
    for (text, column) in [
        ("<script setup>", 0),
        ("<script>\nif (a) {", 2),
        ("<style>", 0),
        ("<style>\n.a {", 2),
        ("<template>", 2),
        ("<template>\n  <Input>", 4),
        ("<template>\n  <input>", 2),
        ("<template>\n  <p :a=\"{", 4),
        ("<template>\n  <p\n    :a=\"b\"", 4),
        ("<template>\n  {{", 4),
    ] {
        assert_eq!(
            new_line(vue, two(), text, text.len()),
            Answer::Column(column),
            "{text}"
        );
    }
}

/// Past the lookback, a new line after a script's tag stays at the edge.
#[test]
fn past_the_lookback_a_part_starts_at_the_edge() {
    let long = "a\n".repeat(super::LINE_LOOKBACK);
    let settings = two();
    for (tag, column) in [
        ("<script>", 0),
        ("<style lang=\"scss\">", 0),
        ("<template>", 2),
    ] {
        let text = format!("{long}{tag}");
        let rope = Rope::from(text.as_str());
        let mut budget = Budget::with_limit(0);
        let answer = vue(&rope, settings, &[Line::New(text.len())], &mut budget);
        assert_eq!(answer, [Answer::Column(column)], "{tag}");
    }
}

/// `text` as a save leaves it.
fn reindent(text: &str) -> String {
    let rope = Rope::from(text);
    let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let answers = vue(&rope, two(), &rows, &mut Budget::new());
    let lines = text.split('\n').zip(answers);
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !line.trim().is_empty() => " ".repeat(column) + line.trim_start(),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// A style in SCSS goes by SCSS's rules (ADR 0386), and what follows it by HTML's.
#[test]
fn a_style_in_scss_follows_its_own_rules() {
    let text = "<style\n  scoped\n  lang=\"scss\"\n>\n// It's { one\n$a: (\n  b: 1,\n  c:\n    2,\n);\n.d {\n  e: f\n    g;\n  &:hover,\n  .h-#{$i} {\n    @include j;\n  }\n  /* k\n   * l */\n}\n</style>\n<template>\n  <p>\n    m\n  </p>\n</template>\n<style>\n.n {\n  o: p;\n}\n</style>\n";
    assert_eq!(reindent(text), text);
    let flat: Vec<_> = text.split('\n').map(str::trim_start).collect();
    // What goes on in a comment or a tag keeps less.
    let flat = flat.join("\n").replace("\n* l */", "\n * l */");
    assert_eq!(reindent(&flat), text);
    // The style's end ends all that is open in it, and one that starts on its tag's line goes by CSS's.
    for open in [".a {\n  b: \"c", "/* d", "$e: (", "#{"] {
        let text =
            format!("<style lang=\"scss\">\n{open}\n</style>\n<template>\n  f\n</template>\n");
        assert_eq!(reindent(&text), text, "{open}");
    }
    let text = "<style lang=\"scss\">.a {\n    b: c;\n  }\n  $d: (\n    e: 1,\n  );\n</style>\n";
    let once = reindent(text);
    assert_eq!(reindent(&once), once);
}

/// Strings and comments in the template's code, and a start tag over several lines.
#[test]
fn what_a_line_starts_inside_is_kept_and_a_lang_on_its_own_line_counts() {
    let text = "<template>\n  <!-- a\n b -->\n  <p :b=\"`c\n ${d}\n  `\" e/>\n  <pre>\n f {{ g\n</pre>\n</template>\n";
    for kept in [2, 4, 5, 7] {
        assert_eq!(row(vue, two(), text, kept), Answer::Keep, "{kept}");
    }
    let text = "<script\n  setup\n  lang=\"tsx\"\n>\nconst a = (\n  <b>\n    c\n  </b>\n)\n</script>\n\
                <script src=\"d\" />\n<style>\n.e\n{\n  f: g\n}\n</style>\n";
    fixed(vue, two(), text);
}

/// The end of a value or a `{{ }}` is looked for once a line and once for each, so a line costs its length.
#[test]
fn crafted_lines_cost_their_length() {
    let deep = "<a>".repeat(250);
    for piece in [
        "{{",
        "{{ a }}",
        "<a :b=\"",
        ":b='c' ",
        "{{ ([{",
        "<a :b=\"{{",
        "{{\n",
        "}}",
    ] {
        let text = |part| {
            let line = piece.repeat(40_000 / piece.len() / part);
            Rope::from(format!("<template>{deep}<p {line}\n").as_str())
        };
        // Linear, a few milliseconds in a debug build; the square of 40 KB took seconds.
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            vue(rope, two(), &[Line::New(rope.len())], &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

const PIECES: [&str; 29] = [
    "<style lang=\"scss\">\n",
    "</style>\n",
    "#{",
    "\n",
    "\n",
    "<template>\n",
    "</template>\n",
    "<script lang=",
    "<script>\n",
    "</script>\n",
    "<style>",
    "<i18n>\n",
    "</i18n>",
    "{{",
    "}}",
    "<p :a=\"",
    "<p lang='",
    "\"",
    "'",
    "`${",
    "}",
    "{",
    ">",
    "/>",
    "</p>",
    "<!--",
    "//",
    "\u{e9}",
    "  ",
];

proptest! {
    /// Every line gets an answer, whatever is cut short.
    #[test]
    fn cut_components_never_panic(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..60)) {
        let text = pieces.concat();
        let rope = Rope::from(text.as_str());
        let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
        prop_assert_eq!(vue(&rope, two(), &rows, &mut Budget::new()).len(), rows.len());
        let ends: Vec<_> = (0..rope.line_count()).map(|row| Line::New(rope.line_end(row))).collect();
        prop_assert_eq!(vue(&rope, two(), &ends, &mut Budget::new()).len(), ends.len());
    }
}
