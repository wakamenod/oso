//! The answers to an agent's question for a device (ADR 0382): what its keys run, and the choice of another
//! device. They only ask: the host shows the device and lends it.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.

use oso_core::command::{ArgSpec, Command, CommandError, Reach};
use oso_core::editor::{DeviceAnswer, DeviceLent, DeviceRequest};
use oso_core::minibuffer::KeyAnswer;

/// What the keys of the question run.
pub(crate) const ANSWER: &str = "device-ask-answer";
/// The prompt of which other device to ask about runs this with the row chosen.
pub(crate) const ANOTHER: &str = "device-ask-another";
/// What that prompt says.
pub(crate) const ANOTHER_PROMPT: &str = "Lend another device: ";
/// The answers of the question, in the order it shows them.
pub(crate) const ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "look",
    },
    KeyAnswer {
        key: 'A',
        chip: " A ",
        verb: "look and act",
    },
    KeyAnswer {
        key: 'd',
        chip: " d ",
        verb: "another device",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "no",
    },
];

pub(super) const COMMANDS: &[Command] = &[
    Command {
        name: ANSWER,
        doc: "Answer an agent's question for a device.\n\nWhat the keys of that question do: `y` shows the device and lends it to look, `A` to act as well, `d` chooses another device and asks again, and `n` refuses. Run otherwise, it does nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            let answer = match ctx.key_char().filter(|_| ctx.confirmed()) {
                Some('y') => DeviceAnswer::Lend(DeviceLent::Look),
                Some('A') => DeviceAnswer::Lend(DeviceLent::Act),
                Some('d') => DeviceAnswer::Another,
                Some('n') => DeviceAnswer::Refuse,
                _ => return Err(CommandError::new("Nothing was asked: an agent asks")),
            };
            ctx.editor.request_device(DeviceRequest::AnswerAsk(answer));
            ctx.request_redraw();
            Ok(())
        },
        state: None,
    },
    Command {
        name: ANOTHER,
        doc: "Ask again about the device chosen, which `d` reads at an agent's question for one.\n\nRun by itself, it reads the device with no completion and does nothing.",
        args: ArgSpec::Text {
            prompt: ANOTHER_PROMPT,
            history: "",
        },
        reach: Reach::Person,
        run: |ctx, _| {
            let row = ctx.answer().unwrap_or_default().trim().to_owned();
            if row.is_empty() {
                return Err(CommandError::new("No device was read"));
            }
            ctx.editor.request_device(DeviceRequest::AskAbout(row));
            ctx.request_redraw();
            Ok(())
        },
        state: None,
    },
];

#[cfg(test)]
mod tests {
    use oso_core::command::Args;

    use super::super::tests::{editor, run};
    use super::{ANSWER, ANSWERS};

    /// Only the question's own keys answer; what each does is the dispatcher's test.
    #[test]
    fn run_by_name_it_answers_nothing() {
        let mut editor = editor("");
        let unasked = run(&mut editor, ANSWER, Args::NONE).0;
        assert!(unasked.unwrap_err().contains("Nothing was asked"));
        assert_eq!(editor.take_device_requests(), []);
        let keys: String = ANSWERS.iter().map(|answer| answer.key).collect();
        assert_eq!(keys, "yAdn");
    }
}
