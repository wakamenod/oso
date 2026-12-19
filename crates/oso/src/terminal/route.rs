//! Which keys in a terminal are oso's and which go to its program (ADR 0120, Q12): semi-char
//! mode keeps `C-x`, `M-x`, the `C-c` prefix, `C-q`, `C-y`, `` C-` ``, `C-~`, ``C-M-` `` and every
//! Super key (ADR 0143, ADR 0202); char mode, as ghostel's, keeps only `M-RET`, which leaves it,
//! and `` C-` ``, so that the floating terminal always hides (ADR 0203). While the
//! floating terminal shows, `C-M-p` in it is oso's in either mode, which moves it (ADR 0202).
//! Anything of oso's that is open, a prompt or a key sequence, takes every key.
//! In a session's terminal, semi-char mode also keeps `C-z` from the program, which would
//! suspend it with nothing to resume it (ADR 0132, Q7).
//!
//! Must not depend on: `app`, `dispatch` or the terminal's thread; this is a pure decision.

use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};

/// How a terminal reads keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Input {
    /// Every key goes to the program but oso's few (the default).
    #[default]
    SemiChar,
    /// Every key goes to the program but `M-RET`.
    Char,
}

/// What waits to go to a terminal's program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToProgram {
    Keys(Vec<KeyPress>),
    /// Text an input method committed, or a key that types several characters.
    Text(String),
    Paste(String),
    /// The person said yes to pasting lines without bracketed paste.
    PasteLines,
}

/// What becomes of one key pressed in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// oso's: the dispatcher resolves it, through the terminal's keymap.
    Oso,
    /// Sent to the program, in this order.
    Send(Vec<KeyPress>),
    /// Char mode's `M-RET`: back to semi-char mode.
    LeaveCharMode,
    /// `C-z` in a session's terminal, kept from its program (ADR 0132, Q7): Claude Code would
    /// suspend itself, and as its process group has no shell, nothing would resume it.
    SuspendKept,
}

/// What the route of a key depends on besides the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub input: Input,
    /// Something of oso's is open: a prompt, isearch, a menu, a jump, a key sequence or a
    /// prefix argument in progress. It takes every key, `C-g` among them.
    pub oso_busy: bool,
    /// `C-q` came: the next key goes to the program as it is.
    pub quoted: bool,
    /// The terminal hosts an agent session (ADR 0132).
    pub session: bool,
    /// The terminal shows in the floating terminal, which is selected (ADR 0202).
    pub float: bool,
}

/// `C-c`.
pub(crate) const C_C: KeyPress = KeyPress {
    modifiers: Modifiers::CONTROL,
    key: Key::Char('c'),
};

/// `M-d`, which after `C-c` switches semi-char mode to char mode, as ghostel's `C-c M-d`
/// (ADR 0203).
pub(crate) const M_D: KeyPress = KeyPress {
    modifiers: Modifiers::META,
    key: Key::Char('d'),
};

/// `M-RET`, which leaves char mode, as ghostel's (ADR 0203).
const M_RET: KeyPress = KeyPress {
    modifiers: Modifiers::META,
    key: Key::Named(NamedKey::Return),
};

/// `C-z`.
const C_Z: KeyPress = KeyPress {
    modifiers: Modifiers::CONTROL,
    key: Key::Char('z'),
};

/// `` C-` ``, which shows and hides the floating terminal (ADR 0202).
const C_BACKTICK: KeyPress = KeyPress {
    modifiers: Modifiers::CONTROL,
    key: Key::Char('`'),
};

/// Whether `key` is `C-M-p`, which moves the floating terminal while it shows (ADR 0202).
fn is_c_m_p(key: KeyPress) -> bool {
    key.key == Key::Char('p') && key.modifiers == Modifiers::CONTROL | Modifiers::META
}

/// The keys of one press that zoom the whole frame's text (ADR 0324), which oso keeps in a
/// terminal and on a web page: `M-=`, `M-+`, `M--` and `M-0`, Command's on macOS.
pub(crate) fn zoom_key(key: KeyPress) -> bool {
    key.modifiers == Modifiers::META && matches!(key.key, Key::Char('+' | '=' | '-' | '0'))
}

/// The keys semi-char mode keeps for oso: `C-x` and `M-x`, the `C-c` prefix, `C-q`, which sends
/// the next key as it is, `C-y`, which pastes, `C-SPC`, which marks in the terminal's copy,
/// and `C-s`, which searches it (ADR 0203), `` C-` ``, `C-~` and ``C-M-` ``, the floating terminal's (ADR 0202),
/// `M-=`, `M-+`, `M--` and `M-0`, which zoom the whole frame (ADR 0324), and any key with Super, which few programs read, so that a key the user binds with Super, or a
/// keyboard's Hyper, works in a terminal too (ADR 0143).
fn oso_keeps(key: KeyPress) -> bool {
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
    let sup = key.modifiers.contains(Modifiers::SUPER);
    // `C-SPC` marks in a copy of the terminal, as ghostel's (ADR 0203); `C-@` still sends NUL.
    // `C-s` searches one (step 4); `C-r` stays the program's, bash's reverse search.
    let mark = control(' ') || control('s');
    let float = key == C_BACKTICK
        || control('~')
        || (key.key == Key::Char('`') && key.modifiers == Modifiers::CONTROL | Modifiers::META);
    let kept = control('x') || control('c') || control('q') || control('y') || float;
    kept || meta_x || sup || mark || zoom_key(key)
}

/// Where `key` goes. The caller clears `quoted` once a key was routed.
pub(crate) fn route(state: State, key: KeyPress) -> Route {
    if state.oso_busy {
        return Route::Oso;
    }
    if state.quoted {
        return Route::Send(vec![key]);
    }
    if state.float && is_c_m_p(key) {
        return Route::Oso;
    }
    match state.input {
        Input::SemiChar if oso_keeps(key) => Route::Oso,
        Input::SemiChar if state.session && key == C_Z => Route::SuspendKept,
        Input::SemiChar => Route::Send(vec![key]),
        Input::Char if key == M_RET => Route::LeaveCharMode,
        Input::Char if key == C_BACKTICK => Route::Oso,
        Input::Char => Route::Send(vec![key]),
    }
}

#[cfg(test)]
mod tests {
    use oso_core::key::KeyPress;

    use super::{Input, Route, State, route};

    fn key(name: &str) -> KeyPress {
        name.parse().unwrap()
    }

    fn semi() -> State {
        State::default()
    }

    fn char_mode() -> State {
        State {
            input: Input::Char,
            ..State::default()
        }
    }

    #[test]
    fn semi_char_keeps_oso_s_few_keys_and_sends_the_rest() {
        // Super, as Option on macOS gives it and a keyboard's Hyper (`C-M-s-A`) too (ADR 0143).
        // `C-SPC` and `C-s` too, which mark and search in copy mode (ADR 0203).
        for name in [
            "C-x", "M-x", "C-c", "C-q", "C-y", "s-a", "s-SPC", "C-M-s-A", "s-<up>", "C-SPC", "C-s",
            "M-=", "M-+", "M--", "M-0",
        ] {
            assert_eq!(route(semi(), key(name)), Route::Oso, "{name}");
        }
        for name in [
            "a", "A", "あ", "RET", "S-RET", "TAB", "DEL", "C-a", "C-e", "C-g", "C-k", "C-r", "M-b",
            "M-p", "<up>", "<f5>", "C-u", "ESC",
        ] {
            assert_eq!(
                route(semi(), key(name)),
                Route::Send(vec![key(name)]),
                "{name}"
            );
        }
    }

    #[test]
    fn c_backtick_is_oso_s_in_either_mode_and_c_m_p_only_in_the_floating_terminal() {
        for state in [semi(), char_mode()] {
            assert_eq!(route(state, key("C-`")), Route::Oso);
            assert_eq!(
                route(state, key("C-M-p")),
                Route::Send(vec![key("C-M-p")]),
                "C-M-p is the program's outside the float"
            );
            let float = State {
                float: true,
                ..state
            };
            assert_eq!(route(float, key("C-M-p")), Route::Oso);
            assert_eq!(route(float, key("M-p")), route(state, key("M-p")));
            // `C-q` sends either as it is.
            let quoted = State {
                quoted: true,
                ..float
            };
            for name in ["C-`", "C-M-p"] {
                assert_eq!(route(quoted, key(name)), Route::Send(vec![key(name)]));
            }
        }
    }

    #[test]
    fn c_tilde_and_c_m_backtick_are_oso_s_in_semi_char_mode_only() {
        for name in ["C-~", "C-M-`"] {
            assert_eq!(route(semi(), key(name)), Route::Oso, "{name}");
            assert_eq!(
                route(char_mode(), key(name)),
                Route::Send(vec![key(name)]),
                "{name} in char mode"
            );
        }
    }

    #[test]
    fn anything_of_oso_s_open_takes_every_key() {
        let busy = State {
            oso_busy: true,
            ..semi()
        };
        for name in ["a", "C-g", "RET", "C-x"] {
            assert_eq!(route(busy, key(name)), Route::Oso, "{name}");
        }
        let busy = State {
            oso_busy: true,
            ..char_mode()
        };
        assert_eq!(route(busy, key("C-g")), Route::Oso);
    }

    #[test]
    fn a_quoted_key_goes_to_the_program_as_it_is() {
        for state in [semi(), char_mode()] {
            let quoted = State {
                quoted: true,
                ..state
            };
            for name in ["C-x", "C-q", "M-x", "C-c"] {
                assert_eq!(
                    route(quoted, key(name)),
                    Route::Send(vec![key(name)]),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_session_keeps_c_z_from_its_program_and_sends_claude_code_s_keys() {
        let session = State {
            session: true,
            ..semi()
        };
        assert_eq!(route(session, key("C-z")), Route::SuspendKept);
        assert_eq!(route(semi(), key("C-z")), Route::Send(vec![key("C-z")]));
        // `C-q C-z` sends it, and char mode sends it as every key (ADR 0132, Q7).
        let quoted = State {
            quoted: true,
            ..session
        };
        assert_eq!(route(quoted, key("C-z")), Route::Send(vec![key("C-z")]));
        let char_session = State {
            session: true,
            ..char_mode()
        };
        assert_eq!(
            route(char_session, key("C-z")),
            Route::Send(vec![key("C-z")])
        );
        // The model picker and history go to Claude Code (Q6); its stash, `C-s`, goes with
        // `C-q`, as `C-s` searches the terminal in copy mode (ADR 0203, the author's choice).
        assert_eq!(route(session, key("C-s")), Route::Oso);
        let quoted = State {
            quoted: true,
            ..session
        };
        assert_eq!(route(quoted, key("C-s")), Route::Send(vec![key("C-s")]));
        for name in ["M-p", "M-n", "C-u", "S-RET", "C-RET", "ESC", "S-TAB", "C-g"] {
            assert_eq!(
                route(session, key(name)),
                Route::Send(vec![key(name)]),
                "{name}"
            );
        }
        for name in ["C-x", "M-x", "C-c", "C-q", "C-y"] {
            assert_eq!(route(session, key(name)), Route::Oso, "{name}");
        }
    }

    #[test]
    fn char_mode_sends_every_key_but_m_ret_as_ghostel_s() {
        for name in [
            "C-x", "M-x", "C-c", "C-q", "C-y", "a", "C-g", "s-a", "C-M-s-A", "C-k", "RET",
        ] {
            assert_eq!(
                route(char_mode(), key(name)),
                Route::Send(vec![key(name)]),
                "{name}"
            );
        }
        assert_eq!(route(char_mode(), key("M-RET")), Route::LeaveCharMode);
        assert_eq!(
            route(semi(), key("M-RET")),
            Route::Send(vec![key("M-RET")]),
            "semi-char mode sends it"
        );
    }
}
