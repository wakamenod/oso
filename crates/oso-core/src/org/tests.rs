//! Tests of Org's line kinds and outline, on synthetic Org.
//!
//! Must not depend on: any Org file but the text written here.

use std::ops::Range;

use super::{Element, Headline, Outline, SrcBlock, lines};
use crate::rope::Rope;

/// Each line's kind, by name, the heading's fields as text.
fn kinds(text: &str) -> Vec<String> {
    let rope = Rope::from(text);
    lines(&rope, 0..rope.len())
        .map(|(range, element)| {
            let slice = |r: Range<usize>| text[r].to_owned();
            match element {
                Element::Heading { level, todo, tags } => format!(
                    "Heading {level} {} {}",
                    todo.map_or("-".into(), slice),
                    tags.map_or("-".into(), slice)
                ),
                other => {
                    let _ = range;
                    format!("{other:?}")
                }
            }
        })
        .collect()
}

#[test]
fn each_line_has_its_kind() {
    let text = "\
#+title: Notes
* TODO Heading one  :work:home:
Some text.
** DONE Two
*** Three
#+NAME: block
#+begin_src emacs-lisp :tangle ~/init.el
(setq a 1)
- not a list
#+end_src
- item
+ item
  * item
1. one
2) two
| a | b |
# comment
#
:PROPERTIES:
:ID: 1234
:header-args:sh: :tangle x
not a property
:END:
#not a comment
*bold* is no heading
";
    assert_eq!(
        kinds(text),
        [
            "Keyword",
            "Heading 1 TODO :work:home:",
            "Text",
            "Heading 2 DONE -",
            "Heading 3 - -",
            "Keyword",
            "BlockBegin",
            "Text",
            "Text",
            "BlockEnd",
            "ListItem",
            "ListItem",
            "ListItem",
            "ListItem",
            "ListItem",
            "TableRow",
            "Comment",
            "Comment",
            "DrawerBegin",
            "Property",
            "Property",
            "Text",
            "DrawerEnd",
            "Text",
            "Text",
            // The empty line after the last line break.
            "Text",
        ]
    );
}

#[test]
fn headings_read_as_org_reads_them() {
    for (line, expected) in [
        ("* a", "Heading 1 - -"),
        ("*", "Text"),
        ("*a", "Text"),
        ("*\tx", "Text"),
        (" * a", "ListItem"),
        ("* ", "Heading 1 - -"),
        ("*  TODO  x", "Heading 1 TODO -"),
        ("* TODOx", "Heading 1 - -"),
        ("* todo x", "Heading 1 - -"),
        ("* TODO", "Heading 1 TODO -"),
        ("* :a:", "Heading 1 - :a:"),
        ("* x :a:b:  ", "Heading 1 - :a:b:"),
        ("* x:a:", "Heading 1 - -"),
        ("* x ::", "Heading 1 - -"),
        ("* x :a b:", "Heading 1 - -"),
        ("* x :é_@#%:", "Heading 1 - :é_@#%:"),
        ("* DONE :a:", "Heading 1 DONE :a:"),
        ("***** deep", "Heading 5 - -"),
    ] {
        assert_eq!(kinds(line), [expected], "{line:?}");
    }
}

#[test]
fn keywords_comments_lists_and_tables() {
    for (line, expected) in [
        ("#+title: x", "Keyword"),
        ("#+TITLE:", "Keyword"),
        ("  #+name: x", "Keyword"),
        ("#+a:b: c", "Keyword"),
        ("#+title:x", "Text"),
        ("#+title:\tx", "Text"),
        ("#+: x", "Text"),
        ("#+title", "Text"),
        ("#+begin_src", "Text"),
        ("#+end_src", "Text"),
        ("# x", "Comment"),
        ("  #", "Comment"),
        ("#x", "Text"),
        ("- ", "ListItem"),
        ("-", "ListItem"),
        ("-\tx", "ListItem"),
        ("-x", "Text"),
        ("-----", "Text"),
        ("10. x", "ListItem"),
        ("10) x", "ListItem"),
        ("10.x", "Text"),
        ("a. x", "Text"),
        ("|", "TableRow"),
        ("  | x", "TableRow"),
        (":END:", "Text"),
        (":x:", "Text"),
        (": fixed", "Text"),
        ("", "Text"),
    ] {
        assert_eq!(kinds(line), [expected], "{line:?}");
    }
}

#[test]
fn a_block_needs_its_end_before_the_next_heading() {
    let text = "#+begin_src sh\n* heading\n#+end_src\n";
    assert_eq!(kinds(text), ["Text", "Heading 1 - -", "Text", "Text"]);
    let text = "#+BEGIN_SRC sh\necho\n#+end_SRC  \n";
    assert_eq!(kinds(text), ["BlockBegin", "Text", "BlockEnd", "Text"]);
    // Another name's end closes nothing.
    let text = "#+begin_src\nx\n#+end_example\n#+end_src";
    assert_eq!(kinds(text), ["BlockBegin", "Text", "Text", "BlockEnd"]);
    // The end must be alone on its line.
    let text = "#+begin_src\n#+end_src x\n";
    assert_eq!(kinds(text), ["Text", "Text", "Text"]);
    // `#+begin_srcx` is a block of another name.
    let text = "#+begin_srcx\n#+end_src\n#+end_srcx";
    assert_eq!(kinds(text), ["BlockBegin", "Text", "BlockEnd"]);
}

#[test]
fn a_raw_blocks_lines_are_text_and_a_greater_blocks_are_org() {
    let text = "\
#+begin_example
- a
#+end_example
#+begin_quote
- a
#+begin_src
| x
#+end_src
#+end_quote
";
    assert_eq!(
        kinds(text),
        [
            "BlockBegin",
            "Text",
            "BlockEnd",
            "BlockBegin",
            "ListItem",
            "BlockBegin",
            "Text",
            "BlockEnd",
            "BlockEnd",
            "Text",
        ]
    );
}

#[test]
fn a_block_in_a_block_ends_before_its_container() {
    // The inner quote finds no end before the outer one's: it is text, as in Org.
    let text = "#+begin_quote\n#+begin_quote\n#+end_quote\n#+end_quote";
    assert_eq!(kinds(text), ["BlockBegin", "Text", "BlockEnd", "Text"]);
    // A drawer in a quote ends before the quote does.
    let text = "#+begin_quote\n:A:\n#+end_quote\n:END:";
    assert_eq!(kinds(text), ["BlockBegin", "Text", "BlockEnd", "Text"]);
}

#[test]
fn drawers_hold_no_drawers_and_close_at_end() {
    let text = ":LOGBOOK:\n:A:\n- x\n:end:\n:END:\n";
    assert_eq!(
        kinds(text),
        [
            "DrawerBegin",
            "Text",
            "ListItem",
            "DrawerEnd",
            "Text",
            "Text"
        ]
    );
    // `:END:` opens a drawer where none is open and another closes it, as in Org.
    let text = ":END:\nx\n:END:";
    assert_eq!(kinds(text), ["DrawerBegin", "Text", "DrawerEnd"]);
    // No `:END:` before the heading.
    let text = ":PROPERTIES:\n:ID: x\n* h\n:END:";
    assert_eq!(kinds(text), ["Text", "Text", "Heading 1 - -", "Text"]);
}

#[test]
fn line_ranges_leave_out_line_breaks() {
    let text = "* a\r\nb\n\nc";
    let rope = Rope::from(text);
    let ranges: Vec<_> = lines(&rope, 0..rope.len()).map(|(r, _)| r).collect();
    assert_eq!(ranges, [0..3, 5..6, 7..7, 8..9]);
}

#[test]
fn a_range_gives_the_lines_it_touches() {
    let text = "a\n* b\nc\nd\n";
    let rope = Rope::from(text);
    let starts =
        |range: Range<usize>| -> Vec<usize> { lines(&rope, range).map(|(r, _)| r.start).collect() };
    assert_eq!(starts(3..3), [2]);
    assert_eq!(starts(3..6), [2]);
    assert_eq!(starts(3..7), [2, 6]);
    assert_eq!(starts(0..100), [0, 2, 6, 8, 10]);
    assert_eq!(starts(100..100), [10]);
}

#[test]
fn a_range_looks_past_its_end_for_a_blocks_end() {
    let text = "* h\n#+begin_src\nx\ny\n#+end_src\n";
    let rope = Rope::from(text);
    let got: Vec<_> = lines(&rope, 0..5).map(|(_, e)| e).collect();
    assert_eq!(got[1], Element::BlockBegin);
}

#[test]
fn todo_and_tags_are_offsets_in_the_rope() {
    let text = "x\n** TODO a :t:\n";
    let rope = Rope::from(text);
    let (_, heading) = lines(&rope, 2..3).next().unwrap();
    assert_eq!(
        heading,
        Element::Heading {
            level: 2,
            todo: Some(5..9),
            tags: Some(12..15),
        }
    );
}

const OUTLINE_TEXT: &str = "\
:PROPERTIES:
:ID: x
:END:
* One
#+begin_src emacs-lisp :tangle no
(a)
#+end_src
** Two
#+BEGIN_SRC
#+END_SRC
#+begin_example
#+end_example
  #+begin_src\tjson
{}
  #+end_src";

#[test]
fn the_outline_has_headings_src_blocks_and_drawers() {
    let text = OUTLINE_TEXT;
    let rope = Rope::from(text);
    let outline = Outline::new(&rope);
    let at = |needle: &str| text.find(needle).unwrap();
    assert_eq!(
        outline.headings,
        [
            Headline {
                line: at("* One")..at("* One") + 5,
                level: 1,
                archived: false,
                separator: None,
                visibility: None,
            },
            Headline {
                line: at("** Two")..at("** Two") + 6,
                level: 2,
                archived: false,
                separator: None,
                visibility: None,
            },
        ]
    );
    assert_eq!(outline.drawers.len(), 1);
    assert_eq!(outline.drawers[0].range, 0..at(":END:") + 5);
    assert_eq!(outline.drawers[0].fold(), 12..at(":END:") + 5);
    let first = at("#+begin_src emacs");
    let second = at("#+BEGIN_SRC");
    let third = at("  #+begin_src");
    assert_eq!(
        outline.src_blocks,
        [
            SrcBlock {
                range: first..at("#+end_src\n**") + 9,
                body: at("(a)")..at("#+end_src\n**"),
                language: Some(first + 12..first + 22),
            },
            SrcBlock {
                range: second..at("#+END_SRC") + 9,
                body: at("#+END_SRC")..at("#+END_SRC"),
                language: None,
            },
            SrcBlock {
                range: third..text.len(),
                body: at("{}")..at("  #+end_src"),
                language: Some(at("json")..at("json") + 4),
            },
        ]
    );
    assert_eq!(
        &text[outline.src_blocks[0].language.clone().unwrap()],
        "emacs-lisp"
    );
}

#[test]
fn the_outline_knows_archived_headings_nested_blocks_and_startup_words() {
    let text = "\
#+STARTUP: overview hideblocks
#+startup:   nohidedrawers
* A :x:ARCHIVE:
* B :ARCHIVED:
* C :archive:
#+begin_quote
#+begin_src sh
* not closed
#+end_src
#+end_quote
#+begin_quote
#+begin_src sh
x
#+end_src
#+end_quote
";
    let outline = Outline::new(&Rope::from(text));
    // Only the tag `ARCHIVE` itself, in its case.
    assert_eq!(
        outline
            .headings
            .iter()
            .map(|heading| heading.archived)
            .collect::<Vec<_>>(),
        [true, false, false, false]
    );
    assert_eq!(
        outline
            .startup
            .iter()
            .map(|value| &text[value.clone()])
            .collect::<Vec<_>>(),
        [" overview hideblocks", "   nohidedrawers"]
    );
    // A blank line shows before a heading with two or more right before it.
    let blanks = Rope::from("* A\n\n  \n\t\n* B\n\n* C\n");
    let separators: Vec<_> = Outline::new(&blanks)
        .headings
        .iter()
        .map(|heading| heading.separator.clone())
        .collect();
    assert_eq!(separators, [None, Some(5..7), None]);
    // A block that a heading cuts is none; the outer of two nested ones comes first.
    let second = text.rfind("#+begin_quote").unwrap();
    let inner = text.rfind("#+begin_src").unwrap();
    assert_eq!(
        outline
            .blocks
            .iter()
            .map(|block| block.range.clone())
            .collect::<Vec<_>>(),
        [
            second..text.len() - 1,
            inner..text.rfind("#+end_src").unwrap() + 9,
        ]
    );
}

#[test]
fn the_outline_has_every_block_in_order() {
    let text = OUTLINE_TEXT;
    let outline = Outline::new(&Rope::from(text));
    let at = |needle: &str| text.find(needle).unwrap();
    // Every block, the example and the src blocks, in order.
    assert_eq!(
        outline
            .blocks
            .iter()
            .map(|block| block.range.clone())
            .collect::<Vec<_>>(),
        [
            at("#+begin_src emacs")..at("#+end_src\n**") + 9,
            at("#+BEGIN_SRC")..at("#+END_SRC") + 9,
            at("#+begin_example")..at("#+end_example") + 13,
            at("  #+begin_src")..text.len(),
        ]
    );
    assert_eq!(
        outline.blocks[2].fold(),
        at("#+begin_example") + 15..at("#+end_example") + 13
    );
}

#[test]
fn the_outline_reads_visibility_only_in_a_headings_own_property_drawer() {
    let text = ":PROPERTIES:\n:VISIBILITY: folded\n:END:\n\
                * A\n:properties:\n  :visibility:  children  \n:END:\n\
                * B\nSCHEDULED: <2026-12-06 Sun>\n:PROPERTIES:\n:VISIBILITY: content\n:END:\n\
                * C\nbody\n:PROPERTIES:\n:VISIBILITY: all\n:END:\n\
                * D\n:PROPERTIES:\n:VISIBILITY+: all\n:VISIBILITY:\n:END:\n\
                * E\n:LOG:\n:VISIBILITY: all\n:END:\n";
    let outline = Outline::new(&Rope::from(text));
    let values: Vec<Option<&str>> = outline
        .headings
        .iter()
        .map(|heading| heading.visibility.clone().map(|value| &text[value]))
        .collect();
    assert_eq!(
        values,
        [Some("children"), Some("content"), None, None, None]
    );
    assert_eq!(outline.top_visibility, Some(13));
    assert_eq!(
        Outline::new(&Rope::from(
            "intro\n:PROPERTIES:\n:VISIBILITY: folded\n:END:\n"
        ))
        .top_visibility,
        None
    );
}
