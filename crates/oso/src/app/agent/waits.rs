//! Whether the channel may run something now, which it does not while the person is busy (ADR 0085).
//!
//! Must not depend on: what runs; the caller asks first.

use std::time::{Duration, Instant};

use super::PERSON_TYPING;
use crate::app::App;

/// What decides whether the channel may run something now.
#[derive(Debug, Clone, Copy, Default)]
struct Now {
    shows_secret: bool,
    agents_question: bool,
    persons_prompt: bool,
    /// The person has a menu open (ADR 0117).
    in_menu: bool,
    /// A float that shows a buffer is open, shown or not (ADR 0193).
    in_float: bool,
    keys_in_progress: bool,
    /// A mouse button is held: a drag or a click goes on (ADR 0120, step 4b-2).
    button_held: bool,
    composing: bool,
    /// An isearch, a jump or a query-replace is on (ADR 0082, ADR 0113, ADR 0116).
    searching: bool,
    /// A keyboard macro is being recorded or replayed (ADR 0113).
    macro_running: bool,
    /// An undo or a redo of a large step goes on (ADR 0119).
    undoing: bool,
    /// How long since the person last typed, if they have.
    since_typed: Option<Duration>,
    /// A device has the person's keys (ADR 0357, step 4), which is told as their typing.
    device_has_keys: bool,
}

/// Why the channel may run nothing `now`, if it may not (ADR 0085).
fn waits(now: &Now) -> Option<&'static str> {
    if now.shows_secret {
        return Some("a buffer that may hold secrets is shown; ask the person");
    }
    if now.agents_question {
        return Some("a question the agent caused waits for the person");
    }
    if now.persons_prompt {
        return Some("the person is answering a prompt");
    }
    if now.in_menu {
        return Some("the person is in a menu");
    }
    if now.in_float {
        return Some("the person has a float open");
    }
    if now.keys_in_progress {
        return Some("the person is in the middle of a key sequence");
    }
    if now.button_held {
        return Some("the person is holding a mouse button");
    }
    if now.composing {
        return Some("the person is composing text");
    }
    if now.searching {
        return Some("the person is searching, jumping or replacing");
    }
    if now.macro_running {
        return Some("the person is recording or running a keyboard macro");
    }
    if now.undoing {
        return Some("an undo or a redo goes on; try again in a moment");
    }
    if now.device_has_keys || now.since_typed.is_some_and(|since| since < PERSON_TYPING) {
        return Some("the person is typing; try again in a moment");
    }
    None
}

/// How much of [`PERSON_TYPING`] is left `now`, if that alone makes the channel wait.
fn typing_left(now: &Now) -> Option<Duration> {
    let left = PERSON_TYPING.checked_sub(now.since_typed?)?;
    let else_free = waits(&Now {
        since_typed: None,
        ..*now
    })
    .is_none();
    (else_free && !left.is_zero()).then_some(left)
}

impl App {
    pub(in crate::app) fn agent_waits(&self) -> Option<&'static str> {
        waits(&self.agent_now())
    }

    /// How long until the channel may run something, where only the person's last key or click holds
    /// it; `None` where nothing does, or something else too.
    pub(in crate::app) fn agent_waits_for_typing(&self) -> Option<Duration> {
        typing_left(&self.agent_now())
    }

    /// When the person last pressed a key or a button in oso, if they have.
    pub(in crate::app) fn person_used_oso(&self) -> Option<Instant> {
        self.agent.typed.last
    }

    fn agent_now(&self) -> Now {
        let prompts = self.editor.prompts();
        Now {
            shows_secret: self.editor.shows_secret_but_a_devices(),
            // One that waits for the person too (ADR 0315).
            agents_question: prompts.iter().any(|prompt| prompt.from_agent())
                || !self.editor.waiting_prompts().is_empty(),
            persons_prompt: !prompts.is_empty(),
            in_menu: self.dispatcher.menu_open(),
            keys_in_progress: self.dispatcher.keys_in_progress(),
            button_held: self.terminals.button_held(),
            composing: self.composing(),
            searching: self.editor.isearch().is_some()
                || self.editor.jump().is_some()
                || self.editor.replace().is_some()
                || self.editor.indent_rigidly_layer()
                || self.editor.hover().is_some(),
            // A buffer float is the selected window, its keys the person's (ADR 0193).
            in_float: self.editor.buffer_float().is_some(),
            macro_running: self.editor.macro_recording() || self.editor.macro_replaying(),
            undoing: self.editor.crossing().is_some(),
            since_typed: self.agent.typed.last.map(|at| at.elapsed()),
            device_has_keys: self.editor.device_typed_at().is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Now, PERSON_TYPING, typing_left, waits};
    use std::time::Duration;

    /// A call waits the typing out only where nothing else holds the channel: a prompt, a float or a
    /// device with the keys refuses it at once, as before.
    #[test]
    fn typing_is_waited_out_only_where_it_alone_holds_the_channel() {
        let typed = |ago: Duration| Now {
            since_typed: Some(ago),
            ..Now::default()
        };
        let just = Duration::from_millis(300);
        assert_eq!(typing_left(&typed(just)), Some(PERSON_TYPING - just));
        assert_eq!(typing_left(&typed(PERSON_TYPING)), None);
        assert_eq!(typing_left(&typed(PERSON_TYPING * 2)), None);
        assert_eq!(typing_left(&Now::default()), None);
        let held = [
            Now {
                persons_prompt: true,
                ..typed(just)
            },
            Now {
                in_float: true,
                ..typed(just)
            },
            Now {
                macro_running: true,
                ..typed(just)
            },
            Now {
                device_has_keys: true,
                ..typed(just)
            },
        ];
        for now in held {
            assert_eq!(typing_left(&now), None, "{now:?}");
            assert!(waits(&now).is_some(), "{now:?}");
        }
    }

    #[test]
    fn the_channel_waits_while_the_person_has_a_menu_open() {
        let now = Now {
            in_menu: true,
            ..Now::default()
        };
        assert_eq!(waits(&now), Some("the person is in a menu"));
    }

    #[test]
    fn the_channel_waits_while_a_buffer_float_is_open() {
        let now = Now {
            in_float: true,
            ..Now::default()
        };
        assert_eq!(waits(&now), Some("the person has a float open"));
    }

    /// The same words as while they type anywhere else.
    #[test]
    fn a_device_with_the_persons_keys_is_told_as_their_typing() {
        let (device, types) = (
            Now {
                device_has_keys: true,
                ..Now::default()
            },
            Now {
                since_typed: Some(Duration::ZERO),
                ..Now::default()
            },
        );
        assert!(waits(&device).is_some());
        assert_eq!(waits(&device), waits(&types));
    }

    #[test]
    fn the_channel_waits_while_a_mouse_button_is_held() {
        let now = Now {
            button_held: true,
            ..Now::default()
        };
        assert_eq!(waits(&now), Some("the person is holding a mouse button"));
    }

    #[test]
    fn the_channel_waits_for_each_thing_the_person_is_in_the_middle_of() {
        assert_eq!(waits(&Now::default()), None);
        let typed = Some(Duration::from_millis(300));
        let cases = [
            (
                Now {
                    shows_secret: true,
                    ..Now::default()
                },
                "may hold secrets",
            ),
            (
                Now {
                    agents_question: true,
                    ..Now::default()
                },
                "waits for the person",
            ),
            (
                Now {
                    persons_prompt: true,
                    ..Now::default()
                },
                "answering a prompt",
            ),
            (
                Now {
                    keys_in_progress: true,
                    ..Now::default()
                },
                "key sequence",
            ),
            (
                Now {
                    composing: true,
                    ..Now::default()
                },
                "composing",
            ),
            (
                Now {
                    searching: true,
                    ..Now::default()
                },
                "searching",
            ),
            (
                Now {
                    macro_running: true,
                    ..Now::default()
                },
                "keyboard macro",
            ),
            (
                Now {
                    undoing: true,
                    ..Now::default()
                },
                "undo or a redo",
            ),
            (
                Now {
                    since_typed: typed,
                    ..Now::default()
                },
                "typing",
            ),
        ];
        for (now, why) in cases {
            assert!(
                waits(&now).is_some_and(|said| said.contains(why)),
                "{now:?}"
            );
        }
        let long_ago = Now {
            since_typed: Some(PERSON_TYPING),
            ..Now::default()
        };
        assert_eq!(waits(&long_ago), None);
    }
}
