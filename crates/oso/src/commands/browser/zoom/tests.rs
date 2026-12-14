//! The zoom commands: what each asks the host, and that each needs a person (ADR 0313, "Zoom").
//!
//! Must not depend on: the host; the commands ask through the editor.

use oso_core::command::Args;
use oso_core::editor::{BrowserRequest, PageZoom};

use crate::commands::tests::{editor, run};

#[test]
fn the_zoom_commands_ask_the_host_for_the_selected_page_only() {
    let mut editor = editor("text");
    let names = ["browser-zoom-in", "browser-zoom-out", "browser-zoom-reset"];
    for name in names {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert!(result.is_err(), "{name} outside a page");
    }
    assert!(editor.take_browser_requests().is_empty());
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    for (name, by) in names
        .into_iter()
        .zip([PageZoom::In, PageZoom::Out, PageZoom::Reset])
    {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(result, Ok(()), "{name}");
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::Zoom { page, by }],
            "{name}"
        );
    }
}

#[test]
fn the_zoom_commands_need_a_person() {
    for command in super::COMMANDS {
        assert_eq!(
            command.reach,
            oso_core::command::Reach::Person,
            "{}",
            command.name
        );
    }
}
