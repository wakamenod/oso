# 0200. A native session's finished turns fold to one line

- Status: Accepted (the author, 2026-11-29); "A message from another session, as amended" (2026-11-30)
- Date: 2026-11-29

## Context

A native session's transcript ([ADR 0165](0165-native-claude-sessions-the-route.md)) shows every
row of every turn: thinking, each tool call, the text between them, then the last reply and the
turn's result. A long conversation is mostly tool rows, and the person reads it for what they
asked and what Claude answered. Orca's chat shows each step as a faint line while a turn runs, and
folds them into "Worked for 4s" once it ends, with the answer under it. The author wants the same:
once a turn ends, all that it did between the person's message and its last reply is one line,
and only the reply shows as it is.

## Decision

- **What folds:** once a turn ends, its rows between the message that started it and its last
  reply of the session's own: thinking, tool calls, a failed or denied one, an `AskUserQuestion`
  with its answer, a change, the text in between, a subagent's rows, notes, and calls an interrupt
  left after the reply. Nothing among them stays in sight (the author: "どれもターンが終わったら表示しなくて良い").
  The person's message, the brief an agent started the session with, a message from claude.ai or
  another session, a compaction, the last reply and the turn's result line stay. A turn with
  nothing else does not fold; nor does one where a call waits for the person, and a folded turn
  whose call comes to wait opens. A message from another session starts a turn, also one that
  comes while a turn runs, which splits it there ("A message from another session, as amended").
- **When:** live, with the turn's `result`, an interrupted or failed one too; while it runs, each
  row shows as before. An earlier turn read from the transcript (step 5), on a start, a resume or
  after `oso-restart`, folds once the next turn's message is read, the last once all are. A turn
  whose process ended before its result stays open, so what happened shows.
- **The line:** `▸ Worked 2 min 14 s · 7 tools (Bash 3, SendMessage 2, AskUserQuestion 1,
  worktree_remove 1)`, `▾` once opened, all in the dim face, with no theme face of its own (the
  author's choice). The time is the result's `duration_ms` live, written as the footer and
  thinking write it; for an earlier turn, from its first line's `timestamp` to its newest line's,
  as no `result` is kept and `turn_duration` lines come only from the TUI's turns (measured on a
  136 MB transcript: 1261, none from `sdk-cli`). The calls counted are the turn's own, a subagent's
  being in its call's, by their tool's name without an MCP server's `mcp__SERVER__`, the most first,
  as many as fit the window's width and then `…`, at most 32 names kept. With no call, `▸ Worked
  4.2 s`; with no time, no time.
- **Where:** no row is added or moved, so every row keeps its place for the session's life. A
  folded row draws nothing, and the line ends the row before the folded ones: the turn's message,
  or the last turn's result for a turn no message started, as a background task's end. A reply is
  never that row, so a reply's Markdown runs still lie where they were. A row that changes under a
  folded turn, as a late result, draws nothing still. Only oso's marks stand in the line's first
  column; the fuzz target holds it.
- **Keys:** `TAB` on the line opens the turn, its rows as each was folded or open, and closes it
  again. `C-u TAB` (`native-session-toggle` with a prefix) opens every folded turn, or with none
  folded folds them all, and keeps point on its row, or on the line of the turn that folded it.
  `]`/`[` stop on a folded turn's line and skip its rows, and on the tool rows of an open turn.
  `n`/`p` are as they were: no message folds (and they stop at a message from another session,
  "as amended"). `RET` on the line says that `TAB` opens the turn;
  [ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md)'s `native-session-visit`
  finds no reply there.
- **Search:** `C-s` and the other searches do not look into a folded turn, as into a folded row
  now: its text is not in the buffer (the author's choice). `C-u TAB` opens them all to search.
- **Agents:** none: the transcript stays withheld from them, as every native transcript is.
- **Drawing:** a turn that folds or opens is drawn in one change of the buffer for each run of
  rows that changed one after another (`Placed::put_run`), not one per row. Measured (release,
  this Mac, other builds running; 500 turns of 21 rows, 10,500 rows): a turn's fold at its result
  16 µs; `C-u TAB` over 9,500 rows 12 ms to open and 12 to 13 ms to fold; one turn opened 41 µs. An
  earlier turn is folded before it is drawn, so reading the transcript draws less than before.
- **Public item:** `oso_core::editor::NativeAction::Toggle` becomes `Toggle { all: bool }` (the
  author's approval of 2026-11-29). No theme face, no new command.

## Changes to accepted ADRs

- **ADR 0165, "The rows' look, as built":** what a turn's rows look like holds while it runs and
  once the person opens it; once it ends, it folds as above. "A turn's result follows its turn at
  once" holds of what shows.
- **ADR 0165, part 1b-2b's keys:** `TAB` on a finished turn's line opens or folds the turn, and
  `C-u TAB` every turn; `]`/`[` stop on a folded turn's line.
- **ADR 0165, part 1a and Q5-3 ("Whose words"), as amended 2026-11-30:** a message from another
  session is not a note but a row of its own, live and read from the transcript, as below.
- **ADR 0165, step 5 ("Attachments … never decoded"), as amended 2026-11-30 (the author's own
  choice):** of an attachment queued from another session, its `origin` and `source_uuid` are
  decoded, nothing else.

## A message from another session, as amended

Amended on 2026-11-30: the author's (a) on Q1 to Q7, through the space's orchestrator; the
exception to ADR 0165 step 5 below is the author's own choice, asked on a card (2026-11-30). A message
another session sent with `SendMessage` showed, read after a resume or `oso-restart`, as the CLI
hands it to the model: its wrapper `<cross-session-message from=… from-name=…>` and the warning
after it too. Live it did not show at all: the stream marks it `isSynthetic`, which the rows
passed over, so what its turn did folded to a line that ended the turn before, as if it went on.

- **What one is:** a line whose own `origin` the CLI writes as `{"kind": "peer", "name": …,
  "body": …}` (measured, CLI 2.1.332). Live, a replayed `user` line of the session's own (no
  `parent_tool_use_id`) with that origin, `isSynthetic` or not, and not of tool results. In the
  transcript, a user line whose `turnOrigin` or `origin`'s `kind` is `peer`, as before, and an
  `attachment` whose `type` is `queued_command`, `commandMode` `prompt` and `origin` a `peer`
  one, as the CLI keeps one that came while a turn ran. A message's text is never what makes
  one: the same words in a tool's result, a file, a reply or the person's own message are
  theirs, and start no turn.
- **What it says:** the origin's `body`, without the wrapper and the warning the CLI adds for the
  model. With none, the text with the wrapper taken off where it has exactly the CLI's form,
  else the text whole. Its `name` is the one the sending session gave itself: a label, cut to 48
  cells, shown as it is whether or not the CLI says it verified the sender (`verifiedLocal`,
  Q7); with none, `another session`.
- **Its row:** folded as it comes, `▸ Message from NAME · FIRST SENTENCE…`, the first sentence as
  a recap's (ADR 0165, part 3f), escaped as `*Messages*` is and cut to the window's width, or
  left out where the heading leaves no room. `TAB` opens it: `▾ Message from NAME`, then its
  words three columns in on an agent's brief's band, in `SessionBrief` (Q2). The name is in `SessionBriefMark`, the rest of the line dim (Q1); no line
  of it starts as oso's marks or the person's do. `n`/`p` stop at it, as at a brief (Q6).
- **A turn's start:** it starts a turn as the person's message does: the turn's last reply stays
  and its calls fold the same way. One that came while a turn ran splits the turn there (Q3):
  with the turn's result, the rows before it fold to their own line, and the rows after it to
  its row's line. Live, a split turn's lines say no time (Q4): the result's `duration_ms` is the
  whole turn's, and a replay's `timestamp` is when the message was sent, 33 s before it came into
  the turn in one measured; a turn of which only one part folds says the whole turn's. Read from
  the transcript, each part's time is by its lines' `timestamp`s as above, a queued message's
  part from the newest line written before it.
- **What is decoded of an attachment (Q5):** its `type`, `commandMode` and `origin`'s `kind` are
  placed by brackets and quotes and compared as the CLI writes them, again before it is read; of
  such a one only the `origin`, its `source_uuid` and the line's `uuid` are decoded, never its
  `prompt`, and no other attachment is. Live, the rows keep the id its replay had, which the
  transcript gives only as that `source_uuid` (measured): so a later start finds it there (part
  5b). A line the transcript marks as another session's that holds tool results is read as
  results. Placing a 151 MB transcript with 394 of them took as long as before: about 0.5 s
  either way, debug build, three runs each.
- **Agents:** none: the transcript stays withheld from them.
- **Public items:** none. The faces are the brief's.

## Consequences

- A finished turn is a few lines: its message, its line, its reply and its result.
- A failure, a denial or an answered question of a finished turn shows only once the turn is
  opened; its line does not count them.
- What a folded turn says cannot be found with `C-s` until it is opened.
- Which turns the person opened is not kept across a restart: every earlier turn is read folded.

## Alternatives considered

- **Keep failures, questions and changes in sight:** the author chose to fold them all.
- **A row of its own for the line:** an inserted row moves every later row's index, which the
  calls, widths and Markdown runs are kept by.
- **The line at the start of the turn's first folded row:** that row may be a reply, whose
  Markdown runs are laid from its first line.
- **Search into folded turns,** opening the one a match is in: a walk of every folded row for each
  search; left out.
- **`2m14s`** as the author's example wrote it: the footer's and thinking's `2 min 14 s` was kept.
- **A theme face of its own** for the line: the dim face, as `▸ Thinking`.
