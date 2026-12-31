# 0221. Removing a worktree that holds another space's session asks the person

- Status: Accepted, amended by 0222, 0248 and 0315 (as 0220); "Every caller's own space, as amended" (2026-12-03); "A caller in no space, as amended" (2026-12-31)
- Date: 2026-12-03

## Context

A space's orchestrator's `worktree_remove` refuses any worktree that holds a session of
another space, stopped and archived ones included: "a session outside your space is in that
worktree" ([ADR 0121](0121-agent-sessions-and-spaces.md), "Removal archives its sessions, as
amended"; [ADR 0136](0136-issue-spaces.md), step 4, *Worktrees*). A worktree the person made in
one space, whose finished session they later handed to another space's orchestrator, then stays
until the person removes it themselves, though nothing in it needs keeping.

[ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md) made a branch not merged a
question to the person instead of a refusal. The author chose, through the coordinator on
2026-12-03, the same for another space's session: the person decides.

## Decision

The coordinator gave these rules on 2026-12-03.

### The question

- **When it asks:** an orchestrator's `worktree_remove` of a worktree that holds sessions of
  other spaces, once each of them is settled and every other check holds. It asks whether the
  branch is merged or not; a branch not merged adds ADR 0220's words to the same question. The
  question is ADR 0220's in every other way: asked every time, whatever the configuration, only
  from the window, never through `session_answer`; `n` or `C-g` refuses the same call for a
  minute; `y` starts the removal and its reply has `"asked": true`.
- **The words:** each session of another space is named with its space and what `y` does to it,
  at most five, then how many more; then the branch's words if it is not merged: "let session
  "C" remove worktree "P", keeping its branch? Session "X" of space "S" is in it and will be
  stopped and archived. Branch "B" has N commits not merged into "origin/main"."
  - One that runs, settled (idle, done or ready for review): "is in it and will be stopped and
    archived".
  - One stopped or failed: "is in it, stopped, and will be archived", as a removal archives
    every session whose directory it took (ADR 0121, "Removal archives its sessions, as
    amended").
  - One archived already: "is in it, archived, and loses its directory"; nothing else of it
    changes.
  - A session in no space is named "in no space".
  - `?` adds that their spaces stay open and forget the worktree.
- **A question too long for the frame:** names, a path and a branch an agent chose can each
  take 80 characters, so the label could be cut with `…` before the branch's words or a later
  session's fate. When the frame would cut it (`Editor::agent_question_fits`, [ADR
  0206](0206-a-browser-in-a-pane-through-cef.md)), the question asks a short form that says
  what goes first and names last, so that a cut loses names, never a consequence: "… keeping
  its branch? Its branch has 3 commits not merged into "origin/main". 2 sessions of other
  spaces are in it and end up archived, stopped first if they run: "X" of space "S", "Y" of
  space "T"." `?` shows the whole question. ADR 0220's question with no session of another
  space is unchanged: it already puts what `y` does before its names.
- **Still refused, naming the session and its space,** as `space_close` judges a session
  ([ADR 0219](0219-agents-close-spaces.md)): one starting, working or needing input, holding
  text in its input box (which a stop would lose), being stopped already, or whose process oso
  does not know: "session "X" of space "S" is in that worktree and has text in its input box".
  A background shell is check 4's, read by the job, whose refusal names the session.

### After `y`

- The call is judged again in full before the job, and again as the app clears the worktree
  just before git runs. A session of another space that the question did not name, or one now
  further along than it named (a stopped one resumed since would be stopped unasked), calls the
  removal off: "a session of another space is in that worktree that the person was not asked
  about: run worktree_remove again". The branch and its tip are checked as ADR 0220 says.
- The second judgment uses the caller's space as it was when the removal started, kept with the
  removal, not the caller's connection, which may be gone by then. A removal asked about nothing
  that finds such a session as it clears says the same, and its next call asks.
- **The other space is not otherwise touched.** It is not closed and not entered. Its record
  forgets the worktree, as every space's does when git removes one (`Spaces::forget_worktree`),
  and its sessions there are archived as the removal's own are. In `*Spaces*` the worktree's
  row goes from under that space and its sessions show under `Archived`, where `A` brings one
  back. A session's buffer stays where it was shown, read-only, as a stop leaves it.

### Listings and words for agents

- `worktree_list` from an orchestrator gives such a worktree `removable: false`, `asks_person:
  true` and `kept_because` "N sessions of other spaces are in it: worktree_remove asks the
  person", still counting them, not naming them.
- `worktree_remove`'s description says a space's orchestrator's removal of a worktree that
  holds a session of another space asks the person too, merged or not, and that such a session
  must not be working, need input or hold a draft.

### The person's command

`M-x worktree-remove` and `D` in `*Worktrees*` never looked at spaces: their checks stop and
archive the sessions of every space, as before. They are unchanged.

### As built

`sessions::worktree::jobs::Asked::Asking`, a third way to ask a removal's job, removes nothing
and reports what its checks found whatever the branch. The words are in
`sessions::tools::remove` (`Other`, `Fate`, `remove_question_short`); the judgment shares
`space_close`'s `App::close_standing`. All are inside the `oso` binary crate; no public item of
a library crate changes.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0121](0121-agent-sessions-and-spaces.md), "Removal archives its sessions, as amended":
  "An orchestrator's removal archives no session of another space: it is refused, as before,
  when one is in the worktree … and the refusal is checked again when the job asks the app to
  clear the worktree": it archives them only after the person's `y` to a question that names
  them; one the question did not name, as it is now, still calls the removal off at that second
  check. Waiting for the sessions an earlier oso remembered ("oso is still reading its
  sessions") is kept.
- ADR 0121, Q7, as [ADR 0136](0136-issue-spaces.md) applies it to orchestrators
  ("`worktree_list` names only the space's sessions in each worktree, and counts the others"):
  a refusal of `worktree_remove` names the session of another space that keeps the worktree,
  and its space, as `space_close` does. The listing still only counts them.
- ADR 0136, step 4, *Worktrees*: "`worktree_remove` from an orchestrator … refuses while a
  session of another space is in it": it asks the person, as above.
- [ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md), "The question" and "After
  `y`": an orchestrator's question about a branch not merged also names the sessions of other
  spaces in the worktree, and is asked in the short form above when the frame would cut it;
  its `y` is judged again as above.

## Consequences

- An orchestrator no longer leaves a finished worktree behind because a session of another
  space was once there; the person sees each such session and its space before `y`.
- An orchestrator learns from a refusal which session of which space keeps the worktree, and
  whether it is working or holds a draft, as `space_close` already tells any agent.
- A prompt injection's worst is a question to the person; another space is never closed by it,
  and what goes is the worktree's directory, never the branch or a conversation.

## Alternatives considered

- **Keep refusing (ADR 0121, Q7):** the author chose to decide themselves.
- **Ask in the other space's orchestrator instead:** it may not run, and the decision is the
  person's, not an agent's.
- **Leave the other space's sessions running and remove the worktree under them:** git would
  delete the directory of a live process; the stop and the archive are what the person's own
  removal does.

## Every caller's own space, as amended

Amended on 2026-12-03, with the author's choice through the coordinator. The question above was
for a space's orchestrator; a worker, a former orchestrator and a session in no space can call
`worktree_remove` too, on a worktree of their own repository that may hold sessions of other
spaces.

- **Whose sessions are "other":** for every hosted caller, a session whose space is not the
  caller's own, whatever the caller's part there. For a caller in no space, every session in a
  space. Sessions of the caller's own space, and for a caller in no space those in no space,
  are treated as before: check 4 judges them, and the removal stops the settled ones.
- Everything above holds for such a caller as for an orchestrator: the question and its short
  form, the refusals that name the session and its space, and the judgment after `y` by the
  caller's space kept with the removal.
- Every caller's removal waits until the sessions an earlier oso remembered are read ("oso is
  still reading its sessions: try again").
- `worktree_list` from any hosted session gives a worktree that holds a session outside its
  space `asks_person: true` and `removable: false`. Only an orchestrator's listing counts such
  sessions instead of naming them, as before.
- `worktree_remove`'s description says a removal of a worktree that holds a session outside the
  caller's space asks the person, merged or not.

## A caller in no space, as amended

Amended on 2026-12-31, the author's choice of that day. Sessions in no space have nothing to do
with each other, so one of them is no closer to such a caller than a session of a space is.

- **For a caller in no space, every session in the worktree is another's,** in a space or in none:
  the removal asks the person, naming it, "in no space" where it is in none, also one the
  caller started itself. This replaces "those
  in no space" under "Whose sessions are 'other'" above. A worktree the caller runs in is still
  refused.
- **`worktree_list` from such a caller** counts every session in a worktree but the caller's own.
- **Unchanged:** a caller in a space, and the question and its checks.
