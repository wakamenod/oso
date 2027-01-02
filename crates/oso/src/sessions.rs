//! Agent sessions (ADR 0121): a hosted `claude` in an oso terminal, and what oso tells the
//! person about it: starting, resuming and remembering sessions, the bridge's session, the
//! rules that read a session's state from its screen, the tracker that turns their verdicts into
//! the taxonomy, and the `oso-sessions` worker that runs them off the UI thread.
//!
//! Must not depend on: `app`, `dispatch` or `config`; the app feeds the worker and
//! carries out what it says, and `config`'s thread compiles the local rules with `rules`.
//!
//! - `screen`: what a look at a terminal found, and the regions rules read.
//! - `rules`: the rules files, bundled and local, compiled and bounded.
//! - `engine`: the rules over one look.
//! - `state`: the taxonomy and the tracker, with the debounce and the grace period.
//! - `explain`: what `session-explain` and `session-explain-file` show.
//! - `worker`: the thread.
//! - `identity`: a session's id and name.
//! - `command`: the `claude` command line, and `launch`: the login shell that runs it;
//!   `settings`: what its `--settings` holds.
//! - `registry`: Claude Code's registry of running sessions, and whether each is live.
//! - `record`: the sessions oso remembers, in its state directory.
//! - `hosted`: the table of the sessions oso hosts; `hosts`: the native sessions' hosts in
//!   oso's private directory, looked at and stopped (ADR 0312, step 6b).
//! - `bridge`: whether a connection is a hosted session's bridge.
//! - `start`: getting a session ready and starting its terminal, on a thread of its own.
//! - `worktree`: worktree sessions, their briefs, the list and safe removal.
//! - `tools`: the agents' session tools: reach, questions and refusals.
//! - `tidy`: which sessions `sessions-tidy` offers to archive (ADR 0275).
//! - `recap`: a session's one-line recap, from a rule's `recap` pattern or the title.
//! - `attention`: when a session's state asks for the person's attention.
//! - `list`: `*Spaces*`, grouped, nested and folded, rendered to a width; `width`: how wide
//!   its pane is.
//! - `spaces`: each project's window tree, zoom and last buffers.
//! - `transcripts`: the ids, names, times and directories of Claude Code's conversations, and
//!   `adopt`: what `session-adopt` offers, found on a thread of its own.
//! - `titles`: the names Claude Code gave the sessions oso hosts, for the float `claude` opens
//!   (ADR 0333), read on a thread of its own.
//! - `moving`: a session started outside oso that asks to move into a space (ADR 0151): who
//!   asks, where it runs, and the wait for it to stop there.
//! - `registry_look`: one look at a hosted session's own registry entry, on a thread of its
//!   own, before an agent's archive stops it (ADR 0179).
//! - `history`: what was said in them, held and searched for `session-search` on a thread of
//!   its own (ADR 0145).
//! - `messages`: who sent a session a message, from its screen.
//! - `send`: what the person sends to a session, and why a send is refused.
//! - `images`: the clipboard's images kept for a session, and the `@path` pasted for one.
//! - `native`: a native session's stream read into rows and states (ADR 0165), and `stream`:
//!   its process's output read on threads of its own and handed on in batches.
//! - `driver`: the backends a native session can run on, each one's lines read and written
//!   (ADR 0341).
//! - `oneshot`: a one-shot `claude -p`, for a space's names and a dictation's fix.
//! - `usage_view`: `*usage*`'s text, the plan's usage a `get_usage` answer says, and
//!   `usage_probe`: the question asked of a `claude` started for it alone (ADR 0208).
//! - `past`: a native session's earlier turns read from its transcript at its start (ADR
//!   0165, step 5).
//! - `ringing` and `tone`: when the sound for what waits plays, and the sound itself, computed (ADR
//!   0358).
//! - `unanswered`: when the person is told of what waits and is out of their sight (ADR 0121).
//! - `waits`: which of what waits for the person `C-c C-j` goes to next (ADR 0315).
//! - `wake`: when a worker's turn ends, the note oso writes to its space's orchestrator, and
//!   when it goes (ADR 0302).
//! - `report`: a worker's report, its limits, and what its orchestrator reads of it (ADR 0352).
//! - `reports`: the file each is kept in.
//! - `tells`: what a session tells the person, who may, how often, and what nobody has seen (ADR 0393).
//! - `paths`: whether a path a session named is on another computer, and where it leads,
//!   link by link (ADR 0198); `sent_files`: the files a `SendUserFile` call sends the person,
//!   checked and read on a thread of its own (ADR 0318).

pub mod adopt;
pub mod attention;
pub mod bridge;
pub mod command;
pub mod driver;
pub mod engine;
pub mod explain;
pub mod history;
pub mod hosted;
#[cfg(unix)]
pub mod hosts;
pub mod identity;
pub mod images;
pub mod launch;
pub mod list;
pub mod messages;
pub mod moving;
pub mod native;
pub mod oneshot;
pub mod past;
pub mod paths;
pub mod prompt_history;
pub mod ran;
pub mod recap;
pub mod record;
pub mod registry;
pub mod registry_look;
pub mod report;
pub mod reports;
pub mod ringing;
pub mod rules;
pub mod screen;
pub mod send;
pub mod sent_files;
pub mod settings;
pub mod spaces;
pub mod spinner;
pub mod start;
pub mod state;
pub mod stream;
pub mod tells;
pub mod tidy;
pub mod titles;
pub mod tone;
pub mod tools;
pub mod transcripts;
pub mod unanswered;
pub mod usage_probe;
pub mod usage_view;
pub mod waits;
pub mod wake;
pub mod width;
pub mod worker;
pub mod worktree;

#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod screens_tests;
#[cfg(all(test, unix))]
mod test_repo;
