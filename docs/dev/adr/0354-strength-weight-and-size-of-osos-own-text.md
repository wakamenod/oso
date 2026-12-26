# 0354. The strength, weight and size of oso's own text

- Status: Accepted (the author, 2026-12-24, from drawings, through the orchestrator); "A language server that starts, as
  amended" (2026-12-24), "Larger titles before a second scale, as amended" (2026-12-25), "What is not faint in a
  conversation, as amended" (2026-12-25), "A list's label is quiet, as amended" (2026-12-25), "A tool's name is
  pink again, as amended" (2026-12-25), "Dusk's faint colour is a blue-green, as amended" (2026-12-25), "Keys on chips
  are bold, as amended" (2026-12-25), "Dired and messages, as amended" (2026-12-25), "No chip behind a tool's icon, as
  amended" (2026-12-25); amended by 0300 (a window's name in its header is larger too, 2026-12-25), 0117 (a menu's
  keys have no chip, 2026-12-25) and 0076 (a list's keys and facts are faint on a row that is not selected, 2026-12-26)
- Date: 2026-12-24

## Context

oso's own screens have little emphasis. The author asked whether that is because all text has one size. Drawings of
four screens, in the dark and the light theme, gave the answer: size is a part of it, and not the main one.

- **Titles look like body text.** Of the text oso writes on its own screens, only the name of the space in front
  is bold.
- **What is said beside a thing is nearly as loud as the thing.** The quiet colour is about 9:1 on the dark
  background, and nothing but marks and line numbers is quieter.
- **Colour does the work instead,** and at the wrong places: a tool's name is pink, and a git status's headings are
  a red that in `dark` is within 0.05 in OKLab of an error's.

What bounds the look:

- A buffer's row has one size ([ADR 0246](0246-variable-row-heights.md)), and a float is a grid of cells of one size.
- A request's row counts as read only if it is one cell high ([ADR 0182](0182-a-native-sessions-requests-in-its-conversation.md),
  "Reading").
- Text that is read has 4.5:1 at least ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)).

## Decision

First weight, strength and room, at one size. Then larger titles in two places. Smaller text waits.

### Three strengths

| Strength | What has it | Colour |
|---|---|---|
| Text | what the screen is about: names, subjects, what is read or typed | the text's |
| Quiet | what explains it: descriptions, labels, states, counts beside a title | the quiet ones of today |
| Faint | what is looked up, not read: ids, times, durations, positions, `1/214` | new, `FgFaint` |

| `FgFaint` | `dark` | `light` | `dusk` | Floor |
|---|---|---|---|---|
| Colour | `#8790b2` | `#646a82` | `#bcbab2` | |
| on the text's background | 6.1:1 | 5.2:1 | 5.3:1 | 4.5:1 |
| on the current line | 5.5:1 | 4.6:1 | 4.5:1 | 4.5:1 |
| on a float | 5.5:1 | 4.7:1 | 4.6:1 | 4.5:1 |
| on a card | 5.4:1 | 4.6:1 | 6.8:1 | 4.5:1 |
| from the quiet text, in OKLab | 0.10 | 0.09 | 0.06 | 0.05 |

- Tests hold the floors in every theme. The quiet text keeps the floors it has.
- **Never faint on a list's selected row, on a header's pill, or on the band behind the person's words:** it is under
  4.5:1 there in some theme. Such text is quiet.
- **In `dusk` it is a grey with no blue.** The background is so light that a bluish one at 4.5:1 is within 0.05 of the
  quiet text. `dusk` was not among the drawings, so the author sees it before the first pull request merges.
- Markdown's marks keep their own colour, `FgMark` ([ADR 0351](0351-how-markdown-looks.md)).

### Weight

- **Bold is for three things:** a title, the selected row's name, and a key to press.
- A title is in the text's colour. Attention's amber and the accent keep their uses
  ([ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md)).
- In *Spaces*, the name of the space in front stays the only bold one.

### Size

- **1.2 and 1.1 are the only larger sizes,** as in files: level 1 is at 1.2 and level 2 at 1.1 (ADR 0351).
- **Headings in a session's replies** take their level's size, as in a Markdown file.
- **A git status's section headings** are at 1.2.
- **Nothing else changes size:** a float's or a card's title, a header, a list. A request, its plan and its questions
  stay one cell high in every row, or they would never count as read.
- **Smaller text, at 0.85, waits** until the default font size is chosen. If it comes, it is quiet and never faint,
  and it needs an ADR of its own, as no row can hold two sizes.

### The places

- **A git status:**
  - Section headings are bold, in the text's colour. So is the branch checked out, in its blue.
  - Labels (`Head:`), a file's status letter, counts, and a subject's last `(#123)` are quiet. Commit ids are faint.
  - The words do not change, so searches, agents and a copy give what they gave.
  - The blank row above a heading is its room. No room is added under it; a larger heading brings its own.
  - A graph and a pull request's pages share these faces and change with it.
- **A window's header:** the selected window's name is bold. In the right group, the state is quiet, and the position
  and where the window belongs are faint. Warnings keep their colours.
- **A conversation:** a tool's name is in the text's colour. A result, `Worked`, `done` and the composer's footer are
  faint. The person's words have 3 points of room above and below inside their band, and a heading 4 below it.
- **`M-x` and the lists like it:** what is typed, the selected row's name and the keys on the last row are bold. The
  count is at the right end, faint. A binding has no parentheses.
- ***Spaces*:** ages and counts are faint, and 8 points of room part two spaces.
- **A card** keeps the look of ADR 0353, which has a bold title.

### A tool's name and what tells it from a reply

The pink also says that a row is oso's, as no reply can be in it. Without it, these still say so, and tests hold them:
the marks in the first two columns, which no reply can write, the badge on its chip, and the class `SessionTool`,
which no parser gives. The theme test that keeps a tool's name 0.05 from every colour of a reply goes. Its pull
request says this, and the author approves it.

## A language server that starts, as amended

Amended on 2026-12-24 (the author, from four moving designs, through the orchestrator). Only a dimmer `lsp` told a server
that starts from one that runs. As the header's state is quiet now, the two are too near.

- **In the selected window's header,** `lsp` is faint while its server starts, and `l`, `s` and `p` light up in turn, in
  the text's colour. Its width is that of a server that runs, so nothing is pushed out of a narrow row.
- **Pace:** a letter is lit for 375 ms, three of the spinner's frames (ADR 0131). A start of less than 250 ms lights none.
  After 10 s a letter is lit for a second, as a start may take minutes with its retries.
- **It stops,** with no timer left, once the server runs or has failed, while oso's window is out of sight, and while no
  header says that a server starts: a prompt is open, or a narrow row dropped it. At most one header says it.
- **Without motion,** under `[sessions] spinner = false`, `lsp` stays faint.
- **An agent** reads `lsp starting` in the modeline's text (ADR 0294), as it cannot see the look.

Turned down: `lsp…`, which takes a cell more; a fainter `lsp` alone; the spinner's arc before `lsp`; `lsp` fading in and
out; and a light along the hairline, which needs 30 frames a second.

## Larger titles before a second scale, as amended

Amended on 2026-12-25, by the author. "Pull requests" puts 7 to 9 after ADR 0351's step 5, a second scale of rows. Only a
reply's level 2 needs that step.

- **7 and 8 come first,** then 9 for level 1 alone, at 1.2. Until there is a second scale, a reply's level 2 is bold at the
  text's size.
- **ADR 0351's steps 5 and 6 wait.** The author decides on 1.1 once they have seen a git status.

## Step 3, as built

2026-12-25. A conversation's colours are as "The places" says, but for one row and with one class more:

- **What is said above the composer stays quiet,** `done` too. The row lies in the shadow of the composer's float, and on the
  current line's band while point is there. In `light` the faint colour measures 4.44:1 there, under the floor of 4.5:1.
  A test holds the row's contrast at that place in every theme.
- **`Highlight::SessionFaint` and `Face::SessionFaint`** are for what came of a call, a finished turn's line and the footer.
- **The footer's keys are not bold yet.** Step 5 makes them so.

## Step 4, as built

2026-12-25.

- **Each room is a block below a line** (ADR 0250), of no text. Searches, agents and a copy give what they gave, and point
  never enters one. A click on one goes to the end of the line above it.
- **Heights** are the points times the display's scale, in whole pixels.
- **A conversation's first message has no room above it,** as no line is above it.
- **A message's pictures** have a label line of their own under its words, so the room below the words stays. A line holds
  one block: where a picture is right above a message, the picture has the line.
- **A message being sent has the room too,** without the band, so that nothing moves as it becomes a row.
- **A heading has its room whatever its words are,** code alone too. One drawn as it was written has none.
- **Cost.** Every conversation with a message or a heading leaves the path for rows of one height, not only one with a larger
  heading, as "Consequences" says. In a release build, a window of 102 rows with a message and a heading every 17 lines
  is laid out in 54 µs a frame where it was 50, and in 60 µs where it was 52 at the transcript's end. Filling its bands
  takes the same, about 45 to 65 µs. A room set as a row is drawn takes about 10 µs, in 200,000 lines too.

## Step 5, as built

2026-12-25.

- **A name is bold, a line of text is not.** Of the selected row, the name of a command, a file, a buffer, a page, a
  session or an item of the completion popup is bold, with what matched in it. A row that is text stays regular: what a search of a
  project or a buffer found, a kill or a past prompt, and a place with its line, as a mark's, a definition's, a
  reference's or a diagnostic's is.
- **What is typed is bold over a list,** and in no other prompt.
- **A key to press is bold on every row outside a buffer:** on a float's last row, in the composer's footer and the row
  above it, on a hidden draft's pill, on a picture's float, in a replace's keys and on the key list's last row. A
  question's `y`, `n` and `w` and a menu's keys keep their chips, regular, and a key inside a phrase stays as the
  phrase is: the footer's `(S-TAB to cycle)` and a header's words.
- **The count is faint** on the prompt's row, which has no band.
- **A binding is two cells after the name,** as with no parentheses one cell would let them run together.
- **The label stays in its teal.**

## Step 6, as built (faint)

2026-12-25. The room between two spaces comes in a pull request of its own.

- **An age is faint,** a worktree's with no session too, and so is the dot before it. The state's word before an age, or what
  a session at work does, stays quiet: `failed · 4m`.
- **A plain count at a heading's right edge is faint:** `3`, `1 more`. A count beside a state's mark, `⚠  1`, keeps its
  colours, and a tag such as `3 nested` or `1 other worktree` stays quiet, as it says what the row is.
- **On the row at point they are quiet,** while the pane is selected. Point's fill is a list's selected row, where faint
  text is 3.9:1 in `dark` and in `light`. On the session shown they are faint, as its fill is the current line's.

## Step 6, as built (room)

2026-12-25.

- **8 points of room stand where a blank row did:** above and below an open space or section, whatever is next to it. Folded
  ones have none between them. This differs from "8 points of room part two spaces" and from the sample,
  where they had it: each would then stand as far apart as two open spaces do, and the open ones would not stand out (the
  author, 2026-12-25).
- **The blank row above the first space stays,** as it parts the list from its header.
- **The room is a block of ADR 0246,** no line of the text: point, a search and what an agent reads do not meet it, and a click
  on it chooses no row. The list grouped by state has the same.

## Steps 7 and 8, as built

2026-12-25, in one pull request.

- **Who writes a text says which lines are its titles,** as it puts the text in. They are drawn at the scale of 1.2, as a
  level-1 heading in a file is. A title moves with its text, and an empty line is never one.
- **A git status's sections are its titles,** folded or not. The whole line is larger, the count and an upstream's name
  too, as a row has one size. Files, hunks and commits keep the text's size.
- **A graph and the pages of pull requests and issues keep it too.** They share the headings' weight, not their size.
- **Room.** At 13 points on a display at scale 2, a title is 37 pixels high where a row is 31. A status with five sections
  shows 35 whole rows where it showed 36.
- **Cost.** In a release build, a window of 102 rows with titles is laid out in 12 to 19 µs a frame where it was 5 to 9. A
  new text of 20,000 lines goes in in 14 µs where it was 2, and one of 100,000 in 35 where it was 6.

## Step 9, as built (level 1)

2026-12-25.

- **A reply's `#` heading is drawn at 1.2,** in a subagent's reply too, once its line is whole. `##` and below, and a
  heading in a quote, are bold at the text's size.
- **Its line is larger from its first cell,** so its words start a little further right than the text under them, by two
  cells' difference: 3 points at a font of 13.
- **A request, its plan and its questions have none.** Only the rows of a session have titles, and tests hold that a
  plan's headings stay one cell high.
- **The room above a request** is what the rows leave in their own pixels, so that it stays at its keys' row under a
  larger heading.

## What is not faint in a conversation, as amended

Amended on 2026-12-25 (the author, from pictures of the running app, through the orchestrator). "The places" has a result, `done` and
the composer's footer faint. Quiet instead are:

- **`unfinished`,** what came of a call whose end never came, and **`set by no key here`,** beside a session's mode: each says that
  something is off, which a person should not have to look for.
- **What is said above the composer,** `done` too, for the contrast in "Step 3, as built". It keeps one strength wherever
  point is, and in every theme.

## A list's label is quiet, as amended

Amended on 2026-12-25 (the author, from pictures of the running app, through the orchestrator). "Step 5, as built" left the
label of `M-x` in its teal. It is quiet, as "Three strengths" has labels, and so is the label of every prompt with a list. The titles
of a list's groups and of the date prompt's calendar have the label's face, and follow it.

## A tool's name is pink again, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). This reverses the author's choice of 2026-12-24
for one thing, the colour of a tool's name on its row. Without the hue, the agent's rows did not stand out from its replies.

- **A tool's name is in the pink it had,** `FgTool`: `#ff9ccf` in `dark`, `#bf1a5e` in `light` and `#ffaade` in `dusk`.
- **The theme test is back:** the name is 0.05 at least in OKLab from every colour of a reply, and 0.09 from inline code.
- **The rest of step 3 stays.** What came of a call, a finished turn's line and the composer's footer are faint. The marks,
  the badge and the class still tell a row from a reply.

Turned down, in pictures of one conversation in the three themes: the text's colour, as it was; a mint green, which is near the
teal of a reply's links; a hue for each kind of tool; and pink with what came of a call in the text's colour, as before step 3.

## No chip behind a tool's icon, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator), with [ADR 0355](0355-marks-and-icons.md).
"A tool's name and what tells it from a reply" names the badge on its chip as one of three signs that a row is oso's. The
chip is gone, and with pictures the badge is an icon. These still tell the row from a reply:

- **The first two columns.** Only oso's marks and guides stand there. Every line of a reply is two columns in.
- **The classes.** No parser gives `SessionTool`, or the class of a tool's icon. So a reply has neither the pink of a
  tool's name nor an icon's colour.
- **The icon.** It is drawn where oso's code put its place in the row. It is never found by reading the text, so no
  character of a reply is drawn as one.

A test holds the three: a reply that spells a tool's row, in plain text and as code, has no icon, starts no line in the
first two columns, and is in no class of that row. The fuzz tests hold that each icon's place is on a tool's row.

## Dusk's faint colour is a blue-green, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). This takes back one point of 2026-12-24 in "Three
strengths": "In `dusk` it is a grey with no blue", and its reason, that a bluish one at 4.5:1 is within 0.05 of the quiet text.
That holds for a blue of the quiet text's own hue, and not for a blue-green.

| `FgFaint` in `dusk` | Now | Before | Rule |
|---|---|---|---|
| Colour | `#90c3ca` | `#bcbab2` | |
| on the text's background | 5.4:1 | 5.3:1 | 4.5:1 |
| on the current line | 4.5:1 | 4.5:1 | 4.5:1 |
| on a float | 4.6:1 | 4.6:1 | 4.5:1 |
| on a card | 6.6:1 | 6.8:1 | 4.5:1 |
| from the quiet text, in OKLab | 0.06 | 0.06 | 0.05 |

- **The author chose a blue-green, and not this exact value.** The one in the pictures, `#90c6cc`, is 5.50:1 on the text's
  background, where the quiet text of a list is 5.40:1, so it was the stronger of the two. `#90c3ca`, at 5.36:1, is the nearest
  that keeps the order of the strengths, 0.008 from it in OKLab, too little to see.
- **It has a hue, as in the other themes.** A test holds it 0.05 at least from a link, inline code, a list's binding, a
  warning and an error, in every theme.
- `dark` and `light` keep their colours.

## Keys on chips are bold, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). This takes back one point of "Step 5, as
built", of 2026-12-25: "A question's `y`, `n` and `w` and a menu's keys keep their chips, regular".

- **Every key on a chip is bold,** as a key to press is elsewhere: a question's answers, over a web page too, a menu's keys with the
  `[x]` of a switch that is on, `?` in a header, and the key that answers a request. The chips and their colours stay.
- A request's other keys were bold already, and the one that answers was not.
- A key inside a phrase stays as the phrase is.

## Dired and messages, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). This settles what "Not decided here" left open.

- **Dired stays as it is.** Its names stand out from its columns already, and its header names the directory in bold.
- **Keys in progress are bold,** as `C-x-`, on the echo row, in the toast at the bottom left and over a web page. An undo's
  progress and a page's hint, which show in the same place, are words and stay regular.
- **An error's words are in the text's colour,** and only its mark and a toast's edge are red
  ([ADR 0301](0301-errors-that-look-like-errors-and-messages-as-toasts.md), as amended). Other messages stay in the text's colour.

## Pull requests

Each leaves main usable and shows the author pictures of the running app.

1. This ADR, `FgFaint` with its tests, and a git status.
2. A window's header.
3. A conversation's colours.
4. A conversation's room, by ADR 0246's blocks. None stands inside a request.
5. `M-x` and the lists like it, after the pull request that gives rows outside buffers a font style.
6. *Spaces*.
7. Which lines are titles, said by the host for a buffer it writes. Today only a file's headings scale. No visible change.
8. A git status's headings at 1.2.
9. A reply's headings at their level's size.

2 to 6 go in any order, but 4 after 3. 7 to 9 come after them, and after ADR 0351's step 5, a second scale of rows.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it, from the pull request that builds it.

- [ADR 0076](0076-completion-and-m-x.md), "The answer's row" and "A row": the count is at the right end, and a binding
  has no parentheses (5).
- [ADR 0127](0127-source-control-and-github.md), step 1a: headings are bold in the text's colour, and commit ids are
  faint (1).
- [ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "A calm pane, as amended": ages and counts are faint, and room
  parts two spaces (6).
- [ADR 0165](0165-native-claude-sessions-the-route.md), "The rows' colours, as built": a tool's name is in the text's colour,
  not pink, and nothing holds it apart from a reply's colours (3).
- [ADR 0246](0246-variable-row-heights.md), "Which lines": a reply's headings and a git status's are scaled too (7 to 9).
- [ADR 0300](0300-a-pane-header-in-place-of-the-modeline.md), "The pill" and "Right-aligned": the selected name is bold, and
  the right group is quiet and faint (2).
- [ADR 0314](0314-what-the-pane-header-shows-beyond-0300.md): the same, for what its headers show (2).
- [ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md), "The roles" and "The header's right group": the base's
  shades for text are three, and the group's parts differ in strength (1 and 2).
- [ADR 0351](0351-how-markdown-looks.md), "Headings": the sizes hold in a reply too, but not in a plan on its card (9).

## Consequences

- Titles are found by weight, and what is only looked up steps back. Colour is left for state, keys, code and changes.
- A new part of oso picks a strength as it picks a role.
- Each theme has one more colour to tune. In `dusk` the three strengths are nearer to each other than elsewhere.
- In `light` the faint colour is 0.02 from a whitespace mark's. The marks are dots and arrows, not words, so they are
  told apart by shape.
- More bold means more pieces to shape in a row, at most 8. The benchmarks say whether typing pays for it.
- A git status and a conversation with a larger heading leave the path for rows of one height, as an Org file does.

## Not decided here

Dired's header and details, toasts and the echo area. They were not among the drawings, or not named as a choice.

## Alternatives considered

- **Larger titles first:** the larger change for the smaller gain.
- **Larger titles in floats and cards:** a float's grid has one size, and a card's title at another height moves the
  rows whose reading is counted. Bold is enough there.
- **Supplements at 0.85 now:** dense characters are hard to tell apart on a display at scale 1, and at the larger
  default size being discussed 0.85 is about today's size.
- **Markdown's mark colour as the third strength:** at about 5:1 in `dark` and `light`, it is meant for marks that
  are typed, not for words and numbers.
- **One floor of 7:1 for all text:** the three strengths would then be two.
