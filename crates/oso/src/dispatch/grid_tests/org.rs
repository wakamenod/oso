//! Text-grid snapshots of an Org file highlighted by Org's engine (ADR 0228, step 3): its rows
//! as typed, markers and all, as highlighting changes no layout; then each line's classes, a
//! letter a byte, from a document made as the worker makes one, a src block's body in its
//! language's (step 4).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::time::Duration;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use oso_core::window::ViewSize;
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::{as_the_app, assert_frames, text_grid};

/// A synthetic Org file with each class Org's engine gives.
const NOTES: &str = "#+title: Notes\n\
* Inbox :work:\n\
:PROPERTIES:\n\
:ID: 42\n\
:END:\n\
** TODO Read *this* /now/\n\
Plain =verb= ~code~ _u_ +s+ text.\n\
See [[https://example.com][site]] <2026-12-05 Sat>.\n\
- [ ] item\n\
| a | b |\n\
#+begin_src sh\n\
echo *not*\n\
#+end_src\n\
# note\n\
*** DONE Old\n";

/// The letter for each class in a line of classes; a blank for none.
fn letter(highlight: Option<Highlight>) -> char {
    match highlight {
        None => ' ',
        Some(Highlight::OrgHeading(level)) => char::from(b'0' + level),
        Some(Highlight::OrgMeta) => '.',
        Some(Highlight::OrgTitle) => 'T',
        Some(Highlight::OrgProperty) => 'p',
        Some(Highlight::Verbatim) => 'v',
        Some(Highlight::Code) => 'c',
        Some(Highlight::Strong) => 'B',
        Some(Highlight::Emphasis) => 'I',
        Some(Highlight::PlainEmphasis) => 'i',
        Some(Highlight::Underline) => 'U',
        Some(Highlight::Strike) => 'S',
        Some(Highlight::Bullet) => '-',
        Some(Highlight::Table) => '|',
        Some(Highlight::Todo) => 'O',
        Some(Highlight::Done) => 'D',
        Some(Highlight::Tag) => ':',
        Some(Highlight::Date) => 'd',
        Some(Highlight::Checkbox) => 'x',
        Some(Highlight::Link) => 'L',
        Some(Highlight::Comment) => '#',
        Some(Highlight::Function) => 'f',
        Some(_) => '?',
    }
}

/// The highlights Org's engine gives `text`, highlighted to the end.
fn highlighted(text: &str) -> oso_core::syntax::Highlights {
    let mut document = Document::new(Language::Org, Rope::from(text));
    let done = document.highlight(&mut Queries::new(), &[], Duration::from_secs(30), || None);
    assert_eq!(done, Highlighted::Done);
    document.highlights().clone()
}

#[test]
fn an_org_files_rows_are_as_typed_and_its_classes_as_org_reads_them() {
    let mut editor = Editor::with_buffer(Buffer::from_bytes("notes.org", NOTES.as_bytes()));
    as_the_app(&mut editor);
    editor.set_view_size(ViewSize::new(17, 40));
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    assert!(buffer.set_mode(Mode::Org));
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, highlighted(NOTES)));
    let highlights = editor.buffer(id).unwrap().highlights().unwrap();
    let mut classes = String::from("classes:\n");
    let mut at = 0;
    for line in NOTES.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let marks: String = (at..at + text.len())
            .map(|byte| letter(highlights.at(byte)))
            .collect();
        classes += &format!("{text}\n{}\n", marks.trim_end());
        at += line.len();
    }
    assert_frames(
        "org_highlighted",
        NOTES.as_bytes(),
        &[text_grid(&editor), classes],
    );
}
