//! Org mode's tangle keys through the [`Dispatcher`] (ADR 0228, step 6): `C-c C-v t` and
//! `C-c C-v C-t` in an Org buffer, with `C-u`, and `RET` in `*Tangle*`.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, TangleRequest};
use oso_core::org::tangle::Scope;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

/// A dispatcher and an editor showing an Org buffer that visits a file.
fn org() -> (Dispatcher, Editor) {
    let mut buffer = Buffer::visiting(PathBuf::from("/tmp/oso-org-keys/init.org"));
    buffer.finish_empty();
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 40));
    (Dispatcher::new(), editor)
}

#[test]
fn the_babel_keys_tangle_an_org_buffer() {
    let (mut dispatcher, mut editor) = org();
    let buffer = editor.window().buffer();
    send(&mut dispatcher, &mut editor, "C-c C-v t");
    send(&mut dispatcher, &mut editor, "C-c C-v C-t");
    send(&mut dispatcher, &mut editor, "C-u C-c C-v t");
    send(&mut dispatcher, &mut editor, "C-u C-u C-c C-v t");
    let tangle = |scope| TangleRequest::Tangle { buffer, scope };
    assert_eq!(
        editor.take_tangle_requests(),
        [
            tangle(Scope::File),
            tangle(Scope::File),
            tangle(Scope::Block(0)),
            tangle(Scope::TargetOf(0)),
        ]
    );
}

#[test]
fn ret_in_the_report_visits_its_row() {
    let (mut dispatcher, mut editor) = org();
    let report = editor.add_internal_buffer("*Tangle*", Mode::Tangle);
    editor.set_internal_text(report, "Tangled from init.org\nwritten  1 block  /a/x\n");
    editor.show(report);
    send(&mut dispatcher, &mut editor, "C-n RET");
    assert_eq!(
        editor.take_tangle_requests(),
        [TangleRequest::Visit {
            buffer: report,
            line: 1
        }]
    );
}
