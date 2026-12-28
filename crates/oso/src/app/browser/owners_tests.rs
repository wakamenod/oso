//! Whose each page is (ADR 0253): a new window's owners, and a space's close taking the pages
//! it alone had.
//!
//! Must not depend on: CEF or a window; pages made with no browser.

use oso_core::editor::Editor;

use super::super::pages::Page;
use super::{pages_by_side, popup_owners_of, without_side};
use crate::sessions::spaces::{AreaSide, SpaceId};

fn space(n: u8) -> AreaSide {
    AreaSide::Space(SpaceId::from_random([n; 16]))
}

fn page(editor: &mut Editor, owners: Vec<AreaSide>) -> Page {
    let buffer = editor.add_page_buffer("*web*");
    let mut page = Page::new(buffer, "https://example.com/".into(), String::new());
    page.owners = owners;
    page
}

#[test]
fn a_new_window_goes_with_its_opener_s_side() {
    let (a, b) = (space(1), space(2));
    let owners = |of: Vec<AreaSide>| popup_owners_of(&of, a.clone());
    assert_eq!(owners(vec![a.clone()]), vec![a.clone()]);
    assert_eq!(
        owners(vec![b.clone(), a.clone()]),
        vec![a.clone()],
        "the side in front owns the opener"
    );
    assert_eq!(owners(vec![b.clone()]), vec![b], "else the opener's first");
    assert_eq!(owners(Vec::new()), vec![a], "an agent's opener");
}

#[test]
fn a_space_s_close_closes_the_pages_it_alone_had() {
    let mut editor = Editor::default();
    let (a, b) = (space(1), space(2));
    let mut pages = vec![
        page(&mut editor, vec![a.clone()]),
        page(&mut editor, vec![a.clone(), b.clone()]),
        page(&mut editor, vec![AreaSide::Plain]),
        page(&mut editor, vec![b.clone()]),
    ];
    // An agent's page, though it names a side, is its connection's.
    let mut agent = page(&mut editor, vec![a.clone()]);
    agent.agent = Some(crate::channel::Connection { run: 1, number: 1 });
    pages.push(agent);
    let alone = without_side(&mut pages, &a);
    assert_eq!(alone, [pages[0].buffer]);
    assert_eq!(pages[1].owners, vec![b], "the other side keeps it");
    assert_eq!(pages[2].owners, [AreaSide::Plain], "spaces off's stays");
    assert!(without_side(&mut pages, &AreaSide::Space(SpaceId::from_random([9; 16]))).is_empty());
}

#[test]
fn each_page_is_told_once_by_the_first_side_that_has_it_and_an_agent_s_never() {
    let mut editor = Editor::default();
    let (front, other, closed) = (space(1), space(2), space(3));
    let mut pages = vec![
        page(&mut editor, vec![other.clone(), front.clone()]),
        page(&mut editor, vec![other.clone()]),
        page(&mut editor, vec![closed]),
        page(&mut editor, vec![front.clone()]),
        page(&mut editor, vec![front.clone()]),
    ];
    pages[3].agent = Some(crate::channel::Connection { run: 1, number: 1 });
    pages[4].calendar = true;
    let sides = [(front, None), (other, Some("atlas".to_owned()))];
    let told: Vec<_> = pages_by_side(&pages, &sides).collect();
    // None has a browser yet, as one saved before a quit.
    let (both, atlas) = (pages[0].buffer, pages[1].buffer);
    assert_eq!(told, [(both, None, false), (atlas, Some("atlas"), false)]);
}
