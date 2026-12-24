//! Tests of where no completion is asked for in a Dockerfile (ADR 0349, step 8).
//!
//! Must not depend on: the servers or the editor.

use super::*;

/// Whether the place `|` marks in `text` may be in a `FROM`.
fn at(text: &str) -> bool {
    let offset = text.find('|').expect("a place");
    may_be_in_from(&Rope::from(text.replacen('|', "", 1).as_str()), offset)
}

#[test]
fn a_from_is_one_from_its_word_to_its_end() {
    for text in [
        "FROM alpine:|",
        "FROM|",
        "FR|OM alpine",
        "from al|pine AS build",
        "  From --platform=|",
        "\u{feff}FROM a|",
        "ARG X=1\nFROM a:|\nRUN b",
        "ONBUILD FROM a:|",
        "onbuild \t from a:|",
        "FROM a:|\r\nRUN b\r\n",
    ] {
        assert!(at(text), "{text:?}");
    }
}

#[test]
fn a_from_goes_on_over_joined_lines_by_either_escape() {
    for text in [
        "FROM \\\n  alpine:|",
        "FROM \\  \n  alpine:|",
        "FROM \\\r\n  alpine:|\r\n",
        "FROM `\n  alpine:|",
        "# escape=`\nFROM `\n  alpine:|",
        "FROM \\\n# a comment\n\n  alpine:|",
        "FROM a \\\n  # in a comment|\n  AS b",
        "FROM \\\n|",
        "FROM \\\n --platform=x \\\n  alpine:|",
        "ONBUILD \\\n FROM a:|",
        "FR\\\nOM alpine:|",
        "FROM\\\nalpine:|",
        "RUN a \\\nFROM b:|",
    ] {
        assert!(at(text), "{text:?}");
    }
}

#[test]
fn every_other_place_is_none() {
    for text in [
        "|",
        "FRO|",
        "RUN a|",
        "FROM a\n|",
        "FROM a\nRUN b|",
        "FROM a\r\nRUN b|",
        "FROM a\n# comment\nCOPY --from=|",
        "FROM a\nRUN b \\\n  && from|",
        "FROMAGE a|",
        "FROM_X a|",
        "ONBUILD RUN a|",
        "ONBUILDFROM a|",
        "# FROM a|",
        "ENV A=日本語 B=|",
    ] {
        assert!(!at(text), "{text:?}");
    }
}

#[test]
fn past_the_reach_a_joined_line_counts_and_another_does_not() {
    let long = "  && true \\\n".repeat(REACH / 8);
    assert!(at(&format!("RUN a \\\n{long}  && b|")), "cannot be told");
    assert!(
        at(&format!("RUN {}|", "a".repeat(REACH + 1))),
        "one long line"
    );
    // A long file does not end completion: only the instruction is read.
    let file = "RUN true\n".repeat(REACH / 4);
    assert!(!at(&format!("{file}RUN a|")));
    assert!(at(&format!("{file}FROM a:|")));
}
