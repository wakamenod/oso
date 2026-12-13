# 0248. A draft in a terminal session's input box asks on removal

- Status: Accepted, amended by 0315 (the question opens when the person goes to it; `C-g` leaves it waiting)
- Date: 2026-12-07

## Context

On 2026-12-07 an orchestrator's `worktree_remove` was refused with "session "X" of space "S" is
in that worktree and has text in its input box". The session waited in Claude Code's terminal UI
with an empty input box. Once the person stopped it, the next try was refused the same way
because of another waiting terminal session in the same worktree. Waiting native sessions were
no problem.

### Why an empty box read as a draft

oso reads a terminal session's input box from the screen the UI holds
(`sessions::send::input_box`, [ADR 0163](0163-reviews-in-a-space.md)). It reads text only. A
box reads as empty when it holds the prompt sign alone or the new session's `Try "…"` hint; any
other text after the sign reads as held. `space_close` ([ADR 0219](0219-agents-close-spaces.md))
and a removal of another space's session ([ADR
0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md)) refuse a
settled session whose box reads as held.

Claude Code 2.1.337 guesses the next prompt once a turn ends (its "prompt suggestions", on by
default) and shows the guess as the empty box's placeholder, which Tab takes. Plugins may rewrite
the placeholder too. Its code draws a placeholder faint (SGR 2). Where the cursor stands, the
first character is inverse (SGR 7) and not faint. A capture of the same function's placeholder
in `/add-dir`'s input, from a pty with a scratch configuration and no login, read
`ESC[7m.ESC[27m ESC[2m./other-project`. Text the person types is drawn plain. The cursor is an
inverse cell after it, or on one of its characters. So a waiting session's box showed `❯ <the
guess>`, which read as a draft. A native session has no terminal grid, so it never read as
holding a draft. Its composer is oso's own buffer and is kept when the session stops ([ADR
0165](0165-native-claude-sessions-the-route.md)), so a stop loses nothing there.

### What else was found

- A removal stops the settled sessions of the caller's own space in the worktree without
  looking at their input boxes. An orchestrator that removed its own worker's worktree lost the
  person's draft in that worker's box with no word.
- The UI's rows are the view's. A terminal scrolled back shows its history, so its input box is
  not read at all.
- An agent's `state` gives the label of every question the agent caused. A question that quoted
  a draft would hand it to the agent.

The author chose on 2026-12-07, through the space's orchestrator: an empty box with a placeholder
is no draft; a real draft no longer refuses a removal but is shown to the person, who decides; a
draft lost unasked is worse than a refusal.

## Decision

1. **The input box is read with each character's ink.** The terminal grid gives each row's text
   with each character's style, in the pass that reads its text (`Grid::row_texts_styled`). A
   box whose text reads as held reads as **empty** when every character after the sign and its
   space that is not blank is faint, but the first, which may be the cursor (inverse, not
   faint) with a faint character right after it, on any of the box's rows; and at least one is
   faint (`sessions::send::input_box_drawn`). Anything else reads as held, as before: a single
   plain character among faint ones, an inverse one elsewhere, or a screen read without inks.
   Every reading of the box uses this rule: a review's question
   ([ADR 0163](0163-reviews-in-a-space.md)), the `/add-dir` offer
   ([ADR 0185](0185-an-added-repository-is-given-to-the-orchestrator-without-asking.md)),
   `space_close` and `worktree_remove`.
2. **A draft is the box's text as the screen shows it** (`sessions::send::box_draft`): its rows,
   the sign and the one space after it taken off the first, the box's two-space indent off the
   others, each without its trailing blanks, and no blank rows at the end. A pasted reference
   (`[Pasted text #1 +12 lines]`) is quoted as it is shown.
3. **`worktree_remove` asks the person about drafts instead of refusing.** Every settled
   terminal session in the worktree is looked at, of the caller's space or another. Each whose
   box holds a draft makes the removal ask, merged or not, as a session of another space does
   ([ADR 0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md)).
   It is the same single question as the one about the branch and the sessions of other
   spaces, asked every time, whatever the configuration, from the window only, never through
   `session_answer`. A session that starts, works or needs input still refuses, as before.
   - **The words:** after the sessions of other spaces and before the branch's words, each
     session with a draft is named with its space, and the first row of its draft is quoted,
     cut with `…` past 60 characters, with the count of rows after it: "Session "X" of space
     "S" has text in its input box, which the removal loses: "fix the tests" and 2 more
     rows". At most five are named, then "so do N more sessions".
   - **Text only:** a quote escapes its quotes and backslashes and writes invisible, control
     and bidirectional characters as `\u{…}` (`git::printable`). Other characters, Japanese
     among them, are shown as they are.
   - **The short form,** for a frame that would cut the label, counts the drafts before any
     name: "1 session has text in its input box, which the removal loses: ? shows it."
   - **`?`** shows every session with a draft, each with up to six rows of 200 characters, and
     "(cut: N more rows)" past them. `*Agent request*` is withheld from agents, as before.
   - **The label is withheld from agents.** A prompt's label can be marked withheld
     (`Editor::withhold_prompt_label_from_agents`, `Prompt::label_withheld_from_agents`). The
     agent channel's `state` then lists that prompt with its kind and `by: "agent"`, plus
     `label_withheld: true` in place of `label`. The removal's question is marked withheld
     when it quotes a draft, as it opens, before anything reads the state. Any other prompt
     whose label quotes what no agent may read can use the same mark.
   - **`n`, `C-g` or no answer** refuse as before: "the person refused it", and the same call
     is refused for a minute.
   - **After `y`,** the drafts are read again before the job and as the app clears the
     worktree. If a box holds text other than what the question showed, or a box the question
     did not show holds text, the removal is called off with "the text in a session's input
     box in that worktree changed since the person was asked: run worktree_remove again". A box
     emptied since loses nothing. The same check calls off a removal that asked nothing when a
     draft was typed after the call.
   - **The agent's reply** never holds a draft's text. A removal adds `"drafts": N`, the number
     of drafts the person was shown, and `"asked": true` whenever the person was asked, about
     the branch, the sessions of other spaces or the drafts. The agent log says only "a
     session's input box holds text".
   - **`worktree_list`** gives such a worktree `asks_person: true` and `kept_because` "1
     session in it has text in its input box: worktree_remove asks the person", counting the
     drafts, never quoting them.
4. **`space_close` still refuses a session whose box holds a draft,** with the reading of point
   1, so a suggestion no longer keeps a space open. It asks no one (ADR 0219), and a close of
   the caller's own space happens once its turn ends, when no call is left to answer. A question
   there would need a new kind of question and a deferred one; it was not wanted.
5. **A terminal scrolled back is not read.** A settled session whose terminal's view is
   scrolled back refuses `space_close` and `worktree_remove` alike: "session "X" … is scrolled
   back, so oso cannot read its input box". The person scrolls it to the bottom and the agent
   tries again.

## Changes to accepted ADRs

- **[ADR 0221](0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md),
  "Still refused, naming the session and its space"** listed "holding text in its input box
  (which a stop would lose)" as a refusal. Now such a session is asked about, with its draft
  quoted (point 3). A session scrolled back is refused (point 5). Its `worktree_remove`
  description "that session must not be working, need input or hold a draft" now says that a
  draft in any session's input box asks the person too, and that the reply's `drafts` counts
  them. Its `worktree_list` words count drafts beside the sessions of other spaces.
- **[ADR 0220](0220-removing-an-unmerged-worktree-asks-the-person.md), "The question"**: the
  removal's single question also names the drafts, after the sessions of other spaces and
  before the branch's words. The reply's `"asked": true` now covers a question about the
  sessions of other spaces or the drafts as well as the branch, and the reply adds `drafts`.
- **[ADR 0219](0219-agents-close-spaces.md), "What keeps the space open"**: "one whose
  terminal's input box holds text" is read as point 1 reads it, so a faint placeholder is no
  text. A session whose terminal is scrolled back keeps the space open (point 5).
- **[ADR 0163](0163-reviews-in-a-space.md), the input box's rule ("Empty (`❯` alone or its
  `Try "…"` hint, whole or cut)")**: a box whose only text is a faint placeholder, with the
  cursor on its first character or not, also reads as empty (point 1). So does the
  `/add-dir` offer's wait for an empty box (ADR 0185).

## Consequences

- A waiting terminal session no longer keeps a worktree or a space because Claude Code shows a
  suggestion in its empty box.
- A draft is never lost to an agent's removal unasked, in the caller's space or another: the
  person reads it and decides. Before, the caller's own space's drafts were lost with no word.
- An agent learns only that the person was asked, how many drafts they were shown, and the
  answer. The draft is in the window, in a label `state` withholds and in `?`'s withheld buffer.
- Should Claude Code draw its placeholder without SGR 2 (no colour, `NO_COLOR`, or a grey
  colour in place of faint), the box reads as held again: a question or a refusal, never a lost
  draft.
- A placeholder of one character with the cursor on it reads as a draft, as it cannot be told
  from a typed one.
- A draft wrapped anew by a resize between the question and `y` reads as changed, and the
  removal is called off: the agent asks again.

## Alternatives considered

- **Read Claude Code's own state.** No file or stream oso reads gives the input box's text; the
  registry entry gives a status only.
- **Turn prompt suggestions off in hosted sessions** (`promptSuggestionEnabled`,
  `CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION`). It changes the person's terminal UI and misses a
  plugin's placeholder. Not wanted.
- **Treat every faint character as no text, and every inverse one as the cursor.** A draft with
  faint text after it (a completion's ghost), or a one-character draft under the cursor, would
  read as empty and be lost. The rule takes only the placeholder's exact shape.
- **Quote the draft only behind `?`.** It keeps the label free of it, with no new mark, but the
  author wanted the question itself to quote the draft.
- **Ask in `space_close` too.** See point 4.
