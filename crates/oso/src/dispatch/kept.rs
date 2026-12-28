//! The keys oso keeps wherever another program reads the keyboard through it: on a web page (ADR
//! 0206) and on a device that has the person's keys (ADR 0357, step 4). One list, so that there is
//! one to learn.
//!
//! Must not depend on: `app` or an editor; it is told a key.

use oso_core::key::{Key, KeyPress, Modifiers};

/// The keys oso keeps: `C-x`, `M-x`, `C-c`, `C-g`, `C-u`, `C-h`,
/// `C-q`, which sends the next key on as it is, `C-S-h` and `C-S-l`, which move the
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
