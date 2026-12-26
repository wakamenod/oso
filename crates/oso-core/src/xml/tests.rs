//! Tests of the XML reader (ADR 0362): the pieces of each kind of markup, what is open from line to
//! line, that a tag being typed changes nothing past the next one, and the elements that name
//! themselves.
//!
//! Must not depend on: anything but the reader.

use proptest::prelude::*;

use super::*;

/// Each piece of `text`, but signs, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| out.push((&line[range], token)));
    }
    out.retain(|(_, token)| !matches!(token, Token::Equals | Token::Punctuation));
    out
}

/// The state after `text`.
fn after(text: &str) -> State {
    let mut state = State::default();
    for line in text.split_inclusive('\n') {
        state.read(line, |_, _| {});
    }
    state
}

/// Each element of `text` that names itself: its name, and its first and last line.
fn named(text: &str) -> Vec<(&str, usize, usize)> {
    let (mut state, mut open, mut found) = (State::default(), Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open.into_iter().filter_map(Definition::listed));
    found.sort_by_key(|one| one.range.start);
    let row = |at: usize| text[..at].matches('\n').count();
    found
        .into_iter()
        .map(|one| {
            let last = row(one.range.end - 1);
            (&text[one.name], row(one.range.start), last)
        })
        .collect()
}

#[test]
fn tags_attributes_text_and_entities() {
    use Token::*;
    assert_eq!(
        pieces("<?xml version=\"1.0\"?>\n<a:b x='1' xml:id=\"i\"> hi &amp; é &no </a:b><c/>"),
        [
            ("<?xml", InstructionMark),
            ("version", AttributeName(Names::Not)),
            ("\"1.0\"", Value),
            ("?>", InstructionMark),
            ("<", Open),
            ("a:b", ElementName),
            ("x", AttributeName(Names::Not)),
            ("'1'", Value),
            ("xml:id", AttributeName(Names::Id)),
            ("\"i\"", Value),
            (">", Opened(0)),
            ("hi", Text),
            ("&amp;", Entity),
            ("é", Text),
            ("no", Text),
            ("</", Close),
            ("a:b", ElementName),
            (">", Closed(0)),
            ("<", Open),
            ("c", ElementName),
            ("/>", Emptied),
        ]
    );
}

#[test]
fn comments_cdata_and_instructions_hold_markup_as_text() {
    use Token::*;
    assert_eq!(
        pieces("<!-- <a>\n b --><![CDATA[<x y=\"]]><!-->\n--><?php echo \"?>"),
        [
            ("<!-- <a>", Comment),
            (" b -->", Comment),
            ("<![CDATA[", CdataMark),
            ("<x y=\"", Cdata),
            ("]]>", CdataMark),
            ("<!-->", Comment),
            ("-->", Comment),
            ("<?php", InstructionMark),
            ("?>", InstructionMark),
        ]
    );
    // It ended, in quotes too.
    assert_eq!(after("<?php echo \"?>"), State::default());
}

#[test]
fn a_document_type_with_declarations_of_its_own() {
    use Token::*;
    let text = "<!DOCTYPE a SYSTEM \"a.dtd\" [\n<!ENTITY e \"<b>\n]>\">\n<!-- ] -->\n]>\n<a/>";
    assert_eq!(
        pieces(text),
        [
            ("<!DOCTYPE", Declaration),
            ("SYSTEM", Declaration),
            ("\"a.dtd\"", Quoted),
            ("<!ENTITY", Declaration),
            ("\"<b>", Quoted),
            ("]>\"", Quoted),
            ("<!-- ] -->", Comment),
            ("<", Open),
            ("a", ElementName),
            ("/>", Emptied),
        ]
    );
    // One left open ends where the first tag starts.
    assert_eq!(after("<!DOCTYPE a\n<a/>"), State::default());
}

/// What is typed in a tag, its quotes too, changes nothing past the next tag.
#[test]
fn a_tag_or_a_quote_being_typed_ends_at_the_next_tag() {
    for typed in [
        "<",
        "</",
        "<b",
        "<b x",
        "<b x=",
        "<b x=\"",
        "<b x=\"1\" y='",
        "</b",
        "&",
    ] {
        assert_eq!(
            after(&format!("{typed}\n<a/>\n")),
            State::default(),
            "{typed}"
        );
    }
    assert_eq!(pieces("a < b"), [("a", Token::Text), ("b", Token::Text)]);
}

#[test]
fn elements_that_name_themselves_and_where_they_end() {
    let text = "\
<project name=\"tides\">
  <target id=\"i\"
          name=\"build\">
    <echo message=\"x\"/>
  </target>
  <a><b key=\"k\"/></a>
  <x:Grid x:Name=\"grid\"></x:Grid>
</project>
";
    assert_eq!(
        named(text),
        [
            ("tides", 0, 7),
            ("build", 1, 4),
            ("k", 5, 5),
            ("grid", 6, 6)
        ]
    );
    // One that nothing ends is as long as its start tag, and an end tag too many ends nothing.
    assert_eq!(named("</z>\n<a id='1'\n>\n<b>\n"), [("1", 1, 2)]);
    // A tag left open holds its name, but is none once another starts; an empty name is none.
    let mut open = Vec::new();
    State::default().read_definitions((5, "<a id='1' b"), &mut open, |_| panic!("open"));
    assert_eq!((&open[0].range, &open[0].name), (&(5..14), &(12..13)));
    assert_eq!(named("<a id='1'\n<b id=''/><c xmlns:id='u'/>"), []);
}

#[test]
fn a_property_list_s_own_keys_are_named_by_their_text() {
    let text = "<plist>\n<dict>\n<key>Name</key>\n<string>x</string>\n<key>Types</key>\n\
                <array><dict><key>Inner</key></dict></array>\n</dict>\n</plist>\n";
    assert_eq!(named(text), [("Name", 2, 2), ("Types", 4, 4)]);
}

#[test]
fn only_the_outermost_elements_are_followed() {
    let text = "<a id='x'>".repeat(100);
    let mut state = State::default();
    let mut open = Vec::new();
    state.read_definitions((0, &text), &mut open, |_| {});
    assert_eq!(open.len(), 8);
    assert!(size_of::<State>() <= 12);
}

proptest! {
    /// Whatever the text: the pieces are ascending, apart and on whole characters, and each byte
    /// that is no blank is in one.
    #[test]
    fn pieces_cover_a_line(parts in prop::collection::vec(prop::sample::select(vec![
        "<", ">", "/", "!", "?", "--", "[", "]", "<![CDATA[", "]]>", "<!DOCTYPE", "<!--", "-->",
        "\"", "'", "=", "&", ";", "a", "key", "é", " ", "\n", "\t", "<?", "?>", "SYSTEM", "-", ":",
    ]), 0..40)) {
        let text = parts.concat();
        let mut state = State::default();
        for line in text.split_inclusive('\n') {
            let mut end = 0;
            state.read(line, |range, _| {
                assert!(range.start >= end && !range.is_empty());
                assert!(line[end..range.start].trim_ascii().is_empty(), "{line:?} {range:?}");
                assert!(line.is_char_boundary(range.end));
                end = range.end;
            });
            assert!(line[end..].trim_ascii().is_empty(), "{line:?}");
        }
    }
}
