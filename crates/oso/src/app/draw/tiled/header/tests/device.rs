//! A header's colours while what is typed goes to a device (ADR 0357, step 4).
//!
//! Must not depend on: the renderer; the faces are read.

use oso_core::editor::{DeviceLent, Editor};
use oso_core::frame::FrameSize;
use oso_core::minibuffer::cells_of;
use oso_render::Face;

use super::super::pill::cut_name;
use super::{faces, header, status_of};

/// While what is typed goes to a device, its pill and its note are orange; not in a window that is
/// not selected (ADR 0357, step 4).
#[test]
fn a_device_that_has_the_keys_has_an_orange_pill_and_note() {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 80,
    });
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.show(id);
    for (note, pill, says) in [
        ("live \u{b7} keys: oso", Face::Modeline, Face::Prompt),
        (
            oso_core::editor::DEVICE_KEYS,
            Face::HeaderDevice,
            Face::Escape,
        ),
    ] {
        editor.set_mode_note(id, note.to_owned());
        let mut status = status_of(&editor);
        let laid = header(&status, 80);
        assert_eq!(laid.pill_face, pill, "{note}");
        assert!(faces(&laid).contains(&(note, says)), "{:?}", faces(&laid));
        status.selected = false;
        assert_ne!(header(&status, 80).pill_face, Face::HeaderDevice);
    }
}

/// However narrow its window is, the header of a device lent to an agent says so (ADR 0357, step 7).
#[test]
fn a_lent_device_says_so_in_a_header_of_any_width() {
    let mut editor = Editor::default();
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17 Pro Max · iOS 26.5");
    editor.show(id);
    editor.set_mode_note(id, "live \u{b7} keys: oso".to_owned());
    for columns in 20..=80 {
        editor.set_frame_size(FrameSize { rows: 10, columns });
        for (lent, says) in [
            (Some(DeviceLent::Look), "lent"),
            (Some(DeviceLent::Act), "lent to act"),
            (None, ""),
        ] {
            editor.set_device_lent(id, lent);
            let status = status_of(&editor);
            let laid = header(&status, columns);
            let said: String = faces(&laid).iter().map(|(text, _)| *text).collect();
            assert!(said.contains(says), "{columns}: {said}");
            assert_eq!(said.contains("lent"), lent.is_some(), "{columns}: {said}");
        }
    }
}

/// With an agent's mark and the larger font there is room for a few cells alone: that it is lent is in them. The
/// status cuts the name first, by the window's width, and the header what is left of it.
#[test]
fn both_cuts_of_a_lent_devices_name_keep_that_it_is_lent_down_to_four_cells() {
    let mut editor = Editor::default();
    let id = editor.add_device("*device: a*", "iPhone 17 Pro Max \u{b7} iOS 26.5");
    editor.show(id);
    for lent in [DeviceLent::Look, DeviceLent::Act] {
        editor.set_device_lent(id, Some(lent));
        for columns in 20..=80 {
            editor.set_frame_size(FrameSize { rows: 10, columns });
            let status = status_of(&editor);
            let name = status.name_parts().1;
            for held in 4..=cells_of(name) {
                let (head, end) = cut_name(name, status.lent, held);
                let says = head.trim_start_matches("device  ");
                assert!(
                    says.starts_with("lent"),
                    "{columns}, {held}: {head}…{end:?}"
                );
                let takes = cells_of(head) + end.map_or(0, |end| 1 + cells_of(end));
                assert!(takes <= held, "{columns}, {held}: {head}…{end:?}");
            }
        }
    }
}

/// What it is lent for goes before that it is lent; also where the status cut the name before.
#[test]
fn a_header_with_less_room_drops_what_a_device_is_lent_for() {
    let lent = "lent to act  ";
    for name in ["device  lent to act  iPhone 17", "lent to act"] {
        for (held, says) in [(10, "lent"), (6, "lent"), (4, "lent")] {
            assert_eq!(cut_name(name, lent, held), (says, None), "{name}");
        }
    }
}
