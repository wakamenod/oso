//! The output of the person's shell commands on its way to the session (ADR 0374, section 4): what
//! waits for their next message, what is held, and what comes back with a message that did not go.
//!
//! Must not depend on: key presses or how a frame is drawn. `send::output` has what of an output
//! goes and how, and `references` what the person is told before.
//!
//! - An output goes once, with the next message. A message that comes back, taken out of the queue,
//!   dropped or never read, gives its outputs back, to go with the next.
//! - A queued message that is edited keeps its own, and takes no other.
//! - What a command wrote is kept here as it ended, whatever becomes of its buffer.
//! - A slash command, a side question and another shell command take none.

mod carried;

use super::shell::Commands;
use super::{Composing, SessionKey};
use crate::app::App;
use crate::app::sessions::hosting::native::draw;
use crate::sessions::driver::Driver;
use crate::sessions::native::rows::Goes;
use crate::sessions::send::output::Output;

/// The most outputs kept that went, for a message that comes back.
const MOST_GONE: usize = 64;

/// A command's output, as it waits or went.
#[derive(Debug)]
pub(super) struct Waiting {
    number: u64,
    /// What a list of them calls it.
    pub(super) name: String,
    /// As it goes, escaped once.
    pub(super) block: String,
    stands: Goes,
}

impl Waiting {
    /// Whether it goes.
    pub(super) fn stands(&self) -> Goes {
        self.stands
    }
}

impl Commands {
    /// Command `number` ended, and `output` is what goes of it to `driver`'s session. Whether it does now.
    pub(super) fn output_waits(&mut self, number: u64, output: &Output, driver: Driver) -> Goes {
        let stands = if output.secret {
            Goes::Held
        } else {
            Goes::Next
        };
        self.outputs.push(Waiting {
            number,
            name: output.name(),
            block: output.block(driver),
            stands,
        });
        stands
    }

    /// How many wait for the person to let them go, as they may hold a secret.
    pub(super) fn held(&self) -> usize {
        let held = self.outputs.iter().filter(|it| it.stands == Goes::Held);
        held.count()
    }

    /// The outputs that go with the next message, in the order the commands ended.
    fn next(&self) -> Vec<u64> {
        (self.outputs.iter())
            .filter(|waiting| waiting.stands == Goes::Next)
            .map(|waiting| waiting.number)
            .collect()
    }

    /// The outputs of commands `numbers`, in their order.
    pub(super) fn outputs_of<'a>(
        &'a self,
        numbers: &'a [u64],
    ) -> impl Iterator<Item = &'a Waiting> + 'a {
        let of = |number| self.outputs.iter().find(move |it| it.number == number);
        (numbers.iter()).filter_map(move |&number| of(number))
    }

    /// The output of command `number`, if it is still the person's to send.
    fn stands(&mut self, number: u64) -> Option<&mut Goes> {
        let waiting = self.outputs.iter_mut().find(|it| it.number == number)?;
        (waiting.stands != Goes::No).then_some(&mut waiting.stands)
    }

    /// Lets go of the outputs that went longest ago, but those that `waits` in the queue.
    fn forget(&mut self, waits: impl Fn(u64) -> bool) {
        let gone = |it: &Waiting| it.stands == Goes::No && !waits(it.number);
        let mut past =
            (self.outputs.iter().filter(|it| gone(it)).count()).saturating_sub(MOST_GONE);
        self.outputs.retain(|it| {
            let goes = past > 0 && gone(it);
            past -= usize::from(goes);
            !goes
        });
    }
}

impl Composing {
    /// The commands whose output goes with a send now: a draft that is a `command` takes none, nor
    /// does an `empty` one that goes on with a paused queue.
    pub(super) fn outputs_now(&self, command: bool, empty: bool) -> Vec<u64> {
        if let Some(edited) = self.queue.edited() {
            return edited.outputs.clone();
        }
        let resumes = empty && self.queue.paused().is_some() && self.queue.waiting().len() > 0;
        match command || resumes {
            true => Vec::new(),
            false => self.shell.next(),
        }
    }
}

impl App {
    /// The outputs of commands `numbers` of native session `key` went with a message, or with
    /// `back` came back with one: they go with the next.
    pub(super) fn outputs_went(&mut self, key: SessionKey, numbers: &[u64], back: bool) {
        let to = if back { Goes::Next } else { Goes::No };
        for &number in numbers {
            self.output_stands(key, number, to);
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (shell, queue) = (&mut native.composing.shell, &native.composing.queue);
        shell.forget(|number| {
            queue
                .waiting()
                .any(|it| it.message.outputs.contains(&number))
        });
    }

    /// Says on its row whether command `number`'s output goes.
    fn output_stands(&mut self, key: SessionKey, number: u64, to: Goes) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let shell = &mut native.composing.shell;
        let Some(waiting) = shell.outputs.iter_mut().find(|it| it.number == number) else {
            return;
        };
        waiting.stands = to;
        (self.editor).set_session_outputs_held(native.buffer, shell.held());
        shell.shows_goes(number, to);
        let change = native.rows.shelled_goes(number, to);
        draw(&mut self.editor, native, change);
        self.sync_composer_commands();
        self.request_redraw();
    }

    /// `d` on the row of command `number`, which ended, takes its output out of the next message.
    pub(super) fn output_out(&mut self, key: SessionKey, number: u64) {
        let native = self.hosting.natives.map.get_mut(&key);
        let stands = native.and_then(|native| native.composing.shell.stands(number).copied());
        match stands {
            Some(Goes::Next) => self.output_stands(key, number, Goes::Out),
            Some(Goes::Held | Goes::Out) => self.editor.message("Its output does not go"),
            Some(Goes::No) | None => self
                .editor
                .message("The command ended, and its output went"),
        }
    }

    /// `+` on a command's row at `offset` of native session `key`'s transcript lets its output go with
    /// the next message, one that was held too.
    pub(super) fn output_in(&mut self, key: SessionKey, offset: Option<usize>) {
        let Some(number) = offset.and_then(|at| self.command_at(key, at)) else {
            return self.editor.message("No shell command here");
        };
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let shell = &mut native.composing.shell;
        let runs = shell.runs(number);
        match shell.stands(number).copied() {
            Some(Goes::Held | Goes::Out) => self.output_stands(key, number, Goes::Next),
            Some(Goes::Next) => (self.editor).message("Its output goes with your next message"),
            Some(Goes::No) | None if runs => {
                (self.editor).message("The command still runs: its output can go once it ended");
            }
            Some(Goes::No) | None => self.editor.message("Its output went already"),
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_core::rope::Rope;

    use super::*;
    use crate::sessions::native::queue::{Message, Run, Turn};

    fn output(command: &str) -> Output {
        Output::of(command, &Rope::from("a\n"), "done".into())
    }

    fn busy() -> Turn {
        Turn {
            busy: true,
            run: Run::Running,
            leaving: false,
        }
    }

    #[test]
    fn an_output_that_may_hold_a_secret_waits_for_the_person() {
        let mut composing = Composing::default();
        assert_eq!(
            composing
                .shell
                .output_waits(1, &output("ls"), Driver::Claude),
            Goes::Next
        );
        assert_eq!(
            composing
                .shell
                .output_waits(2, &output("cat .env"), Driver::Claude),
            Goes::Held
        );
        assert_eq!(composing.outputs_now(false, false), [1]);
        *composing.shell.stands(2).unwrap() = Goes::Next;
        assert_eq!(composing.outputs_now(false, true), [1, 2]);
        assert!(composing.outputs_now(true, false).is_empty(), "a command");
        *composing.shell.stands(1).unwrap() = Goes::No;
        assert!(composing.shell.stands(1).is_none(), "it went");
        assert_eq!(composing.outputs_now(false, false), [2]);
    }

    /// The outputs of a queued message stay with it: an edit takes no other, and an empty send that
    /// goes on with the queue takes none.
    #[test]
    fn an_edited_message_keeps_its_own_outputs() {
        let mut composing = Composing::default();
        composing
            .shell
            .output_waits(1, &output("ls"), Driver::Claude);
        composing
            .shell
            .output_waits(2, &output("pwd"), Driver::Claude);
        *composing.shell.stands(1).unwrap() = Goes::No;
        let message = Message::new("why? …".into(), "why?").with_outputs(vec![1]);
        composing.queue.send(message, busy());
        let id = composing.queue.waiting().next().unwrap().id;
        composing.queue.edit(id);
        assert_eq!(composing.outputs_now(false, false), [1]);
        composing.queue.give_up_edit();
        composing.queue.interrupted();
        assert!(composing.outputs_now(false, true).is_empty());
        assert_eq!(composing.outputs_now(false, false), [2]);
        let back = composing.queue.take_back(id).unwrap();
        assert_eq!((back.typed(), &back.outputs[..]), ("why?", &[1][..]));
    }

    #[test]
    fn those_that_went_longest_ago_are_let_go_but_not_one_in_the_queue() {
        let mut shell = Commands::default();
        for number in 1..=70 {
            shell.output_waits(number, &output("ls"), Driver::Claude);
            *shell.stands(number).unwrap() = Goes::No;
        }
        shell.output_waits(71, &output("ls"), Driver::Claude);
        shell.forget(|number| number == 1);
        let kept: Vec<u64> = shell.outputs.iter().map(|it| it.number).collect();
        assert_eq!(kept.len(), MOST_GONE + 2);
        assert_eq!((kept[0], kept[1], kept.last()), (1, 7, Some(&71)));
    }
}
