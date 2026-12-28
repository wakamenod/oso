//! Which keys oso takes from a web page that has the keyboard (ADR 0206, B3a): asked by the
//! window layer before the page's view sees a key, and answered at once, from what is open in
//! oso and what the page's view says of its focus. A key oso takes goes through its keymaps as
//! any key does; one it leaves goes to the page and never reaches oso, its lossage or a macro.
//!
//! Must not depend on: `app` or the browser; this decides, the host acts.
//!
//! - Anything of oso's that is open, link hints, a prompt, a search, a menu, a key sequence or
//!   a prefix argument, takes every key.
//! - oso keeps its own keys everywhere in a page ([`oso_keeps`]), fixed here, as a terminal's
//!   are (the author's choice, Q1).
//! - The keys of a browser's Edit menu, the Mac's with Command as Meta, are oso's in a field or
//!   not ([`edit_key`]): oso has no Edit menu, which Chromium on macOS runs them through, so the
//!   page buffer's keymap runs them in the page (ADR 0206, "Copy and paste on a page").
//! - `C-s` and `C-r`, which start a find in the page as isearch, are oso's in a field or not
//!   ([`find_key`]), as Chromium's own find is its Command-F (ADR 0206, "Find in a page").
//! - `C-+`, `C-=`, `C--` and `C-0`, which zoom the page, are oso's in a field or not
//!   ([`zoom_key`]), as a browser's Command-+, Command-- and Command-0 are (ADR 0313, "Zoom").
//! - Outside a field one types in, the keys a page buffer's keymap binds or starts are oso's
//!   too: the letters for link hints, history, reloading, copying the address and Brave (Q11),
//!   for reading an address (B4a), and Vimium's for scrolling, `g` being the prefix of `g g`.

use oso_core::buffer::PageKeys;
use oso_core::editor::Editor;
use oso_core::key::{Key, KeyPress, Modifiers};

use super::Dispatcher;

impl Dispatcher {
    /// Whether oso takes `key` from the selected page, whose focus is in a field one types in
    /// if `text_field`.
    pub(crate) fn page_takes(&self, editor: &Editor, key: KeyPress, text_field: bool) -> bool {
        self.oso_busy(editor)
            || self.keymaps.hinting
            || editor.prompt().is_some()
            || oso_keeps(key)
            || edit_key(key)
            || find_key(key)
            || zoom_key(key)
            || (!text_field && self.keymaps.page().lookup(&[key]).is_some())
    }

    /// Where the keys typed over the selected page go now, for its modeline (ADR 0313): to oso,
    /// while anything of oso's that takes every key is open or the page does not have the
    /// keyboard; else as the next key after `C-q` if `quoted`; else to the page's field if its
    /// focus is in one it says it takes text in, `text_field`; else to oso's page keys and the
    /// page.
    pub(crate) fn page_keys(
        &self,
        editor: &Editor,
        has_keyboard: bool,
        quoted: bool,
        text_field: bool,
    ) -> PageKeys {
        if !has_keyboard
            || self.oso_busy(editor)
            || self.keymaps.hinting
            || self.page_kept_from_keys(editor)
        {
            PageKeys::Oso
        } else if quoted {
            PageKeys::Quoted
        } else if text_field {
            PageKeys::Field
        } else {
            PageKeys::Page
        }
    }

    /// Link hints are up on the selected page, or not (B4b): while they are, their keymap reads
    /// every key, and the page does not have the keyboard.
    pub(crate) fn set_page_hints(&mut self, on: bool) {
        self.keymaps.hinting = on;
    }

    /// A page's find reads its string in `prompt`, or none does ("Find in a page"): its prompt
    /// gets the find's `C-s` and `C-r`.
    pub(crate) fn set_page_find(&mut self, prompt: Option<oso_core::minibuffer::PromptId>) {
        self.keymaps.finding = prompt;
    }

    /// The list of the open pages is narrowed by what is typed in `prompt`, or is not (ADR 0253, as
    /// amended on 2026-12-28): its prompt gets the list's keys.
    #[cfg_attr(
        not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")),
        expect(dead_code, reason = "only a build with the browser lists pages")
    )]
    pub(crate) fn set_page_narrowing(&mut self, prompt: Option<oso_core::minibuffer::PromptId>) {
        self.keymaps.narrowing = prompt;
    }

    /// A web page's question opened in `prompt`, or none is open (B4e): a keyboard macro's
    /// replay never answers it.
    pub(crate) fn set_page_question(&mut self, prompt: Option<oso_core::minibuffer::PromptId>) {
        self.macros.page_question = prompt;
    }

    /// A key the link hints' keymap does not bind: ends them, and the key does not run, as a
    /// mistyped label must not act (B4b).
    pub(super) fn hints_unbound(&mut self, editor: &mut Editor) -> oso_core::command::Effects {
        editor.request_browser(oso_core::editor::BrowserRequest::HintCancel);
        self.forget_keys(editor);
        oso_core::command::Effects {
            redraw: true,
            ..oso_core::command::Effects::default()
        }
    }

    /// Whether something of oso's that reads keys is open, so that a page shown in the selected
    /// window must not have the keyboard: link hints, a prompt, a search, a menu, a jump or a
    /// replace. A
    /// key sequence or a prefix argument is not: the page keeps its focus while one is typed.
    pub(crate) fn page_kept_from_keys(&self, editor: &Editor) -> bool {
        self.keymaps.hinting
            || editor.prompt().is_some()
            || self.menus.is_open()
            || editor.isearch().is_some()
            || editor.jump().is_some()
            || editor.replace().is_some()
    }
}

/// The keys oso keeps in a page, in a field or not: `C-x`, `M-x`, `C-c`, `C-g`, `C-u`, `C-h`,
/// `C-q`, which sends the next key to the page as it is, `C-S-h` and `C-S-l`, which move the
/// browser area's border (ADR 0234), the floating terminal's `` C-` ``,
/// `C-~` and ``C-M-` `` (ADR 0202), `M-=`, `M-+`, `M--` and `M-0`, which zoom oso's whole frame
/// where `C-=` and its kin zoom the page (ADR 0324), and any key with Super, which pages rarely read, so that the
/// person's Super and Hyper keys, the window keys among them, work over a page (ADR 0143).
pub(crate) fn oso_keeps(key: KeyPress) -> bool {
    let control = |c| {
        key == KeyPress {
            modifiers: Modifiers::CONTROL,
            key: Key::Char(c),
        }
    };
    let meta_x = key
        == KeyPress {
            modifiers: Modifiers::META,
            key: Key::Char('x'),
        };
    let float = control('`')
        || control('~')
        || (key.key == Key::Char('`') && key.modifiers == Modifiers::CONTROL | Modifiers::META);
    let kept = ['x', 'c', 'g', 'u', 'h', 'q', 'H', 'L']
        .into_iter()
        .any(control);
    let zoom = crate::terminal::route::zoom_key(key);
    kept || meta_x || float || zoom || key.modifiers.contains(Modifiers::SUPER)
}

/// The keys that start a page's find, as isearch's, which oso takes in a page, in a field or
/// not: `C-s` and `C-r` ("Find in a page").
pub(crate) fn find_key(key: KeyPress) -> bool {
    key.modifiers == Modifiers::CONTROL && matches!(key.key, Key::Char('s' | 'r'))
}

/// The keys that zoom a page, which oso takes in a page, in a field or not: `C-+` and `C-=` in,
/// `C--` out and `C-0` back to 100% (ADR 0313, "Zoom").
pub(crate) fn zoom_key(key: KeyPress) -> bool {
    key.modifiers == Modifiers::CONTROL && matches!(key.key, Key::Char('+' | '=' | '-' | '0'))
}

/// The keys of a browser's Edit menu, which oso takes in a page, in a field or not, for the
/// page buffer's keymap: `M-c` copy, `M-v` paste, `M-a` select all, `M-z` undo, `M-Z` redo,
/// and `C-w` cut, as `M-x`, Command-X, is oso's.
pub(crate) fn edit_key(key: KeyPress) -> bool {
    let Key::Char(c) = key.key else {
        return false;
    };
    (key.modifiers == Modifiers::META && matches!(c, 'c' | 'v' | 'a' | 'z' | 'Z'))
        || (key.modifiers == Modifiers::CONTROL && c == 'w')
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use oso_core::key::KeyPress;

    use super::{edit_key, oso_keeps};
    use crate::dispatch::Dispatcher;

    fn key(name: &str) -> KeyPress {
        name.parse().unwrap()
    }

    #[test]
    fn oso_keeps_its_prefixes_cancel_help_quote_and_super_and_leaves_the_rest() {
        for name in [
            "C-x", "M-x", "C-c", "C-g", "C-u", "C-h", "C-q", "C-`", "C-~", "C-M-`", "s-a",
            "C-M-s-A", "s-<up>", "C-S-h", "C-S-l", "M-=", "M-+", "M--", "M-0",
        ] {
            assert!(oso_keeps(key(name)), "{name}");
        }
        for name in [
            "a", "f", "F", "g", "&", "RET", "TAB", "DEL", "SPC", "C-a", "C-e", "C-k", "C-v", "M-v",
            "M-c", "C-M-x", "<up>", "<f5>", "ESC", "あ",
        ] {
            assert!(!oso_keeps(key(name)), "{name}");
        }
    }

    #[test]
    fn where_the_keys_go_is_oso_while_it_holds_them_then_c_q_a_field_or_the_page() {
        use oso_core::buffer::PageKeys;
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        assert_eq!(d.page_keys(&editor, true, false, false), PageKeys::Page);
        assert_eq!(d.page_keys(&editor, true, false, true), PageKeys::Field);
        assert_eq!(d.page_keys(&editor, true, true, true), PageKeys::Quoted);
        assert_eq!(d.page_keys(&editor, false, false, true), PageKeys::Oso);
        d.set_page_hints(true);
        assert_eq!(d.page_keys(&editor, true, false, true), PageKeys::Oso);
        d.set_page_hints(false);
        // A key sequence under way holds the keys too.
        let _ = d.handle_key(&mut editor, key("C-x"));
        assert_eq!(d.page_keys(&editor, true, false, true), PageKeys::Oso);
    }

    #[test]
    fn outside_a_field_the_page_s_letters_are_oso_s_and_in_one_only_oso_s_own() {
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for name in [
            "f", "F", "j", "k", "d", "u", "g", "G", "H", "L", "r", "&", "w", "o", "O", "t", "a",
            "?", "C-q", "C-x",
        ] {
            assert!(
                d.page_takes(&editor, key(name), false),
                "{name} outside a field"
            );
        }
        // `l` went back before Vimium's keys (ADR 0206); now it is the page's.
        // `C-i` too, which the page reads as Ctrl-I, not as `TAB` (ADR 0214).
        for name in ["b", "l", "h", "SPC", "RET", "C-a", "M-b", "<down>", "C-i"] {
            assert!(
                !d.page_takes(&editor, key(name), false),
                "{name} outside a field"
            );
        }
        // In a field, `?` is the field's, not the key card's (ADR 0313).
        for name in [
            "f", "g", "j", "G", "H", "r", "w", "a", "?", "M-b", "C-v", "C-i",
        ] {
            assert!(!d.page_takes(&editor, key(name), true), "{name} in a field");
        }
        for name in ["C-x", "M-x", "C-g", "C-q"] {
            assert!(d.page_takes(&editor, key(name), true), "{name} in a field");
        }
        // A key sequence of oso's takes the next key, and keeps the page's focus.
        let _ = d.handle_key(&mut editor, key("C-x"));
        assert!(d.page_takes(&editor, key("b"), true));
        assert!(!d.page_kept_from_keys(&editor));
        let _ = d.handle_key(&mut editor, key("C-g"));
        assert!(!d.page_takes(&editor, key("b"), true));
        // A prompt takes every key, and the keyboard.
        let _ = d.handle_key(&mut editor, key("M-x"));
        assert!(editor.prompt().is_some());
        assert!(d.page_takes(&editor, key("a"), true));
        assert!(d.page_kept_from_keys(&editor));
    }

    #[test]
    fn the_edit_menu_s_keys_are_oso_s_in_a_field_or_not_and_the_page_buffer_binds_each() {
        let d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, command) in [
            ("M-c", "browser-copy"),
            ("C-w", "browser-cut"),
            ("M-v", "browser-paste"),
            ("M-a", "browser-select-all"),
            ("M-z", "browser-undo"),
            ("M-Z", "browser-redo"),
        ] {
            assert!(edit_key(key(name)), "{name}");
            assert!(d.page_takes(&editor, key(name), true), "{name} in a field");
            assert!(
                d.page_takes(&editor, key(name), false),
                "{name} outside one"
            );
            let bound = match d.keymaps.page().lookup(&[key(name)]) {
                Some(oso_core::keymap::Binding::Command(id)) => d.registry.get(id).map(|c| c.name),
                _ => None,
            };
            assert_eq!(bound, Some(command), "{name}");
        }
        // M-x stays oso's own; the others are the page's.
        assert!(!edit_key(key("M-x")) && oso_keeps(key("M-x")));
        for name in ["c", "v", "C-c", "C-v", "M-C-c", "s-c", "M-w", "C-y", "M-b"] {
            assert!(!edit_key(key(name)), "{name}");
        }
    }

    #[test]
    fn the_browser_area_s_border_keys_are_oso_s_in_a_field_or_not() {
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, command) in [
            ("C-S-h", "browser-area-wider"),
            ("C-S-l", "browser-area-narrower"),
        ] {
            assert!(d.page_takes(&editor, key(name), true), "{name} in a field");
            let bound = match d.keymaps.page().lookup(&[key(name)]) {
                Some(oso_core::keymap::Binding::Command(id)) => d.registry.get(id).map(|c| c.name),
                _ => None,
            };
            assert_eq!(bound, Some(command), "{name}");
        }
        // A page in the tree is not in the area.
        let _ = d.handle_key(&mut editor, key("C-S-h"));
        let said = crate::commands::kept_messages(&editor);
        assert_eq!(
            said.last().map(String::as_str),
            Some("Not in the browser area")
        );
    }

    #[test]
    fn the_page_s_keys_are_vimium_s() {
        let d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let bound = |d: &Dispatcher, keys: &str| {
            let keys: Vec<KeyPress> = keys.split(' ').map(key).collect();
            match d.keymaps.page().lookup(&keys) {
                Some(oso_core::keymap::Binding::Command(id)) => d.registry.get(id).map(|c| c.name),
                _ => None,
            }
        };
        for (keys, command) in [
            ("j", "browser-scroll-down"),
            ("k", "browser-scroll-up"),
            ("d", "browser-scroll-half-down"),
            ("u", "browser-scroll-half-up"),
            ("g g", "browser-scroll-top"),
            ("G", "browser-scroll-bottom"),
            ("H", "browser-back"),
            ("L", "browser-forward"),
            ("r", "browser-reload"),
        ] {
            assert_eq!(bound(&d, keys), Some(command), "{keys}");
            assert_eq!(d.where_is(&editor, command), keys, "{command}");
        }
        // The old keys of history and reloading are gone, and `g` alone is a prefix.
        for keys in ["l", "g", "R"] {
            assert_eq!(bound(&d, keys), None, "{keys}");
        }
    }

    #[test]
    fn the_scroll_keys_ask_the_host_and_g_waits_for_a_second_key() {
        use oso_core::editor::{BrowserRequest, PageScroll};
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (keys, by) in [
            ("j", PageScroll::Down),
            ("k", PageScroll::Up),
            ("d", PageScroll::HalfDown),
            ("u", PageScroll::HalfUp),
            ("G", PageScroll::Bottom),
        ] {
            let _ = d.handle_key(&mut editor, key(keys));
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Scroll { page, by }],
                "{keys}"
            );
        }
        // `g` waits for the next key, which oso takes in a field or not, and the page keeps
        // its focus meanwhile.
        let _ = d.handle_key(&mut editor, key("g"));
        assert!(editor.take_browser_requests().is_empty());
        assert!(d.page_takes(&editor, key("x"), true));
        assert!(!d.page_kept_from_keys(&editor));
        let _ = d.handle_key(&mut editor, key("g"));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::Scroll {
                page,
                by: PageScroll::Top
            }]
        );
        // `g` and another key runs nothing, sends nothing to the page, and ends the prefix.
        for second in ["x", "j", "G", "ESC"] {
            let _ = d.handle_key(&mut editor, key("g"));
            let _ = d.handle_key(&mut editor, key(second));
            assert!(editor.take_browser_requests().is_empty(), "g {second}");
            assert!(!d.page_takes(&editor, key("x"), false), "after g {second}");
        }
        // C-g cancels it.
        let _ = d.handle_key(&mut editor, key("g"));
        let _ = d.handle_key(&mut editor, key("C-g"));
        assert!(editor.take_browser_requests().is_empty());
        assert!(!d.page_takes(&editor, key("x"), false));
    }

    #[test]
    fn link_hints_read_every_key_until_they_end() {
        use oso_core::editor::BrowserRequest;
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        d.set_page_hints(true);
        assert!(d.page_kept_from_keys(&editor));
        assert!(d.page_takes(&editor, key("a"), true));
        for (name, asked) in [
            ("s", BrowserRequest::HintKey('s')),
            ("D", BrowserRequest::HintKey('D')),
            ("DEL", BrowserRequest::HintBack),
            ("C-g", BrowserRequest::HintCancel),
            // A key the hints do not take ends them, and runs nothing else.
            ("C-f", BrowserRequest::HintCancel),
        ] {
            let _ = d.handle_key(&mut editor, key(name));
            assert_eq!(editor.take_browser_requests(), [asked], "{name}");
        }
        d.set_page_hints(false);
        assert!(!d.page_kept_from_keys(&editor));
        assert!(!d.page_takes(&editor, key("b"), false));
    }

    #[test]
    fn the_zoom_keys_are_oso_s_in_a_field_or_not_and_ask_to_zoom() {
        use oso_core::editor::{BrowserRequest, PageZoom};
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, by) in [
            ("C-+", PageZoom::In),
            ("C-=", PageZoom::In),
            ("C--", PageZoom::Out),
            ("C-0", PageZoom::Reset),
        ] {
            assert!(super::zoom_key(key(name)), "{name}");
            assert!(d.page_takes(&editor, key(name), true), "{name} in a field");
            let _ = d.handle_key(&mut editor, key(name));
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Zoom { page, by }],
                "{name}"
            );
        }
        for name in ["+", "=", "-", "0", "M--", "M-0", "C-M-0", "C-1"] {
            assert!(!super::zoom_key(key(name)), "{name}");
        }
    }

    #[test]
    fn a_find_starts_with_slash_outside_a_field_and_c_s_or_c_r_anywhere() {
        use crate::commands::browser::find::{FIND_ANSWER, FIND_HISTORY};
        use oso_core::editor::BrowserRequest;
        use oso_core::minibuffer::Kind;
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        assert!(d.page_takes(&editor, key("/"), false));
        assert!(!d.page_takes(&editor, key("/"), true));
        for name in ["C-s", "C-r"] {
            assert!(super::find_key(key(name)), "{name}");
            assert!(d.page_takes(&editor, key(name), true), "{name} in a field");
        }
        for name in ["s", "C-M-s", "M-s", "C-S"] {
            assert!(!super::find_key(key(name)), "{name}");
        }
        for (name, backward) in [("/", false), ("C-s", false), ("C-r", true)] {
            let _ = d.handle_key(&mut editor, key(name));
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Find { page, backward }],
                "{name}"
            );
        }
        // The host opens the prompt: C-s and C-r there step, and RET ends the find.
        let kind = Kind::Text {
            history: Some(FIND_HISTORY),
        };
        let prompt = d.read_for_host(&mut editor, FIND_ANSWER, |editor| {
            editor.open_prompt("Find in page: ", kind)
        });
        d.set_page_find(prompt);
        assert!(d.page_kept_from_keys(&editor));
        // C-o, which would break the prompt's line, is undefined there, as in any prompt.
        for name in ["a", "b", "C-o"] {
            let _ = d.handle_key(&mut editor, key(name));
        }
        assert!(editor.take_browser_requests().is_empty());
        let typed = (editor.prompt().map(|p| p.buffer()))
            .and_then(|buffer| editor.buffer(buffer))
            .map(|buffer| buffer.text().to_string());
        assert_eq!(typed.as_deref(), Some("ab"));
        for (name, backward) in [("C-s", false), ("C-r", true)] {
            let _ = d.handle_key(&mut editor, key(name));
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::FindStep { backward }],
                "{name}"
            );
        }
        let _ = d.handle_key(&mut editor, key("RET"));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::FindDone("ab".to_owned())]
        );
        assert!(editor.prompt().is_none());
    }

    /// The prompt that narrows `*Pages*` has the list's keys over a prompt's: those act in the
    /// list and leave what is typed, and `C-g` closes the prompt alone (ADR 0253, as amended on
    /// 2026-12-28).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn the_prompt_that_narrows_the_list_of_pages_has_the_list_s_keys() {
        use oso_core::buffer::Mode;
        use oso_core::editor::{BrowserRequest, PageListAct};
        use oso_core::frame::{FloatPlace, FrameSize};
        use oso_core::minibuffer::Kind;
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 120,
        });
        let list = editor.add_internal_buffer("*Pages*", Mode::PageList);
        editor.set_internal_text(list, "one\ntwo\nthree");
        (editor.open_buffer_float(list, FloatPlace::CompletionPlace { rows: 20 })).unwrap();
        for (name, act) in [
            ("/", PageListAct::Narrow),
            ("C-v", PageListAct::NextScreen),
            ("SPC", PageListAct::NextScreen),
            ("M-v", PageListAct::PreviousScreen),
            ("DEL", PageListAct::PreviousScreen),
        ] {
            let _ = d.handle_key(&mut editor, key(name));
            let asked = editor.take_browser_requests();
            assert_eq!(asked, [BrowserRequest::PageList(act)], "{name}");
        }
        let prompt = (editor.open_prompt("/ ", Kind::Text { history: None })).unwrap();
        editor.set_prompt_in_float(prompt);
        d.set_page_narrowing(Some(prompt));
        for name in ["k", "n", "SPC", "/", "x", "DEL"] {
            let _ = d.handle_key(&mut editor, key(name));
        }
        assert!(editor.take_browser_requests().is_empty());
        for (name, act) in [
            ("RET", PageListAct::Visit),
            ("C-j", PageListAct::Visit),
            ("C-k", PageListAct::Close),
            ("C-n", PageListAct::Next),
            ("C-p", PageListAct::Previous),
            ("C-v", PageListAct::NextScreen),
            ("M-v", PageListAct::PreviousScreen),
        ] {
            let _ = d.handle_key(&mut editor, key(name));
            let asked = editor.take_browser_requests();
            assert_eq!(asked, [BrowserRequest::PageList(act)], "{name}");
        }
        let typed = (editor.prompt().map(|p| p.buffer()))
            .and_then(|buffer| editor.buffer(buffer))
            .map(|buffer| buffer.text().to_string());
        assert_eq!(typed.as_deref(), Some("kn /"));
        let _ = d.handle_key(&mut editor, key("C-g"));
        assert!(editor.prompt().is_none());
        assert_eq!(editor.buffer_float(), Some(list));
    }
}
