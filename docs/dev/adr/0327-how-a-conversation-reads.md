# 0327. How a native session's conversation reads

- Status: Accepted (the author, 2026-12-20, from pictures of a draft):
  every choice as recommended. "The person's band, as amended" (the author, 2026-12-20), below. What
  shows scrolled up amended by ADR 0308's "The mark is an arrow alone, as amended" (2026-12-20). "A
  folded thought's first line, as amended" (the author, 2026-12-21), below. "The text's place, as
  amended" (the author, 2026-12-21), below. Amended by 0353 (2026-12-24): while a request waits, the row
  above the composer holds its keys
- Date: 2026-12-20

## Context

A native session's transcript shows everything, but the eye has to look for it:

- **The person's message** stands on a green band as wide as the window. Green is the colour of what
  went well and of added lines
  ([ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md)).
- **A tool's row** says its result after its target, so the results stand wherever the targets end.
- **While a turn runs** nothing says for how long, or how to stop it.
  [ADR 0304](0304-the-composers-top-edge-says-what-the-session-is-doing.md) decided that and was not
  built, and its place went: nothing is written on the composer's edge any more
  ([ADR 0308](0308-the-composer-floats-over-the-transcript.md), "One row under its text, as amended").
- **A turn's end** is at the window's right edge, far from the reply, and says again the time that the
  turn's line above says.
- **A line** is as long as the window is wide: over 200 cells in a wide one.

## Decision

### The person's message: a bar

- **A bar 3 points wide** stands at the left of every screen row of the message, its empty lines and
  the rows a line goes on in among them. It is in the text's colour. There is no band (one since "The
  person's band, as amended", below), and the words are in the text's colour and weight. A point
  follows the font's size, as in ADR 0326.
- **The bar is drawn in the place of `〉`,** which the buffer keeps: `〉` with the words right after it,
  and the message's other lines two columns in. So the words stand in line with a reply's. A copy of
  the message has the `〉`, and with `global-font-lock-mode` off it shows as it is, with no bar.
- **An agent's brief and an opened message from another session** have the bar in their violet, also
  with no band. A brief's `@` is under the bar as `〉` is.
- **A message being sent** has no bar: its `…` or `✗` stands in the first column, so nothing moves as
  the bar comes.

### A tool's row: name, result, target

```
▸ ≡ Read     48 lines   src/main.rs
▾ ✎ Edit     +3 −1      src/forecast/parser.rs
✗ $ Bash     error      cargo clippy --workspace
▸ * issues:comment      fixed
… $ Bash                cargo test --workspace
```

- **Three columns,** counted from the tool's name: the name has 9 cells, the result 11, and the target the
  rest. The target is not cut more than today and wraps. A longer name goes on into the result's
  column where that is empty; else it moves the rest of its own row, two cells apart.
- **The result's column** has one of `48 lines`, `+3 −1`, `error`, `denied`, `unfinished`, or nothing.
  An open edit says its counts there too, and no longer in a line of their own.
- **Longer words come after the target,** with ` · ` before them: why a call was denied, how one was
  approved, a running call's progress, `outside the project`, the counts of a row of several calls.
  The words ADR 0309 gives an agent's row belong here.
- **In a window under 60 cells** the parts are two cells apart, in the same order, with no columns.
- **A tool of an MCP server** is `server:tool`. A request and its card keep the whole name.

### While a turn runs, and as it ends

The blank row kept between the transcript's end and the composer (ADR 0308, "A row between the end
and the float, as amended") says what ADR 0304 put on the edge:

```
  ⠹ 1m 32s · Bash · C-c C-k stops
╭──────────────────────────────────────────────╮
│ › Write to Claude                            │
```

| State | Words |
|---|---|
| Starting | `starting…` |
| Interrupting | `interrupting…` |
| Compacting | `⠹ compacting 12s` |
| A request waits | none: its line is in the composer |
| A turn runs | `⠹ 1m 32s`, what runs, `steered, not read yet`, the stop key |
| The newest turn ended, until the next message | `done 42 s · $0.23`, `interrupted 12 s` or `failed 3.1 s` |
| Else | none |

- **They are drawn and are no text,** as ADR 0304 has them, in line with a reply's words. What runs,
  the mark's motion, the order in which a narrow row drops parts, and that agents see none of it are
  as ADR 0304 says.
- **The stop key says `stops`,** not `interrupts`: the composer's row says that of the key that also
  sends.
- **The price is that turn's own,** and is left out where it is not known. From one cent on it has two
  decimals; below, it is `under $0.01`.
- **The end stays after the process ends,** as the transcript then says it nowhere else (below).
- **Scrolled up,** the row holds text of the transcript, so nothing says it there, and the mark of the
  rows below is an arrow alone (ADR 0308, "The mark is an arrow alone, as amended"). The header says
  `working 3m` then (the author, 2026-12-20).
- **Where the composer does not float,** hidden by the person or by a short window, the header says
  `working 3m` too, in whole minutes.
  Amended 2026-12-30 (the author; ADR 0308, "Called and put away, as amended"): while the person hid the
  composer, the row stays, just above the footer. The header says it only in a window too short for the
  composer, or while scrolled back.

### A finished turn's line

- **`▸ Worked 42 s · 18:15 · 7 tools (Bash 3, Read 2, …)`.** After the time the turn took is when it
  ended, in local time. The date is before it, `12-19 18:15`, where the day is not that of the turn
  before; for the first turn shown, where it is not today.
- **A time has no tenths from 10 s on:** `4.2 s`, `42 s`, `2 min 14 s`.
- **The row at a turn's end** stands two columns in, no longer at the right edge, and says only what no
  other place does. With none of these it is blank:
  - how the turn failed, `✗ interrupted`, and `1 denied`;
  - the time and the clock, `42 s · 18:15`, where no `Worked` line says them: of an answer without
    tools, and of a turn that another session's message split. The newest turn's come as the next
    message does, as the row above the composer says its end until then.
- **No price** is in the transcript. The session's total is in the header.

### The width of the text

- **At most 100 cells,** at the left, the two a reply is indented by among them. The wrap's mark is in
  the cell after. A window of that width or less is as before.
- **It holds for all the transcript's text.** Bands and pictures keep their widths, and tables their own
  limit of 100 cells. Code wraps as in a narrow window.
- **The composer's float is as wide as the text,** from its left edge to the wrap's mark, and so is
  every row in it. **A request's line is written for that width,** so that how many of its rows were
  read stands inside the float, as its answers wait for that.
- **`[sessions] text_width`** takes 40 to 400 cells, or 0 for no limit. It applies at once.

## Changes to accepted ADRs

- **[ADR 0165](0165-native-claude-sessions-the-route.md):** "The rows' look, as built": a prompt's band
  and columns, a tool row's order, a turn's result at the right edge. "The rows' colours, as built": the
  green and violet bands and their columns. "Long lines, as built": the width. "Being sent, as built":
  its mark has two columns, not three.
- **[ADR 0186](0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md):** a call the orchestrator
  denied has "denied" in the result's column and "by" and its name after the target, not "denied: by".
- **[ADR 0200](0200-a-native-sessions-finished-turns-fold-to-one-line.md):**
  "The line" has the clock, and "the turn's result line" stays only with what the section above gives
  it.
- **[ADR 0304](0304-the-composers-top-edge-says-what-the-session-is-doing.md):** the place of the words,
  the words of a running turn, a waiting request's and the stop key's, and the end after the process
  ends.
- **[ADR 0308](0308-the-composer-floats-over-the-transcript.md):** "Its size", and what "A row between
  the end and the float" and "A mark of the rows below the view" show.
- **[ADR 0309](0309-subagent-calls-under-their-call-and-failed-calls-open.md):** the rows in its
  sketches have the columns above. What it decides holds.
- **[ADR 0100](0100-soft-wrap.md):** a wrap at a column is a transcript's too. Every other buffer wraps
  at its window's width.

## Pull requests

1. The width and its setting.
2. What the session is doing, as words: pure, with unit tests.
3. The message's bar.
4. The composer's width.
5. The row above the composer, its clock, the header's `working 3m`, the mark when scrolled up.
6. A finished turn's line and the row at its end.
7. A tool row's columns and the MCP names.

3 comes after ADR 0326's first; 4 and 5 after ADR 0308's "A request in the row, as amended".

## REVIEW.md gates

- **`just public-api`:** `oso-core` gets `Editor::session_text_width` and
  `Editor::set_session_text_width`.
- **The control socket** (dev builds only): `get-state`'s `composer` has the words as `doing`.
- **The agent channel:** nothing new. The words are drawn and withheld, as ADR 0304 says.
- **Not touched:** dependencies, `unsafe`, process spawning, file writing, the trust model.

## Verification

- **Unit tests:** each row of the table, the order parts drop in, the times, the dates; a tool row's
  columns with wide characters, long names and a narrow window; the request's line at the composer's
  width with every answer key and its count.
- **The fuzz targets** hold that only oso's marks stand in a line's first two columns, and that no text
  of Claude's or a tool's stands in the result's column in oso's face.
- **Scene tests:** the bar on wrapped rows, its glyph not drawn, a sideways scroll.
- **e2e:** the existing flows that read `〉`, a tool's row or a turn's line, and one that reads `doing`
  while a slow tool runs.

## Consequences

- The same conversation is taller in a wide window, and its right part is empty.
- A search for a tool row as it reads, `Read · a.rs`, finds nothing; the path finds it.
- The price of one turn shows only until the next message.
- What a person may search or copy does not change but for the spaces of a tool's row.

## Alternatives considered

- **The bar in the accent and the words bold:** the accent means the current row or a key, and bold
  Japanese is heavy. ADR 0165 keeps weight for what Claude writes.
- **The bar on a neutral band:** the line across the screen stays. Taken since, as wide as the text
  and not the screen ("The person's band, as amended").
- **Name, target, result:** a long command is cut, and the result stands far from its name.
- **The running turn's words in the composer's row:** a request and the send key's words need it.
- **A row at each turn's end, at the left:** it says the time twice, and takes a row a turn.
- **Code at 140 cells and prose at 100:** the wrap sees lines, not what they are. It would need a layer
  kept in step while a reply streams.
- **The first line of a folded thought:** Claude Code sends no text for one by default. Taken since,
  with the setting that has it send some ("A folded thought's first line, as amended").

## The person's band, as amended

The author, 2026-12-20, from the installed build: in a long conversation that scrolls fast, the person's
own messages were hard to find. A bar 3 points wide in the text's colour does not stand out from the
replies beside it.

- **A neutral band is behind the person's message,** and the bar stays at its left. It covers every
  screen row of the message, its empty lines and the rows a line goes on in among them, so that it is
  one block.
- **It is as wide as the text,** not the window: to `[sessions] text_width`, or to the window's edge if
  that is nearer, if there is no limit, or if long lines do not wrap.
- **It is in no hue,** as each hue in a transcript means something. It is apart from the current line's
  band, the region and a code block's ground in every theme. The current line's band is drawn over it,
  so that the row at point shows.
- **Only the person's own words have one.** An agent's brief and an opened message from another session
  keep the violet bar with no band. A message being sent has neither, as above: the band comes with the
  bar, once Claude Code has taken the message.
- **Verification:** the theme tests hold the band's contrast with the words and its distance from the
  fills above; a unit test holds its rows and its width.

## A folded thought's first line, as amended

The author, 2026-12-21, from pictures of a draft (look C of three, and question 3 (a)): a folded
thought said only `▸ Thinking · 12 s`, so what Claude was doing was hidden until it was opened.

- **A thought's row stands in the tool rows' columns:** its mark, two blank cells where a tool's badge
  is, `Thinking` in the name's column, its time in the result's, and, folded, the thought's first line
  in the target's: `▸   Thinking  12 s     The column is split by tabs…`. In a window under 60 cells
  they stand two cells apart, as a tool row's do. As amended by ADR 0355, a tool's icon and the blank after it
  take three cells, so a thought has three blanks there too, unless marks are text. The name and time are dim, as before; the words are
  in the face an opened thought's words have (`SessionThinking`), so Claude's words have a column of
  their own and never pass for oso's, in a script with no italic too. Open, the row has no words
  beside it, and the thought is under it as before.
- **The first line** is the first with words, cut to the window with `…`. A `#` heading's marks, a
  `- `, `* `, `+ ` or `> ` at its start and a `**…**` around all of it are left out; marks inside it
  stay as written, so code is never changed. Only the first 1024 bytes of a thought are read for it.
  Its control and reordering characters are escaped, as in a message from another session.
- **A thought with no text** has its name and time, `·   Thinking  773 ms`, and nothing opens (ADR
  0200).
- **While it streams** it is `…   Thinking` until its first line has ended, then that line: one more
  drawing a thought, not one a part.
- **A width change** draws it again as a tool row is drawn: it is fitted, so only the rows in view are
  drawn at once.
- **The text:** every native start asks the CLI for each thought's summary, with the documented setting
  `showThinkingSummaries` in its one `--settings` (ADR 0165, "What is blocked", which builds that
  object), not with an unlisted flag. One real call with the CLI 2.1.353 had its thought's text sent in
  its `thinking` block and in its parts. The summary costs nothing more: the thinking is billed alike,
  shown or not. A CLI that leaves the setting out sends no text, and each row is as for one with none.
- **Verification:** unit tests of the row at both widths, empty and open, of the first line's marks, of
  its limit and of its escape; the recorded session's snapshot; the start line's settings.

## The text's place, as amended

The author, 2026-12-21, from pictures of a draft (look D of five): in a window about 360 cells wide, a
conversation of 100 cells at the left leaves more than 250 empty cells at its right, and its header's
state stands far from its text.

- **At most 120 cells,** unless `[sessions] text_width` says otherwise. It still takes 40 to 400, or 0
  for no limit.
- **In the middle of a wider window.** Of the columns past the text and its wrap's mark, half are a
  margin at the left. The margin is the window's gutter, which a transcript has none of otherwise, so
  the text, what is drawn behind it, its pictures, the row above the composer and the arrow below the
  view all move with it, and a click in the margin is in no text. It shows nothing, and an agent's look
  at the screen has no margin in it.
- **`[sessions] text_align`** is `"centre"`, the default, or `"left"`, which keeps the text where it
  was. It applies at once.
- **No margin** in a window no wider than the text and its mark, for a transcript with no limit, or for
  one whose lines do not wrap: their text is at the left, as before.
- **The margin follows the window's width.** A resize or a split lays it out again at once, and
  `C-x x t` after its command.
- **The composer's float is over the text,** from its first column to its wrap's mark, as wide as at the
  left, and a request's line is written for that width. A hidden composer's pill stands at the right of
  the text, not of the window, at the left too.
- **The window's header is over the text's columns** while the text is centred: its pill at the text's
  first column, its right group ending at the wrap's mark. At the left, it spans the window, as before.
- **A change's bands, a request's title band and its body's tint are as wide as the text,** in either
  place, as the person's band is. They no longer reach the window's edge.
- **Tables keep their limit of 100 cells.** Code wraps at the text's width, as before.

**Changes to accepted ADRs:** this ADR's "The width of the text" (120 cells, and the place). ADR 0308,
"Its size": a centred host's float starts at its text, not its window's left edge. ADR 0300 and ADR
0314: a centred transcript's header spans its text, not its window. ADR 0182: a request's title band
and body tint end with the text. ADR 0112: a transcript's gutter is its margin, with no numbers.

**REVIEW.md gates:** `just public-api`: `oso-core` gets `Editor::session_text_centred` and
`Editor::set_session_text_centred`. The control socket and the agent channel get nothing new: the
margin is the gutter `get-state` already reports, and a screen read shows none. Dependencies, `unsafe`,
process spawning, file writing and the trust model are not touched.

**Verification:** unit tests of the setting and its default; of the margin at widths below, at and
past the limit, as the window and the setting change, for another buffer, with no limit and with no
wrapping; of the composer's float, centred and at the left, and the request's line inside it; of the
header's columns; and of a change's bands in both places. Pictures of the build at 360, 200 and 90
cells, in the dark and the light theme.

**Consequences:** in two windows side by side, each narrower than the text, a conversation is at the
left as before; in one wide window, its header's pill is not at the window's left edge. Its text
moves as the window is resized past the limit.
