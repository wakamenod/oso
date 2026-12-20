# 0200. A native session's finished turns fold to one line

- Status: Accepted (the author, 2026-11-29), amended by 0302, 0303, 0309, 0318, 0325 (several pictures as a grid) and 0327 (its line's clock, and the row at its end); "A message from another session, as amended" (2026-11-30); "A folded turn's pictures, as amended" (2026-12-13); "Every reply stays, as amended" (2026-12-16); "A tall picture, as amended" (2026-12-16); "A picture above the composer, as amended" (2026-12-20); "Thinking with no text" by 0327's "A folded thought's first line, as amended" (2026-12-21)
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

## A folded turn's pictures, as amended

Amended on 2026-12-13, the author's choice through the space's orchestrator. The author could
not see six mockups their orchestrator read for them: a `Read` of a picture showed its label and
thumbnail while the turn ran (ADR 0231, step 8), and the fold hid them with the call. Other
agents' UIs keep a picture the agent showed in the conversation without opening anything. The
author also found the thumbnails, at most 400 logical px tall, too small to read a screenshot or
a mockup with text.

- **What stays:** while a turn is folded, the pictures its own calls' results brought show under
  its line, in the order they came: each a label line, `image · NAME · SIZE` three columns in,
  with its picture in a block below, as under a call. A subagent's stay in its call's, as the
  agent itself did not show them. The person's own pictures were never folded.
- **How many:** at most six of the whole turn, then `… N more images`, where `RET` opens the
  turn, each call showing its own six. `RET` on a label opens the kept file in image-mode
  beside the session, as on a call's. `TAB` on a label opens the turn, as on its line.
- **Open:** an opened turn shows each picture under its call only, never twice.
- **Where:** still no row is added or moved: the labels are drawn after the line, at the end of
  the row before the turn's rows. The line's row keeps a copy of their labels, without bytes; a
  late result that brings pictures to a folded turn adds them, and its line's row is drawn again.
  `]`/`[` and `TAB` find the line above them.
- **When:** wherever a turn folds: live with its result, an earlier turn read from the
  transcript, and a turn carried over `oso-restart` once its result comes.
- **Size (amends ADR 0231, step 8b's fit):** every picture in a transcript, a call's, the
  person's or a folded turn's, shows a picture's pixel to a logical pixel, as a browser shows it,
  but at most as wide as the widest window's text past the label's column and as tall as that
  window's text but two lines, to scale. A 1x mockup on a 2x screen is drawn twice its pixels,
  its words at the size it was made for; a 2x screenshot reaches the window's width first. The
  400 logical px cap goes. Its pixels are still asked for at most at their own size (`Decode`'s
  `max_width` and `max_height`), and drawn enlarged; only pictures a frame shows are decoded,
  within `SHOWN_BUDGET`, as before. The fit is done again when the window's height changes too.
- **Keys:** none new. `C-c C-x C-v` turns every block off and on, the labels staying; `RET` on
  a label opens the picture in image-mode, whose zoom shows it larger.
- **Privacy:** nothing new is read or kept: these are the labels and the kept files the open
  turn showed. The transcript stays withheld from agents (ADR 0231, Q5); the dev socket's rows
  give the labels, as before. A picture taken while a turn ran stays in sight once it ends.
- **Cost:** no work per frame. Drawing a folded turn's line draws at most six labels more. The
  thumbnails' fit walks one more row of labels for each folded turn with pictures, when it runs;
  their sizes were read before, for every kept picture. A picture as large as a window costs
  more pixels than a 400 px one, but only while shown. Checked in a dev build's 800×600 window at
  a scale of 1, a 2880×1800 screenshot and an 800×500 mockup each fitted to 742×464, 1.4 MB of
  pixels each, where the 400 px cap gave 640×400, 1.0 MB. At the largest, a window's worth on a
  2x screen, about 2770×1736, 19 MB, of which a screen shows one or two, within `SHOWN_BUDGET`'s
  256 MiB; the 400 px cap gave 1280×800, 4 MB.
- **A thumbnail shown again:** one scrolled back into view whose pixels the cache gave stayed
  empty until the next frame, as no answer asked for one; a frame is drawn for them now (found
  in the check above; it was so before this amendment too).
- **Public items:** none. The e2e flow `native/pictures.rs` ends the turn and finds the
  `Read`'s label and block under the folded line; its blocks are the picture's height times the
  scale.

### Changes to accepted ADRs

- **This ADR's "What folds" and "Where":** a folded turn's own calls' pictures stay in sight
  under its line, as above.
- **ADR 0231, "What shows", "How many", "Unfolding" and step 8b's "Fit":** a call's six and its
  `… N more images` hold while its turn runs or is open; folded, the turn shows six of all its
  calls'. The 400 logical px cap is replaced by the size above.

## Every reply stays, as amended

Amended on 2026-12-16, the author's choice through the space's orchestrator. A reply that came
before a later call folded with the calls: in a turn of the author's, the answer to their
message, with its numbered plan, was hidden, and only the one line after a build's call showed.
Opened, the hidden reply stood two columns in under `▸ Thinking · 773 ms`, as every reply does,
so it read as the folded thinking's lines ("the conversation gets caught up in Thinking").
It happened only in a turn with a reply before a later call, and looked so only when thinking
came just before that reply.

- **What folds:** a folded turn keeps every reply of the session's own in sight, each where it
  came, in their order; what it folds into its line is the rest: thinking, tool calls, a subagent's
  rows, notes, and calls an interrupt left after the last reply. A reply with no text but spaces,
  and a subagent's, fold as before. A turn of nothing but replies does not fold.
- **Where:** as before, no row is added or moved, and the line ends the row before the turn's rows:
  a reply the turn starts with stands under the line, the rest after it. `TAB` on the line opens
  the folded rows between the replies, `]`/`[` skip them, and `RET` on a reply opens what it
  writes, folded or not.
- **Thinking with no text:** the CLI sends a signature and no text by default, so such a row has
  nothing to open. It is `· Thinking · 773 ms`, `·` as a call's with nothing to open, not `▸`,
  and `TAB` on it says the row does not fold. Thinking with text is `▸`/`▾` as before. As amended
  (2026-12-21, ADR 0327): every native start asks for thoughts' summaries, so a thought has text
  unless the CLI sends none, and the row stands in the tool rows' columns: `·   Thinking  773 ms`.
- **Cost:** a turn keeps the rows of its replies, sorted, and its fold and its opening walk its
  rows as before. No work per frame. A reply between folded rows ends their run, so each run is a
  change of the buffer of its own ("Drawing"). Measured (release, this Mac): `C-u TAB` over 500
  turns of 9 replies between 10 calls each, 10,500 rows, 57 ms to open and 62 ms to fold; the same
  turns with no reply but the last, 6,000 rows, 13 and 10 ms; so about 0.1 ms for one such turn.
- **Public items:** none. The e2e flow `sessions/native.rs` finds the reply before the call in sight
  once the turn folds.

### Changes to accepted ADRs

- **This ADR's "What folds", "A turn's start" and Consequences:** every reply of the turn stays,
  not the last only; a finished turn is its message, its line, its replies and its result.
- **ADR 0165, "The rows' look, as built":** thinking with no text is `· Thinking · 4.2 s`.

## A tall picture, as amended

Amended on 2026-12-16, the author's choice through the space's orchestrator. A tall picture of
high resolution, such as a 600×3000 page, filled the whole transcript but two lines, as "A folded
turn's pictures" lets every picture be as tall as its window's text but two lines: a narrow strip
that pushed the conversation out of sight, and that no one reads at that size anyway.

- **Size (amends "A folded turn's pictures", Size):** a picture `w` by `h` pixels may be as tall
  as `min(R−2L, max(0.4·R, (R−2L)·w/h))`, where `R` is the height of the widest window's text that
  shows the transcript and `L` a line's. A picture as wide as it is tall or wider keeps `R−2L`, so
  screenshots and mockups show as before. One taller than it is wide is held lower by its width
  over its height, but may always be two fifths of the window's text tall; there is no step at the
  square. Everything else holds: to scale, a picture's pixel to a logical pixel at most, as wide as
  the window's text past the label's column at most, and fitted again before the next frame when
  that window's width or height, the cell or the scale changes.
- **Examples:** in a 2x screen's text 1400 by 1700 device pixels, a line 40 (`R−2L` 1620): a
  600×3000 page shows at 136×680 (was 324×1620), an 800×1600 phone's screen at 405×810 (was
  810×1620), a 1000×1200 picture at 1125×1350 (was 1320×1584); a 3000×600 strip and a 2880×1800
  screenshot as before.
- **Full size:** as before, `RET` on its label opens the kept file in image-mode beside the
  session; a click on its block puts point on the label (ADR 0246), so a click and `RET` open it.
  No keys are new.
- **Cost:** one multiplication more in each fit; nothing per frame. A tall picture's pixels are
  fewer than before.
- **Public items:** none. The e2e flow `native/pictures.rs` shows a 64×37 picture, which is as
  before.
- **Not chosen:** one cap for every picture, half the window's text, which is simpler but shrinks
  a landscape screenshot in a tall window that spans the screen, against the size chosen on
  2026-12-13; and half the window for any picture taller than wide, a step at the square, where a
  picture one pixel taller than wide shows at half the height.

### Changes to accepted ADRs

- **This ADR's "A folded turn's pictures, as amended", Size, and ADR 0231's step 8b "Fit":** a
  picture taller than it is wide is held to the height above.

## A picture above the composer, as amended

Amended on 2026-12-20, the author's choice. A picture may be as tall as its window's text but two
lines. Since ADR 0308 the composer floats over the last of those rows, so a picture at that height
came with its top out of view already, and nothing showed all of it at once.

- **Size (amends "A folded turn's pictures" and "A tall picture", Size):** `R` in both is now the
  height of the widest window's text **above the composer with an empty draft**: less its float's
  rows, which are the draft's, the footer's and its two edges, and less the row the view keeps blank
  above it (ADR 0308, `ABOVE_END`). A picture is at most `R−2L` tall: the two lines are its label and
  the transcript's empty last row. So a picture just come shows whole above the composer, with its
  label.
- **A longer draft changes no picture's size.** While the view follows the end, a picture's top goes
  out of view by the rows the float grows; in a view scrolled back, the float may cover a picture's
  end. Nor does hiding the composer change a size, nor selecting another window on the same session,
  which the float then goes to. Pictures that were fitted again as one types would move the whole
  conversation at each new line. What takes rows from the window's text still changes a size, as
  before: a to-do strip that comes or goes, which a long draft in a window of fewer than 17 rows or
  so does too.
- **A window too short for the float** (ADR 0308, fewer than 4 rows above it) has no float, and `R` is
  its whole text.
- **Several pictures (ADR 0325):** a row that grows is held to the same height. Its 14 lines are less
  than that in all but a short window.
- **Everything else holds:** to scale, at most a picture's pixel to a logical pixel and the window's
  width past the label's column, and fitted again when the window's width or height, the cell or the
  scale changes.
- **Cost:** one subtraction in each fit; nothing per frame. Pictures take fewer pixels than before.
- **Public items:** `Editor::empty_composer_rows` in `oso-core`, the rows to leave out.
- **Tests:** the rows left out are the float's and the blank one in a window of each height, and stay
  with a draft of ten lines, with the composer hidden, and in a second window; the room pictures are fitted to ends
  above the composer and stays as the draft grows.

### Changes to accepted ADRs

- **This ADR's two sections on size, and ADR 0231's step 8b "Fit":** "that window's text" is that text
  above the composer with an empty draft.
- **ADR 0325, "Never larger than a picture":** the height a grown row is held to is this one.

### Alternatives considered

- **The room above the composer as it is:** every line of a draft would resize every picture.
- **The picture as tall as before, with the view starting at its label:** the end stays covered, and
  the newest row would not be in view.

## Consequences

- A finished turn is a few lines: its message, its line, its reply and its result.
- A failure, a denial or an answered question of a finished turn shows only once the turn is
  opened; its line does not count them.
- What a folded turn says cannot be found with `C-s` until it is opened, but the pictures it
  brought are in sight (as amended 2026-12-13).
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
