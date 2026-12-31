//! Tests of XML's indentation rules (ADR 0362): elements, attributes, what keeps its lines, and a
//! new line's place.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::{Answer, Budget, LINE_LOOKBACK, Line, Settings, Style, xml};
use crate::rope::Rope;
use crate::test_time::costs_its_length;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// `text` with every line that the rules answer a column for put there.
fn reindented(text: &str) -> String {
    let rope = Rope::from(text);
    let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let answers = xml(&rope, two(), &rows, &mut Budget::new());
    let lines = text.split('\n').zip(answers).map(|(line, answer)| {
        let past = line.trim_start_matches(' ');
        match answer {
            Answer::Column(column) if !past.is_empty() => " ".repeat(column) + past,
            _ => line.to_owned(),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The answer for a new line at the end of `text`, with `after` past it.
fn new_line(text: &str, after: &str) -> Answer {
    let rope = Rope::from(format!("{text}{after}").as_str());
    xml(&rope, two(), &[Line::New(text.len())], &mut Budget::new())[0]
}

/// `text`, indented as the rules do, is found so from no indentation at all, and stays.
fn from_flat(text: &str) {
    let flat: Vec<_> = text.split('\n').map(str::trim_start).collect();
    assert_eq!(reindented(&flat.join("\n")), text);
    assert_eq!(reindented(text), text);
}

#[test]
fn elements_go_in_and_their_end_tags_back() {
    from_flat(
        "\
<?xml version=\"1.0\"?>
<!DOCTYPE a [
  <!ELEMENT a (b)>
  <!ENTITY e \"<b>\">
]>
<a>
  <b/>
  <!-- note -->
  <c><d>
    <e x='1'>text &amp; more</e>
  </d>
  </c>
  <f>
  </f>
</a>
",
    );
}

#[test]
fn a_property_list_holds_its_dictionary_at_its_own_column() {
    from_flat(
        "\
<plist version=\"1.0\">
<dict>
  <key>a</key>
  <array>
    <string>b</string>
  </array>
</dict>
</plist>
",
    );
}

#[test]
fn attributes_line_up_with_the_first_or_go_one_level_in() {
    from_flat(
        "\
<project xmlns=\"u\"
         xmlns:x=\"v\"
         x:y=\"w\">
  <view
    id=\"1\"
    name=\"é\"
  >
    <z/>
  </view>
  <view
    id=\"2\"/>
  <é名 a=\"1\"
       b=\"2\"
  />
</project>
",
    );
}

#[test]
fn text_and_what_is_read_as_it_stands_keep_their_lines() {
    let text = "\
<a>
  <b>one
 two
      three</b>
  <![CDATA[
x < y
      z]]>
  <c d=\"1
2\"/>
  <?php
echo 1;
  ?>
  <pre xml:space=\"preserve\">
<b/>
      <c>
 </c>
</pre>
  <d/>
</a>
";
    assert_eq!(reindented(text), text);
    // Inside it, `default` ends it.
    let text = "<a xml:space='preserve'>\n<b xml:space='default'>\n<c/>\n </b>\n   <d/>\n</a>";
    let after = "<a xml:space='preserve'>\n<b xml:space='default'>\n  <c/>\n</b>\n   <d/>\n</a>";
    assert_eq!(reindented(text), after);
}

#[test]
fn a_comment_moves_with_the_line_it_opens_on() {
    assert_eq!(
        reindented("<a>\n<!-- one\n     two -->\n</a>"),
        "<a>\n  <!-- one\n       two -->\n</a>"
    );
}

#[test]
fn a_new_line_goes_in_past_a_start_tag_and_back_before_an_end_tag() {
    let column = Answer::Column;
    for (text, after, answer) in [
        ("<a>", "", column(2)),
        ("<a>", "</a>", column(0)),
        ("<a>\n  <b/>", "", column(2)),
        ("<a>\n  <b>x</b>", "", column(2)),
        ("<a>\n  <b>\n    x\n  </b>", "", column(2)),
        ("<a>\n  <b>some text", "", column(4)),
        ("<a>\n  <b", "", column(4)),
        ("<a>\n  <b c=\"1\"", "", column(5)),
        ("<a>\n  <b c=\"1", "", Answer::Keep),
        ("<a>\n  <!-- one", "", column(2)),
        ("<a>\n  <![CDATA[\n      x", "", column(6)),
        ("<a xml:space=\"preserve\">", "", Answer::Keep),
        // An end tag too many ends nothing.
        ("</a>\n</b>\n<c>", "", column(2)),
    ] {
        assert_eq!(new_line(text, after), answer, "{text:?} {after:?}");
    }
}

/// Past the reach, a new line follows the one before: in after a tag left open, and back before an
/// end tag.
#[test]
fn past_the_reach_a_new_line_follows_the_line_before() {
    let long = "<a>\n".to_owned() + &"    <p>x</p>\n".repeat(LINE_LOOKBACK / 12);
    for (last, after, column) in [
        ("    <b>", "", 6),
        ("    <b>x</b>", "", 4),
        ("    <b", "", 6),
        ("    <b/>", "</a>", 2),
    ] {
        let answer = new_line(&(long.clone() + last), after);
        assert_eq!(answer, Answer::Column(column), "{last:?} {after:?}");
    }
}

/// Crafted text costs its length, and elements past the deepest kept get no wrong answer.
#[test]
fn deep_elements_cost_their_length() {
    let deep = |part| {
        let depth = 5_000 / part;
        "<a>".repeat(depth) + "\n" + &"</a>".repeat(depth - 1) + "\n"
    };
    let answer = costs_its_length(Duration::from_millis(250), "elements", deep, |deep| {
        new_line(deep, "")
    });
    assert_eq!(answer, Answer::Column(2));
}
