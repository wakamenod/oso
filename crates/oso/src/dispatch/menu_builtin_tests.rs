//! Scenario tests of the built-in menus through the [`Dispatcher`](super::Dispatcher) (ADR 0117,
//! step 3): `C-c t` opens the toggles, whose heads show their state and close it, the windows'
//! resize heads stay and move by 3, and a removed menu's key is undefined.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::keymap::Keymap;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::menu_tests::echo;
use super::motion_tests::{at, send};

/// The check of the open menu's head labelled `label`.
fn check(d: &Dispatcher, editor: &Editor, label: &str) -> Option<bool> {
    let menu = d.menu()?;
    let head = menu
        .open()
        .definition()
        .heads()
        .iter()
        .position(|head| head.label == label)?;
    let mut checks = Vec::new();
    menu.checks_into(editor, &mut checks);
    checks[head]
}

#[test]
fn c_c_t_opens_the_toggles_whose_heads_show_their_state_and_close_it() {
    let (mut d, mut editor) = at("abc", &[0]);
    assert!(send(&mut d, &mut editor, "C-c t").redraw);
    assert_eq!(d.menu_name(), Some("toggles"));
    assert_eq!(check(&d, &editor, "whitespace"), Some(true));
    assert_eq!(check(&d, &editor, "line numbers"), Some(false));
    assert_eq!(check(&d, &editor, "truncate lines"), Some(true));
    assert_eq!(check(&d, &editor, "whitespace cleanup"), None);
    // The browser area is each space's (ADR 0253): no head of the toggles.
    assert_eq!(check(&d, &editor, "browser area"), None);
    send(&mut d, &mut editor, "w");
    assert_eq!(d.menu_name(), None, "a toggle closes the menu");
    assert!(!editor.visual_aids().whitespace);
    send(&mut d, &mut editor, "C-c t");
    assert_eq!(check(&d, &editor, "whitespace"), Some(false));
    send(&mut d, &mut editor, "n");
    assert!(editor.visual_aids().line_numbers);
    send(&mut d, &mut editor, "C-c t S");
    assert!(!editor.font_lock());
}

#[test]
fn the_windows_resize_heads_stay_and_move_by_three() {
    let (mut d, mut editor) = at("abc", &[0]);
    editor.set_view_size(ViewSize::new(20, 80));
    let full = editor.window().size().columns;
    send(&mut d, &mut editor, "C-x 3");
    let before = editor.window().size().columns;
    let _ = d.open_menu_named(&mut editor, "windows");
    send(&mut d, &mut editor, "<left>");
    assert_eq!(editor.window().size().columns, before - 3);
    assert_eq!(d.menu_name(), Some("windows"));
    send(&mut d, &mut editor, "<right> <right>");
    assert_eq!(editor.window().size().columns, before + 3);
    // An exit head closes it.
    send(&mut d, &mut editor, "O");
    assert_eq!(d.menu_name(), None);
    assert_eq!(editor.window().size().columns, full);
}

#[test]
fn a_removed_menus_default_key_is_undefined() {
    let (mut d, mut editor) = at("abc", &[0]);
    let mut menus = d.menus_in_force().clone();
    menus.remove(menus.lookup("toggles").unwrap());
    d.set_menus(Some(menus));
    // As the configuration unbinds it.
    let mut user = Keymap::new();
    user.unbind(&"C-c t".parse::<KeySequence>().unwrap().0)
        .unwrap();
    d.set_user_keymap(user);
    send(&mut d, &mut editor, "C-c t");
    assert_eq!(d.menu_name(), None);
    assert_eq!(echo(&editor), "C-c t is undefined");
    // Shift does not find the removed menu's key, and the rest of `C-c` is the defaults'.
    send(&mut d, &mut editor, "C-c T");
    assert_eq!(d.menu_name(), None);
    assert_eq!(echo(&editor), "C-c T is undefined");
    send(&mut d, &mut editor, "C-c C-<");
    assert_ne!(echo(&editor), "C-c C-< is undefined");
}

#[test]
fn a_jump_from_the_jumps_menu_closes_it_and_takes_the_jumps_action_keys() {
    let (mut d, mut editor) = at("one\ntwo\nthree\n", &[0]);
    let _ = d.open_menu_named(&mut editor, "jumps");
    send(&mut d, &mut editor, "l");
    assert_eq!(d.menu_name(), None);
    // `K`, an action's key at the labels, is the jump's now, not a foreign key of the menu.
    send(&mut d, &mut editor, "K");
    assert!(echo(&editor).ends_with("[kill line]"), "{}", echo(&editor));
    send(&mut d, &mut editor, "C-g");
}

/// `C-c w` opens the web menu, whose `t` lists the side's pages, with `C-u` before the menu or
/// before its head every page; on a page, `C-c t` lists them in place of the toggles, `D`
/// bookmarks it, and `C-c w b` lists the bookmarks (ADR 0253).
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
#[test]
fn c_c_w_opens_the_web_menu_and_c_u_reaches_its_list() {
    use oso_core::editor::BrowserRequest;

    let (mut d, mut editor) = at("abc", &[0]);
    send(&mut d, &mut editor, "C-c w");
    assert_eq!(d.menu_name(), Some("web"));
    send(&mut d, &mut editor, "t");
    assert_eq!(d.menu_name(), None);
    for keys in ["C-u C-c w t", "C-c w C-u t"] {
        send(&mut d, &mut editor, keys);
        assert_eq!(d.menu_name(), None, "{keys}");
    }
    assert_eq!(
        editor.take_browser_requests(),
        [
            BrowserRequest::ListPages { all: false },
            BrowserRequest::ListPages { all: true },
            BrowserRequest::ListPages { all: true },
        ]
    );
    let page = editor.add_page_buffer("*web: a*");
    editor.show(page);
    send(&mut d, &mut editor, "C-c t");
    assert_eq!(d.menu_name(), None, "no toggles on a page");
    assert_eq!(
        editor.take_browser_requests(),
        [BrowserRequest::ListPages { all: false }]
    );
    // `D` on a page bookmarks it, and `C-c w b` lists the bookmarks.
    send(&mut d, &mut editor, "D");
    send(&mut d, &mut editor, "C-c w b");
    assert_eq!(d.menu_name(), None);
    assert_eq!(
        editor.take_browser_requests(),
        [
            BrowserRequest::Bookmark(page),
            BrowserRequest::ListBookmarks
        ]
    );
}
