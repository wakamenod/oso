//! Commands the host runs on its own: `space-new` with no repository to start from opens
//! `space-add-repo`'s prompt, as its keys would (ADR 0136, step 1b), an exit that waited for
//! the terminals runs once they are idle (ADR 0133, step 5), and a prompt the host labels
//! runs a command with its answer, as enghi's task list asks its questions (ADR 0191, E4),
//! and the search a terminal's `C-s` opens over its copy (ADR 0203, step 4). And what the host
//! takes of what ran: whether it was the agent's, whether the view jumped, and which prompts
//! were given up.
//!
//! Must not depend on: `app` or winit; the host names the command.

use oso_core::command::{Args, Effects, Invocation};
use oso_core::editor::Editor;
use oso_core::minibuffer::{PromptError, PromptId};

use super::Dispatcher;
use super::hold_all::holds_input;
use super::prompts::Reading;

/// The most commands given up the dispatcher keeps until the host takes them, bounded for a
/// host that does not take them.
pub(super) const GIVEN_UP_MAX: usize = 16;

impl Dispatcher {
    /// Runs the command `name` as a key bound to it would, opening the prompt its arguments
    /// need for the person: what the host runs after a key the person pressed, as the search
    /// `C-s` opens over a terminal's copy once it shows (ADR 0203). Unlike
    /// [`Dispatcher::run_command`], it opens a prompt that only keys open.
    pub(crate) fn run_as_key(&mut self, editor: &mut Editor, name: &str) -> Effects {
        let Some(id) = (self.registry.lookup(name)).filter(|&id| !self.hides(editor, id)) else {
            log::error!("no command named {name} to run as a key");
            return Effects::default();
        };
        let args = Args::with_prefix(None);
        let effects = self.run_or_read(editor, id, args, Invocation::default()).0;
        effects.union(self.after_prompts(editor))
    }

    /// The names of the commands whose prompt closed with no answer since this was last
    /// asked, the oldest first: the host leaves a terminal's copy when its search is given up
    /// (ADR 0203).
    pub fn take_given_up(&mut self) -> Vec<&'static str> {
        let given_up = std::mem::take(&mut self.given_up);
        (given_up.into_iter())
            .filter_map(|id| self.registry.get(id).map(|command| command.name))
            .collect()
    }

    /// Whether a command ran for the agent channel since this was last asked, so that the
    /// saves it queued are the agent's (ADR 0108).
    pub fn take_ran_for_agent(&mut self) -> bool {
        std::mem::take(&mut self.ran_for_agent)
    }

    /// Whether the last input since this was last asked made the view jump, so the cursor
    /// flashes, or none came. An input that did not jump ends a flash; an agent's never
    /// does, so after one only a jump is reported.
    pub fn take_view_jumped(&mut self) -> Option<bool> {
        self.view_jumped.take()
    }

    /// Runs the command `name` as its keys would, opening its prompt first when it reads
    /// something. Nothing runs while a prompt is selected, nor while keys are in progress: a
    /// prefix key, or a prefix argument the next command would take, which a prompt opened
    /// now would read as one (digits typed in a listing while a list was on its way).
    pub fn run_from_host(&mut self, editor: &mut Editor, name: &str) -> Effects {
        if editor.prompt().is_some() || self.keys_in_progress() {
            return Effects::default();
        }
        let Some(id) = self.registry.lookup(name) else {
            log::error!("the host ran no command's name: {name}");
            return Effects::default();
        };
        self.run_or_read(editor, id, Args::NONE, Invocation::default())
            .0
    }

    /// How many keys and texts were received so far: a host that asks once work it started
    /// ends compares it, so that nothing typed meanwhile answers (ADR 0207).
    pub fn received(&self) -> u64 {
        self.received
    }

    /// Opens a prompt with `open`, whose answer runs the command `name` as a prompt the command
    /// opened would, unless a prompt is open or keys are in progress, as for
    /// [`Dispatcher::run_from_host`]: the prompt, if one opened. The host labels it and
    /// gives what it offers, as no command's spec can: enghi's questions (ADR 0191, E4), the
    /// files a path written in a native session's reply may name (ADR 0207), and the browser's
    /// address prompt, which completes over its history (ADR 0206, B4a).
    pub fn read_for_host(
        &mut self,
        editor: &mut Editor,
        name: &str,
        open: impl FnOnce(&mut Editor) -> Result<PromptId, PromptError>,
    ) -> Option<PromptId> {
        let Some(id) = self.registry.lookup(name) else {
            log::error!("the host read for no command's name: {name}");
            return None;
        };
        if editor.prompt().is_some() || self.keys_in_progress() {
            return None;
        }
        match open(editor) {
            Ok(prompt) => {
                // A passphrase's command runs as one, its effects out of the log (ADR 0072).
                let passphrase = (editor.prompt())
                    .is_some_and(|p| p.kind() == oso_core::minibuffer::Kind::Passphrase);
                let mut reading = Reading::run(id, None, prompt);
                reading.passphrase = passphrase;
                self.reading.push(reading);
                Some(prompt)
            }
            Err(error) => {
                editor.prompt_says(error.to_string());
                None
            }
        }
    }

    /// A PDF's search reads its string in `prompt`, or none does (ADR 0231, step 6b): its
    /// prompt gets the search's `C-s` and `C-r`.
    #[cfg_attr(
        not(any(unix, windows)),
        expect(
            dead_code,
            reason = "the images host, which searches PDFs, is Unix's and Windows'"
        )
    )]
    pub(crate) fn set_pdf_search(&mut self, prompt: Option<oso_core::minibuffer::PromptId>) {
        self.keymaps.pdf_searching = prompt;
    }

    /// Runs `save-buffers-kill-terminal` confirmed, as `y` to its question would, for an exit
    /// that waited until no terminal was busy, and it exits. If more is at risk than the person
    /// agreed to lose, or a comment of theirs is not sent, it asks nothing, as no question opens from a background event
    /// (ADR 0072): the wait stops, and the echo area says why. `None` while a prompt is open
    /// or input is held (`!`, an undo), when it runs nothing and the host tries again later.
    pub fn exit_when_idle(&mut self, editor: &mut Editor) -> Option<Effects> {
        if editor.prompt().is_some() || holds_input(editor) {
            return None;
        }
        // Comments not sent yet are counted, not told apart, so the question cannot have named
        // these ones: any of them stops the wait, as a buffer at risk does (ADR 0122).
        let unsent = crate::commands::review::unsent_everywhere(editor);
        if unsent > 0 {
            let comments = if unsent == 1 { "comment" } else { "comments" };
            editor.echo(format!(
                "Not quit: {unsent} {comments} of yours not sent; C-x C-c asks"
            ));
            return Some(Effects {
                redraw: true,
                ..Effects::default()
            });
        }
        if let Err(refused) = editor.confirm_exit(true) {
            // The next `C-x C-c` asks about all of it again.
            editor.reset_exit_guard();
            editor.echo(format!(
                "Not quit, as more is at risk now: {refused}; C-x C-c asks"
            ));
            return Some(Effects {
                redraw: true,
                ..Effects::default()
            });
        }
        let Some(id) = self.registry.lookup("save-buffers-kill-terminal") else {
            log::error!("no save-buffers-kill-terminal to exit with");
            return Some(Effects::default());
        };
        let invocation = Invocation {
            confirmed: true,
            ..Invocation::default()
        };
        // Nor is it asked about the devices oso turned on: they stay on (ADR 0357).
        editor.set_devices_turned_on(Vec::new());
        let effects = self
            .execute(editor, id, Args::NONE, invocation, super::Step::MayJoin)
            .0;
        Some(effects.union(self.after_prompts(editor)))
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
