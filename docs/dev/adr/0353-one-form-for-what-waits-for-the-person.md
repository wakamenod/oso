# 0353. One form for what waits for the person

- Status: Accepted (the author, 2026-12-24, through the orchestrator), with the answers below. The steps of
  "Order" are built (steps 1 and 2 on 2026-12-24, steps 3 to 7 on 2026-12-25).
  "What does not change" amended by 0315's "A going takes no wait, as amended" (2026-12-25): the 500 ms of reading
  and the quiet waits after a going. Answer 6 amended by "What approves a plan, as amended" (2026-12-30).
- Date: 2026-12-24

## Context

A native session waits for the person in three forms:

| | A call | A call's questions | A plan |
|---|---|---|---|
| Its text | the conversation's last text ([ADR 0182](0182-a-native-sessions-requests-in-its-conversation.md)) | a float in the middle ([ADR 0310](0310-all-of-a-calls-questions-in-one-float.md)) | a docked card ([ADR 0180](0180-a-permission-card-that-stands-out-and-is-read-as-it-is.md)) |
| Its keys | in the composer's float ([ADR 0308](0308-the-composer-floats-over-the-transcript.md)) | on the float's edge ([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md)) | the card's last row |
| Its title | a strong band | on the float's edge | in a frame |

- **What waits and what answers it stand apart.** In a short conversation a call is at the window's top and
  its keys are at the bottom.
- **The keys take the composer's own row,** so the mode, the model and what the send key does leave it just as
  the person may write.
- **A plan is hard to read.** Its marks show, and it is cut off from the conversation it belongs to.

ADR 0182 decided a plan's block (its step R3), which was not built.

## Decision

A call and a plan are one card at the conversation's end, right above the composer. Its first row says what
waits, and its last row the keys that answer. Questions stay the float of ADR 0310 and take the same look.

```
▌⚠ Bash asks to run                                                   1 of 2
▌$ cargo add toml --features parse
▌  Add the toml crate
▌  C-c y  allow   C-c d deny   C-c D deny, saying why               all read
╭───────────────────────────────────────────────────────────────────────────╮
│ › Write to Claude                                                         │
│   ⏸ manual mode on (S-TAB to cycle) · Opus 5.5                            │
╰───────────────────────────────────────────────────────────────────────────╯
```

### The look

- **A bar 3 points wide** in attention's amber ([ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md))
  is beside every row of the card. It is drawn in the padding left of column 0, so that no column moves: ADR
  0182's columns 0 and 1, the wrap and what counts as read stay as they are. With no padding there is no bar.
- **The ground** is the pale tint a call's text has today, on every row, the keys' row too. The title has no band:
  it is in the amber, and bold. Added and removed lines keep their bands.
- **The title** is oso's words, with the count of lines or `1 of 2` at its right.
- **The keys:** the one that answers now is on a filled chip, and the others are letters in the accent. One
  that would be refused is dim.
- **It does not slide in.** Rows that move start the wait for reading again.

### The keys' row

- **It is the row right above the composer's float,** which is blank today while a request waits. It is still
  the window `*request: NAME*`, read-only and withheld from agents, and has the same number of rows whatever it says.
- **The composer's row stays the composer's** while a request waits: the mode, the model and what the send key
  does. Its float does not move as a request comes, and its edge is in the accent only while the keys go to it.
- **It names what waits** where the card's title is out of view, scrolled up or above a tall card. In a window so
  narrow that the name has a row of its own it is always there, as that row would be blank.
- **Under 20 columns it takes no answer,** and does not repeat the title either (2026-12-25): while that
  is in view, it says `C-c C-j` alone, which goes to the request, or nothing where that has no room or point is on a
  call's or a plan's row already. With the title out of view it names what waits, cut.
- **A refusal,** as `Too soon: press it again`, shows at its right until the next key, and lies over no row that is
  being read. Where it does not fit with every key, the echo area says it, in full, as before.
- **No row of oso's own is between it and the request's last row.** A call's text no longer ends in a line break, which
  left a blank one there. A text that ends in a blank line keeps its break: that row is the call's, and is read as any
  other. In a short conversation they are above the request ("Its place").
- **With no room** for the float and the whole row, the float hides and the row is carved from the window, as
  before.

### Its place

- **The card always ends at the composer.** While the conversation is shorter than its window, blank rows stand
  above the card. They come before its first byte, so they are never counted as read or unread. Two windows on one
  session have the same blank rows: as many as the window with the keys' row needs.
- **Nothing the person reads moves** while the conversation is scrolled up: the keys' row alone comes.

### Questions

- **The float stays as ADR 0310 has it:** `C-c C-j` alone opens it, and its keys, picks, reading and gate do not
  change.
- **Its title and keys are its first and last rows,** no longer on its edge, and stay in view while the questions
  between them scroll. The bar is its left edge.
- **The selected option** is in a list's selected colour, its description too, with `›` before it. A blank row
  parts two questions. As amended below, it is an arrow, and there is no text cursor.
- **As built (step 4):** the title has the words the request's own title starts with, on the row of padding above the
  float's text, and is no part of that text: it is never counted as read or unread. That row and
  the keys' stay as the text between them scrolls. Only in a window where fewer than 3 rows of text would be left
  between them do both go, and the request's title is in the conversation. The keys are one row, and those with no
  room leave it, as in any float (ADR 0315). The band is behind each row of the option that is in view, and on
  `Other…` and `Send` as the mark goes there. A blank row is of neither question, and point never stays on it.

### A plan

- **It is drawn as a reply is** ([ADR 0351](0351-how-markdown-looks.md)): its marks are hidden, but never a word nor
  a link's target, which stands after the link in parentheses. HTML, comments, images and reference links show as
  written. What a display would not print is escaped, as in a call's block.
- **`RET` shows it as written.** With `global-font-lock-mode` off the card draws it as written too, as bold and
  code could not be told apart.
- **Its other fields stand under it,** as ADR 0182 has them ("Reading").
- **Its keys are those of today's card:** once it was read, `y` approves, `Y` with edits (since
  2026-12-30; `a` before), `A` with auto, which asks first, and `e` opens its edit. From the
  composer, `C-c y`, `C-c d` and `C-c D`.
- **What was read of it is kept in its own bytes.** A table's rows change with the width, so a table is read as one
  piece, once all its rows were seen. A new width starts an unread table again.
- **A tool's row** says `a plan of 60 lines`.

### A subagent's call, and other drivers

- **A subagent's call** says so in its title, `Bash asks to run, for a subagent`, and the row under it names the
  agent's task where it is known: `for the task: Check the parser's tests`, Claude's words after oso's, on one row,
  cut at 200 cells with `…`, and read before `y` as every row is. The parent the call's message names says that it is
  a subagent's; where none is named, the title is any call's.
- **The card draws no key its driver has not** ([ADR 0341](0341-agent-drivers-per-session.md)). A request that does
  not say what would run can be denied alone, and the card says why.

### What does not change

The gate and the reading of ADRs 0182, 0308 and 0310: whole rows, in frames that were presented, 500 ms unmoved and
with nothing over them; the quiet waits; no macro, held key, composition, dictation or agent; no letter typed in the
composer. The rows under the keys' row count as covered, as those under the composer's float do. Everything that
waits is withheld from agents, and a stand-in answers no question and no plan.

## The author's answers

All of 2026-12-24. Each choice but the last changes one made before, and the author was told which.

1. **Questions** stay a float.
2. **The keys** are the card's last row, and the composer's row comes back. Not in the composer's float, as since
   2026-12-19.
3. **The ground** is the pale tint with the bar, with no band and no frame. Not the bar alone, nor the band with
   the bar.
4. **In a short conversation** the card is at the composer, with blank rows above it. Not right under the last row.
5. **A plan** is drawn as a reply, with no word and no address hidden, and `RET` shows it as written. Not with its
   marks shown.
6. **What approves a plan** stays as it works today: the card's letters, once it was read.

The orchestrator settled that a refusal shows on the keys' row, and how a subagent's call is named.

## Changes to accepted ADRs

- **ADR 0165,** part 3d: the plan's docked card and its frame go. Its keys and its edit stay.
- **ADR 0170,** the slots under a transcript: a card has none, and the request's line stands above the composer's
  float.
- **ADR 0180,** "The look": no band and no frame. It is superseded once a plan is a block.
- **ADR 0182:**
  - "The block": the title has no band; blank rows may stand above it.
  - "The line": it is above the composer's float, whatever is written there.
  - "Plans" is replaced by "A plan" above: marks are hidden, and letters approve on the keys' row. No plan
    buffer of its own mode comes.
  - "Reading": a plan's table is read as one piece.
- **ADR 0308,** "A request in the row, as amended": the row is no longer under the composer's text, the footer stays
  in the float, the header does not say the mode and the model, and the float's edge is not in the accent with point
  on the row.
- **ADR 0310** and **ADR 0315,** "Content": this float's title and keys are rows inside it, not on its edges.
- **ADR 0310,** "Keys": a key takes nothing that is out of view ("The questions' float, as amended" below).
- **ADR 0326,** "The roles": the bar is one more use of attention's amber.
- **ADR 0327,** "While a turn runs": while a request waits, the row above the composer holds its keys.
- **ADR 0341:** what the card leaves out for a driver, above.

## Order

Each step leaves main usable. Each is a pull request with its own approvals.

1. The keys' row above the float, and the composer's row back.
2. The look, in two: 2a, no blank row under a request, what the keys' row names and refusals in it; 2b, the bar, the
   ground, the title and a subagent's words.
3. The blank rows of a short conversation.
4. The questions' float: its bar, first and last rows, selected row, and the row between two.
5. A plan's text drawn whole, and its reading in its own bytes: pure functions, with a fuzz target that holds that
   everything in a plan is drawn, in order, but for its marks.
6. The plan as a block, with its keys on the keys' row.
7. The old card's code and names go, in three (the author, 2026-12-25): 7a, what nothing reaches any more, with
   its commands' names, which get no aliases; 7b, what stays is named after the request, the plan or the answer; 7c,
   its modules move. 7b's names, beside those ADR 0182 lists: `KeyChip` for the key on a chip, as `RequestKey` is a key
   without one; `request` for the line's slot in the state agents read, and `answering` in the dev state.

Steps 1, 2a and 6 touch the trust model: their gate's tests are shown failing first, `security.md` changes with them,
and the author approves each. Steps 7a and 7b change the public API of oso-core and
oso-render; others may, and say so.

## Consequences

- What waits, and what answers it, are in one place at the bottom of the conversation.
- The composer says what the send key does while a request waits, so that a message is not taken for an answer.
- A plan as shown is not the plan's text: the reading has to be kept in the plan's own bytes, and the fuzz target of
  step 5 is what says that nothing is left out.
- A card's row is one cell high, as reading needs. A larger heading, as ADR 0351 has in files, would never count as
  read, so a plan's headings are bold and no larger.
- Where a window has no padding, the title's colour and the ground alone tell the card.

## Alternatives considered

- **Questions docked in the composer's place,** as the other two. The author keeps the float: all of a call's
  questions show at once, over the conversation.
- **The keys in the composer's float,** as today. The composer then says neither the mode nor what its key does.
- **The bar with no ground.** Where the agent's text ends is then less plain.
- **A plan opened in a buffer to approve it,** as ADR 0182 decided. It is one more step, and the card's letters under
  the gate do the same.

## Step 5, as built

Built on 2026-12-25. Nothing shows it before step 6. The first three are not in the decision above, and the author has
not yet decided on them.

- **The language a fence names** is on a row of its own above the code, faint.
- **A link whose words are its target** shows both, as any link does.
- **A mark is hidden only where something still tells it.** A heading keeps its `#`s, faint, as nothing else says its
  level, and so do the marks of emphasis inside a heading or inside other emphasis. `~~` and a task's box stand as
  they are written. Two are not told: emphasis around nothing but code or a link, and `***` from `**`.
- **A plan with a carriage return, or of marks alone,** is drawn as written.
- **What was read** is judged by the rows as drawn and goes through the plan's bytes to another width's rows. A table is
  read once all its rows were, and what is not sure to have been shown is not read.
- **A plan's text never changes.** Another text, after an edit or in a new request, is another plan, nothing of it read.

## Step 6, as built

Built on 2026-12-25.

- **A plan is a form of its own,** beside a call and questions, and every place that acts on a request names all
  three. What a key does of each is decided in one place. An answer that is not of the request's form is dropped
  before the request leaves the queue, so that a plan never gets a call's allow, with neither its edit nor its mode.
- **It has a call's gate and a call's way to say what is left:** what was not read comes into view and its line says
  so. The card's own gate is gone.
- **Its title** is `Claude asks to approve a plan`, with the count of its lines at the right.
- **There is one text for all windows on the session,** drawn for the narrowest, as a reply's tables are. Going from one
  window to another changes nothing of it.
- **Another width draws it anew only where it has a table.** Either way its quiet wait starts again, as it does with
  `RET`, so that no key answers rows that changed just before it; a question open before an
  approval waits anew too. What was read stays read, and a window in the middle
  of it stays at its place.
- **What waits behind it** is counted (`1 of 2`), and is shown only once the plan is answered, nothing of it read.
- **Reading is kept** as rows above it fold or open, with `RET`, and with `e` and back. It is not over a restart: the
  request is made again and read again.
- **Two things differ from the card.** With the conversation scrolled up the plan goes out of view, as a call does, and
  its keys' row names it. And `C-u y` counts rows as drawn, not the lines Claude wrote.
- **`SPC` and `DEL` page by the rows in view,** of a call too: before, by the window's, which passed over the rows
  under the line and the composer.
- **Its tool's row** says `a plan of 60 lines · waiting for you`, and then `approved`.
- **Not built:** a fence's code has no colours of its language.

## What approves a plan, as amended

The author, 2026-12-30. This changes answer 6 of 2026-12-24.

- **`Y` approves with edits,** as `a` did: once all of the plan was read, by the same gate. `y` and `A` are as they
  were.
- **`a` writes,** as `i` does and as both do in the conversation (ADR 0308, "Called and put away, as amended"): it goes
  to the composer, shown again if it was hidden, and answers nothing. Before, the letter that starts a message in the
  conversation let Claude edit files unasked when point was on a plan's line.
- **It is so on a call's line too,** where `a` said that only a plan is approved with a mode. `Y` says that there now.
- **The line says** `y approve  Y +edits  A +auto  e edit`. It does not name `a`, as it does not name `i`.
- **In the edit of a plan** nothing changes: `C-c C-a` approves it with edits.

## The questions' float, as amended

The author, 2026-12-25.

- **The key that sends is on a chip** once every question was read and has an answer: `C-c C-c`, as a request's first
  key is. Until then no key is.
- **`1 of 2 answered`** is at the right of the keys' row, with two questions or more. Where the keys leave no room for
  it, it is not there. The `Send` row says it too, but may be out of view.
- **An arrow stands at the chosen row,** in the accent, in place of `›`, and the float has no text cursor. It is oso's
  own shape (`crates/oso-render/src/sprite/oso/`), drawn as an image as the boxes are (ADR 0231), into the blank
  after its cell, with a little room before the box. No column moves. The text keeps `›`, and only the one oso put
  there is drawn so. With `[ui] marks = "text"` the text cursor stays, as a thin `›` is all there is then.
- **`RET` takes nothing that is out of view.** The first press brings it back into view, the mark on it, and the echo
  area says `Not taken: it was out of view`; the next one takes it. It is in view once its first row is, which has
  its number and its label. `C-v` and the wheel can scroll the mark out of view.
- **`SPC` and a digit are covered too,** and so are `Other…` and `Send` as the mark is on them. The author was asked
  about `RET` alone; the orchestrator settled the rest by the same rule, as `SPC` does what `RET` does, and a digit may
  name an option that is out of view while the mark is not. `C-c C-c` sends what was picked, wherever the view is.
  The gate does not change: a digit in the first half second, or from a macro, picks nothing as before.
