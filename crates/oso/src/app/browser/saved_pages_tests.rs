//! The pages kept over a quit (ADR 0253): which pages are kept, when a page counts as changed
//! or used, and which sides a saved page keeps.
//!
//! Must not depend on: CEF, a window or the person's state directory; pages made with no
//! browser.

use oso_core::editor::Editor;

use super::*;

fn space(n: u8) -> AreaSide {
    AreaSide::Space(SpaceId::from_random([n; 16]))
}

fn page(editor: &mut Editor, address: &str, owners: Vec<AreaSide>) -> Page {
    let buffer = editor.add_page_buffer("*web*");
    let mut page = Page::new(buffer, address.into(), "Title".into());
    page.owners = owners;
    page
}

#[test]
fn only_a_person_s_owned_web_pages_are_kept() {
    let mut editor = Editor::default();
    let mine = page(
        &mut editor,
        "https://a.example/cb?code=1",
        vec![AreaSide::Plain],
    );
    let mut agent = page(&mut editor, "https://b.example/", vec![AreaSide::Plain]);
    agent.agent = Some(crate::channel::Connection { run: 1, number: 1 });
    let mut file = page(&mut editor, "https://c.example/", vec![AreaSide::Plain]);
    file.file = Some("file:///tmp/a.html".into());
    let mut withheld = page(&mut editor, "https://d.example/", vec![AreaSide::Plain]);
    withheld.withheld = true;
    let unowned = page(&mut editor, "https://e.example/", Vec::new());
    let blank = page(&mut editor, "about:blank", vec![AreaSide::Plain]);
    let data = page(&mut editor, "data:text/html,hi", vec![AreaSide::Plain]);
    let mut lent = page(
        &mut editor,
        "https://f.example/",
        vec![space(1), AreaSide::Plain],
    );
    lent.loan = Some(super::super::agent::Loan {
        connection: crate::channel::Connection { run: 1, number: 2 },
        site: "f.example".into(),
        frames: Vec::new(),
    });
    let pages = [mine, agent, file, withheld, unowned, blank, data, lent];
    let used = HashMap::from([(pages[0].buffer, 5), (pages[7].buffer, 9)]);
    let kept = kept_pages(pages.iter(), &used);
    let addresses: Vec<&str> = kept.iter().map(|page| page.address.as_str()).collect();
    assert_eq!(
        addresses,
        ["https://f.example/", "https://a.example/cb"],
        "the newest first; a lent page is kept, its query with a credential's name is not"
    );
    assert_eq!(kept[0].owners, [space(1).key(), "plain"]);
    assert_eq!(kept[0].title, "Title");
}

#[test]
fn a_pass_sees_a_change_only_when_a_page_changed() {
    let mut editor = Editor::default();
    let mut saved = SavedPages::default();
    let mut pages = vec![
        page(&mut editor, "https://a.example/", vec![AreaSide::Plain]),
        page(&mut editor, "https://b.example/", vec![space(1)]),
    ];
    let (a, b) = (pages[0].buffer, pages[1].buffer);
    assert!(saved.restamp(&pages, 10), "new pages");
    assert_eq!(saved.used[&a], 10);
    assert!(!saved.restamp(&pages, 11), "nothing changed");
    // Another address or title.
    pages[0].aim("https://a.example/next".into());
    assert!(saved.restamp(&pages, 12));
    assert_eq!((saved.used[&a], saved.used[&b]), (12, 10));
    // An owner swapped in one go: one dropped, another added.
    pages[1].owners = vec![space(2)];
    assert!(saved.restamp(&pages, 13));
    assert_eq!(saved.used[&b], 10, "an owner's change is no use");
    // A page closed.
    pages[1].gone = true;
    assert!(saved.restamp(&pages, 14));
    assert!(!saved.used.contains_key(&b));
    assert!(!saved.restamp(&pages, 15));
}

#[test]
fn a_saved_page_keeps_its_used_time_until_it_is_used() {
    let mut editor = Editor::default();
    let mut saved = SavedPages::default();
    let pages = vec![page(
        &mut editor,
        "https://a.example/",
        vec![AreaSide::Plain],
    )];
    let buffer = pages[0].buffer;
    saved.used.insert(buffer, 3);
    saved.made.push(buffer);
    assert!(saved.restamp(&pages, 50));
    assert_eq!(saved.used[&buffer], 3, "as the file had it");
    assert_eq!(saved.made, [buffer]);
}

#[test]
fn a_saved_page_keeps_the_sides_still_open() {
    let (a, b) = (space(1), space(2));
    let keys = |sides: &[&AreaSide]| -> Vec<String> {
        sides.iter().map(|side| side.key().to_owned()).collect()
    };
    let open = |id: &SpaceId| AreaSide::Space(id.clone()) == space(1);
    assert_eq!(
        kept_owners(&keys(&[&b, &a, &AreaSide::Plain, &a]), open),
        [a.clone(), AreaSide::Plain],
        "a closed or unknown space goes, each side once"
    );
    assert_eq!(
        kept_owners(&keys(&[&AreaSide::NoSpace]), open),
        [AreaSide::NoSpace]
    );
    assert!(kept_owners(&keys(&[&b]), open).is_empty());
    assert!(kept_owners(&["nonsense".to_owned()], open).is_empty());
}

#[test]
fn the_calendar_s_page_is_never_kept() {
    let mut editor = Editor::default();
    let mut calendar = page(
        &mut editor,
        "https://calendar.example/",
        vec![AreaSide::Plain],
    );
    calendar.calendar = true;
    assert_eq!(saved_of(&calendar, 1), None);
    calendar.calendar = false;
    assert!(saved_of(&calendar, 1).is_some());
}
