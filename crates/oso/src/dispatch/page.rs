//! Which keys oso takes from a web page that has the keyboard (ADR 0206, B3a): asked by the
//! window layer before the page's view sees a key, and answered at once, from what is open in
//! oso and what the page's view says of its focus. A key oso takes goes through its keymaps as
//! any key does; one it leaves goes to the page and never reaches oso, its lossage or a macro.
//!
//! Must not depend on: `app` or the browser; this decides, the host acts.
//!
//! - Anything of oso's that is open, a prompt, a search, a menu, a key sequence or a prefix
//!   argument, takes every key.
//! - oso keeps its own keys everywhere in a page ([`oso_keeps`]), fixed here, as a terminal's
//!   are (the author's choice, Q1).
//! - Outside a field one types in, the keys a page buffer's keymap binds are oso's too: the
//!   letters for link hints, history, reloading, copying the address and Brave (Q11), and for
//!   reading an address (B4a).

use oso_core::editor::Editor;
use oso_core::key::{Key, KeyPress, Modifiers};

use super::Dispatcher;

impl Dispatcher {
    /// Whether oso takes `key` from the selected page, whose focus is in a field one types in
    /// if `text_field`.
    pub(crate) fn page_takes(&self, editor: &Editor, key: KeyPress, text_field: bool) -> bool {
        self.oso_busy(editor)
            || editor.prompt().is_some()
            || oso_keeps(key)
            || (!text_field && self.keymaps.page().lookup(&[key]).is_some())
    }

    /// Whether something of oso's that reads keys is open, so that a page shown in the selected
    /// window must not have the keyboard: a prompt, a search, a menu, a jump or a replace. A
    /// key sequence or a prefix argument is not: the page keeps its focus while one is typed.
    pub(crate) fn page_kept_from_keys(&self, editor: &Editor) -> bool {
        editor.prompt().is_some()
            || self.menus.is_open()
            || editor.isearch().is_some()
            || editor.jump().is_some()
            || editor.replace().is_some()
    }
}

/// The keys oso keeps in a page, in a field or not: `C-x`, `M-x`, `C-c`, `C-g`, `C-u`, `C-h`,
/// `C-q`, which sends the next key to the page as it is, the floating terminal's `` C-` ``,
/// `C-~` and ``C-M-` `` (ADR 0202), and any key with Super, which pages rarely read, so that the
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
    let kept = ['x', 'c', 'g', 'u', 'h', 'q'].into_iter().any(control);
    kept || meta_x || float || key.modifiers.contains(Modifiers::SUPER)
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use oso_core::key::KeyPress;

    use super::oso_keeps;
    use crate::dispatch::Dispatcher;

    fn key(name: &str) -> KeyPress {
        name.parse().unwrap()
    }

    #[test]
    fn oso_keeps_its_prefixes_cancel_help_quote_and_super_and_leaves_the_rest() {
        for name in [
            "C-x", "M-x", "C-c", "C-g", "C-u", "C-h", "C-q", "C-`", "C-~", "C-M-`", "s-a",
            "C-M-s-A", "s-<up>",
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
    fn outside_a_field_the_page_s_letters_are_oso_s_and_in_one_only_oso_s_own() {
        let mut d = Dispatcher::new();
        let mut editor = Editor::default();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for name in ["f", "F", "l", "r", "g", "&", "w", "o", "O", "C-q", "C-x"] {
            assert!(
                d.page_takes(&editor, key(name), false),
                "{name} outside a field"
            );
        }
        for name in ["a", "j", "SPC", "RET", "C-a", "M-v", "<down>"] {
            assert!(
                !d.page_takes(&editor, key(name), false),
                "{name} outside a field"
            );
        }
        for name in ["f", "g", "w", "a", "M-v"] {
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
}
