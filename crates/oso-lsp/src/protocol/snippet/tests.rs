//! Tests of reading a snippet (ADR 0379): each form of the grammar, what is left as written, the
//! stops' order and places, what the servers send, the bounds, and that no text breaks it.
//!
//! Must not depend on: `server`, threads or processes.

use proptest::prelude::*;

use super::*;
use crate::limits::{SNIPPET_CHOICE_BYTES_MAX, SNIPPET_CHOICES_MAX, SNIPPET_NUMBER_DIGITS_MAX};

/// What `source` puts in, and each stop's places as the text they cover and where they start.
fn read(source: &str) -> (String, Vec<Vec<(usize, String)>>) {
    let snippet = snippet(source);
    let stops = (snippet.stops.iter())
        .map(|places| {
            (places.iter())
                .map(|place| (place.start, snippet.text[place.clone()].to_owned()))
                .collect()
        })
        .collect();
    (snippet.text, stops)
}

/// Checks `source`'s text and its stops, each by its places' starts and texts.
#[track_caller]
fn reads(source: &str, text: &str, stops: &[&[(usize, &str)]]) {
    let stops: Vec<Vec<(usize, String)>> = (stops.iter())
        .map(|places| {
            (places.iter())
                .map(|&(at, text)| (at, text.to_owned()))
                .collect()
        })
        .collect();
    assert_eq!(read(source), (text.to_owned(), stops), "{source}");
}

/// Checks that `source` keeps its text as `text` and has no stop but its end.
#[track_caller]
fn no_stops(source: &str, text: &str) {
    reads(source, text, &[&[(text.len(), "")]]);
}

#[test]
fn a_call_has_a_stop_for_each_argument_and_ends_after_it() {
    reads(
        "add(${1:int price}, ${2:int count})",
        "add(int price, int count)",
        &[&[(4, "int price")], &[(15, "int count")], &[(25, "")]],
    );
    no_stops("clear()", "clear()");
    reads("f($0)", "f()", &[&[(2, "")]]);
    reads("f($1)$0", "f()", &[&[(2, "")], &[(3, "")]]);
}

#[test]
fn stops_go_by_their_numbers_and_the_last_is_zero() {
    reads(
        "${10:c} $0 ${2:b} ${1:a}",
        "c  b a",
        &[&[(5, "a")], &[(3, "b")], &[(0, "c")], &[(2, "")]],
    );
    // An end with a text of its own, as a body.
    reads(
        "if ${1:cond} {\n\t${0:body}\n}",
        "if cond {\n\tbody\n}",
        &[&[(3, "cond")], &[(11, "body")]],
    );
}

#[test]
fn a_stop_inside_another_has_its_own_place() {
    reads(
        "${1:outer ${2:inner}}!",
        "outer inner!",
        &[&[(0, "outer inner")], &[(6, "inner")], &[(12, "")]],
    );
    // A comma that goes with its argument.
    reads(
        "f(${1:value}${2:, rest})",
        "f(value, rest)",
        &[&[(2, "value")], &[(7, ", rest")], &[(14, "")]],
    );
}

#[test]
fn a_number_again_is_another_place_with_the_same_text() {
    reads(
        "$1 = {${1:x}}; ${1}",
        "x = {x}; x",
        &[&[(0, "x"), (5, "x"), (9, "x")], &[(10, "")]],
    );
    reads(
        "<${1:a}></${1:a}>",
        "<a></a>",
        &[&[(1, "a"), (5, "a")], &[(7, "")]],
    );
    reads("$1$1", "", &[&[(0, ""), (0, "")], &[(0, "")]]);
    reads("${0}<b>${0}", "<b>", &[&[(0, ""), (3, "")]]);
    // The first text written, though the one inside closes first; and mirrors inside a text.
    reads(
        "${1:a $2}-$1-${2:b}",
        "a b-a b-b",
        &[&[(0, "a b"), (4, "a b")], &[(2, "b"), (8, "b")], &[(9, "")]],
    );
    reads("${1:}${1:a}", "aa", &[&[(0, "a"), (1, "a")], &[(2, "")]]);
}

#[test]
fn a_number_with_another_text_is_a_stop_of_its_own() {
    reads(
        "${1:a} = 1\n${1:b} = $1",
        "a = 1\nb = a",
        &[&[(0, "a"), (10, "a")], &[(6, "b")], &[(11, "")]],
    );
}

#[test]
fn a_choice_offers_its_texts_with_what_is_escaped_read() {
    let offered = |source: &str| snippet(source).choices;
    let two = |at, one: &str, other: &str| vec![(at, vec![one.to_owned(), other.to_owned()])];
    // `$2` comes after `$1`, wherever it is written.
    assert_eq!(offered("${2|a,b|} $1"), two(1, "a", "b"));
    assert_eq!(offered(r"${1|a\,b,c\|\}\$\\|} $1"), two(0, "a,b", r"c|}$\"));
    // One text, the same one twice or an empty one is none to choose, and nor is where it ends.
    for source in ["${1|a|}", "${1|a,a|}", "${1|a,,|}", "${0|a,b|}", "${1|a,b"] {
        assert_eq!(offered(source), [], "{source}");
    }
    let many = (0..100)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        offered(&format!("${{1|{many}|}}"))[0].1.len(),
        SNIPPET_CHOICES_MAX
    );
    let long = "c".repeat(SNIPPET_CHOICE_BYTES_MAX + 1);
    assert_eq!(offered(&format!("${{1|a,{long},b|}}")), two(0, "a", "b"));
}

#[test]
fn a_choice_goes_in_as_its_first() {
    reads(
        "${1|one,two|} ${2|only|}",
        "one only",
        &[&[(0, "one")], &[(4, "only")], &[(8, "")]],
    );
    reads("${1|,x|}", "", &[&[(0, "")], &[(0, "")]]);
    reads(
        r"${1|a\,\|\}\$\\b,c|}",
        r"a,|}$\b",
        &[&[(0, r"a,|}$\b")], &[(7, "")]],
    );
    reads("${1| , static |}x", " x", &[&[(0, " ")], &[(2, "")]]);
}

#[test]
fn a_variable_gives_nothing_but_the_text_it_brings() {
    no_stops("a $TM_FILEPATH${TM_DIRECTORY} b", "a  b");
    no_stops("${TM_SELECTED_TEXT:sel}!", "sel!");
    no_stops("${ANY:text}!", "text!");
    reads("${ANY:${1:a}}", "a", &[&[(0, "a")], &[(1, "")]]);
    // One the protocol does not name is text, as a server that escapes too little sends.
    no_stops("$HOME/$x é", "$HOME/$x é");
    no_stops("${HOME}", "${HOME}");
    reads("${1:${HOME}}", "${HOME}", &[&[(0, "${HOME}")], &[(7, "")]]);
}

#[test]
fn a_transform_is_never_run() {
    no_stops(r"${TM_FILENAME/(.*)\..+$/$1/}!", "!");
    no_stops("${ANY/a{2}/${1:/upcase}/g}!", "!");
    reads(
        "${1:name} ${1/(.*)/${1:/upcase}/}!",
        "name name!",
        &[&[(0, "name"), (5, "name")], &[(10, "")]],
    );
}

#[test]
fn a_backslash_escapes_only_what_the_grammar_says() {
    no_stops(r"\$1 \${1:a\} \\", r"$1 ${1:a} \");
    no_stops(r"\end \, \| \", r"\end \, \| \");
    reads(r"f(${1:\$a\}})", "f($a})", &[&[(2, "$a}")], &[(6, "")]]);
    no_stops(r"\é", r"\é");
}

#[test]
fn what_does_not_read_is_left_as_written() {
    no_stops("a } b { $ {} ${} $", "a } b { $ {} ${} $");
    no_stops("${1:open", "${1:open");
    no_stops("${1", "${1");
    no_stops("${1x}", "${1x}");
    no_stops("${1|a,b}", "${1|a,b}");
    no_stops("${1/a/b", "${1/a/b");
    no_stops("${ANY:x", "${ANY:x");
    // What is inside one with no end still reads.
    reads("${1:a ${2:b} ", "${1:a b ", &[&[(6, "b")], &[(8, "")]]);
}

#[test]
fn a_text_is_read_whatever_its_letters_are() {
    reads(
        "関数(${1:値}) ${2|é,ü|}",
        "関数(値) é",
        &[&[(7, "値")], &[(12, "é")], &[(14, "")]],
    );
}

#[test]
fn a_stop_inside_itself_leaves_the_text_and_no_stops() {
    no_stops("${1:a $1}", "a ");
    no_stops("${1:a ${1:b}}", "a b");
    no_stops("${1:a$2}${2:b$1}", "ab");
}

#[test]
fn past_a_bound_the_text_goes_in_with_no_stops() {
    let call = |stops: usize| {
        let arguments: Vec<_> = (1..=stops).map(|n| format!("${{{n}:a}}")).collect();
        arguments.join(",")
    };
    let text = |stops: usize| vec!["a"; stops].join(",");
    let read = snippet(&call(SNIPPET_STOPS_MAX));
    assert_eq!(read.stops.len(), SNIPPET_STOPS_MAX + 1, "and its end");
    no_stops(&call(SNIPPET_STOPS_MAX + 1), &text(SNIPPET_STOPS_MAX + 1));

    // Different texts of one number are stops too.
    let texts = |stops: usize| {
        (0..stops)
            .map(|n| format!("${{1:<{n}>}}"))
            .collect::<String>()
    };
    assert_eq!(snippet(&texts(SNIPPET_STOPS_MAX)).stops.len(), 65);
    assert_eq!(snippet(&texts(SNIPPET_STOPS_MAX + 1)).stops.len(), 1);

    let mirrors = |places: usize| format!("${{1:a}}{}", "$1".repeat(places - 1));
    let read = snippet(&mirrors(SNIPPET_PLACES_MAX));
    assert_eq!(read.stops[0].len(), SNIPPET_PLACES_MAX);
    no_stops(&mirrors(SNIPPET_PLACES_MAX + 1), "a");

    let nested = |deep: usize| {
        let opened: String = (1..=deep).map(|n| format!("${{{n}:x")).collect();
        opened + &"}".repeat(deep)
    };
    let read = snippet(&nested(SNIPPET_NESTING_MAX));
    assert_eq!(read.stops.len(), SNIPPET_NESTING_MAX + 1);
    let deep = SNIPPET_NESTING_MAX + 1;
    no_stops(&nested(deep), &"x".repeat(deep));

    let number = "1".repeat(SNIPPET_NUMBER_DIGITS_MAX);
    reads(&format!("${number}"), "", &[&[(0, "")], &[(0, "")]]);
    no_stops(&format!("${number}1"), &format!("${number}1"));
    no_stops(&format!("${{{number}1}}"), &format!("${{{number}1}}"));

    let choice = "c".repeat(SNIPPET_CHOICE_BYTES_MAX);
    assert_eq!(snippet(&format!("${{1|{choice},d|}}")).text, choice);
    assert_eq!(snippet(&format!("${{1|{choice}c,d|}}")).text, "");
}

#[test]
fn mirrors_cannot_make_a_text_past_its_bound() {
    let half = "h".repeat(INSERT_TEXT_BYTES_MAX / 2);
    let read = snippet(&format!("${{1:{half}}}$1"));
    assert_eq!(read.text.len(), INSERT_TEXT_BYTES_MAX, "at its bound");
    assert_eq!(read.stops[0].len(), 2);
    no_stops(&format!("${{1:{half}}}$1."), &format!("{half}."));
    // Each twice the one after it: 64 of them would be past any memory.
    let doubling = |last: &str| {
        let twice: String = (1..SNIPPET_STOPS_MAX)
            .map(|n| format!("${{{n}:${}${}}}", n + 1, n + 1))
            .collect();
        format!("{twice}${{{SNIPPET_STOPS_MAX}:{last}}}")
    };
    no_stops(&doubling("x"), "x");
    assert_eq!(snippet(&doubling("")).text, "", "nor past any time");
}

#[test]
fn its_debug_says_nothing_of_its_text() {
    let said = format!("{:?}", snippet("secret(${1:word})"));
    assert_eq!(said, "Snippet { bytes: 12, stops: 2, .. }");
}

/// Texts made of the grammar's own pieces, most of which read as something.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("$"),
        Just("${"),
        Just("}"),
        Just("|}"),
        Just("1"),
        Just("2"),
        Just("0"),
        Just("$1"),
        Just("$2"),
        Just("${1:"),
        Just("${2:"),
        Just("${3:a}"),
        Just("${1|"),
        Just("${1/"),
        Just("/"),
        Just(":"),
        Just(","),
        Just("|"),
        Just("\\"),
        Just("TM_FILENAME"),
        Just("${ANY:"),
        Just("a"),
        Just("é"),
        Just("\n"),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

/// What holds of any snippet read.
fn holds(source: &str) -> Result<(), TestCaseError> {
    let read = snippet(source);
    prop_assert!(read.text.len() <= INSERT_TEXT_BYTES_MAX.max(source.len()));
    prop_assert!(!read.stops.is_empty() && read.stops.len() <= SNIPPET_STOPS_MAX + 1);
    let places: usize = read.stops.iter().map(Vec::len).sum();
    prop_assert!(places <= SNIPPET_PLACES_MAX + 1);
    for places in &read.stops {
        prop_assert!(!places.is_empty());
        // Each at characters' edges, and a stop's places the same text, in order and apart.
        let texts: Vec<_> = places.iter().map(|at| read.text.get(at.clone())).collect();
        prop_assert!(texts.iter().all(|text| text.is_some() && *text == texts[0]));
        prop_assert!(places.windows(2).all(|two| two[0].end <= two[1].start));
    }
    Ok(())
}

proptest! {
    /// Any text reads within the bounds, with its stops where text is.
    #[test]
    fn fuzz(any in ".{0,60}", pieces in pieces()) {
        holds(&any)?;
        holds(&pieces)?;
    }

    /// A text with every character of the grammar escaped comes back as it was, with no stop.
    #[test]
    fn an_escaped_text_is_itself(text in r"[$}\\{a|,é:/1]{0,40}") {
        let escaped = text.replace('\\', r"\\").replace('$', r"\$").replace('}', r"\}");
        no_stops(&escaped, &text);
    }
}
