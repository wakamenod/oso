# 0310. All of a call's questions in one float

- Status: Accepted (the author, 2026-12-13, through the orchestrator): Q1 (a), Q2 (a), Q3 (b),
  Q4 (a) as the author worded it, Q5 (a); and the trust-model change to ADR 0182's gate; the
  float's title and keys on its edges (ADR 0315), chosen by the orchestrator on the author's
  delegation, 2026-12-15. PRs 1 and 2 as built (2026-12-15), with #1238's fixes, below; "Own
  words beside a multi question's picks, as amended" (2026-12-15); "The boxes drawn as images,
  as amended" (2026-12-15). The transcript's block by ADR 0308's "A request in the row, as
  amended" (2026-12-19): its title alone. "Read" holds for a request's other fields
  (2026-12-24). Amended by 0353 (2026-12-24): the float's title and keys are its first and last rows,
  and its look. "The gate" amended by 0315's "A going takes no wait, as amended" (2026-12-25): no 500 ms from the
  float showing, from point coming there, from the key before or from a change of picks. Amended by 0341, step 8.3
  (2026-12-27): a session on opencode asks in the same float, whose title and keys' row say what is opencode's.
- Date: 2026-12-13

## Context

The author asked for more of romacs' agent UI (2026-12-13, through the orchestrator). From the
survey's `08-question-layer.png`: all of a request's questions in one float, with each option's
note, `☑`/`○` choices, an `Other` row and a `Send` row. romacs is GPL-3.0, read for ideas only.

romacs' answering layer is a glass float titled with the session. It shows every question at
once: its header word dim, the question bold, then numbered options. Multi-select options are
`☑`/`☐` and single ones `●`/`○`, each with its description dim on the same line. Each question
ends with `✎ Other`, and a `↵ Send` row closes the float. `n`/`p` move, `RET` picks, a digit
picks, and `q` hides. The chat keeps a one-row summary that brings it back.

### What oso does today

- **A call's questions are asked one at a time,** each with its own block in the transcript and
  its own wait: `Claude asks 2/3` (ADR 0182, "Questions";
  `crates/oso/src/sessions/native/request/questions.rs:1-3`). The answers are kept and go
  together in the call's one reply.
- **The choices** are a read-only dock over the answer input, `*answer: NAME*`, in the
  composer's slot. A title of oso's says the keys, then one row per option: number, label, and
  the first line of its description, cut to the row (`request/choices.rs:1-13`). `C-n`/`C-p`
  move the mark, and the transcript shows that option's rows. `RET` takes. `TAB` marks
  (`[x]`) where several may be taken. Typing is an own answer, and `C-c C-c` gives it. No
  digit answers, as digits are text.
- **The gate:** an answer needs the question read, 500 ms since the input was selected, since
  the block came, since a composition was committed and since oso's window came in front; never
  a macro or a held key's repeat; never the key right after typing (ADR 0182, "The gate").
- **Bounds** (widened since, see "Widened, as amended"): more than 4 questions or 9 options, or a question over 8 KiB, is denied unasked
  (ADR 0182, "Bounds").
- **Until point goes there,** the question has the line alone: `Claude asks   C-c C-j  answers
  it` (ADR 0182).
- **ADR 0299 (accepted)** gives prompts and questions one float frame with the `BgPrompt` fill.
  ADR 0294 lists a buffer float by its buffer's name and cells, and withholds a withheld
  buffer's rows.

So the person cannot see the whole decision before answering its first part, and cannot change
an earlier answer once the next question shows.

## Decision

### The float

- **`C-c C-j` on a call with questions opens one float,** `*questions: NAME*`, a buffer float in
  ADR 0299's frame with the prompt's fill, centred over the session's window. It is at most 80
  columns wide and the window's height less 4 rows, and it scrolls past that. The float is
  never opened on its own: a request never takes keys the person did not send to it.
- **Its buffer** is internal, read-only and withheld from agents. It is made from the call's
  input once, as the block is.

```
 Claude asks · Choose the CI matrix                           2 questions
 ─────────────────────────────────────────────────────────────────────────
 Platforms  Which platforms should CI run on?            (several may be taken)
  ☑ 1 Linux      The cheapest runner; every push.
  ☑ 2 macOS      Needed for the GUI tests.
  ☐ 3 Windows    Slow to start; nightly only.
  ✎   Other…
 Toolchain  Which Rust toolchain?
  ○ 1 stable     What oso builds with.
  ● 2 beta       Catches breakage early.
  ✎   Other…
 ─────────────────────────────────────────────────────────────────────────
  ↵ Send 2 answers        C-n C-p move   RET take   C-c C-c send   C-c C-k decline   q hide
```

- **Layout:**
  - Each question: its header in oso's dim face, then its whole text, wrapped.
  - Then one row per option: oso's mark (`☑`/`☐` for several, `●`/`○` for one) and number, then
    Claude's label, then its whole description, dim, wrapped under the label (Q2).
  - Then `✎ Other…`, which holds the person's own words once written.
- **Claude's text is only after oso's marks,** escaped and on `◌` where it would read as oso's,
  as in the choices today (`request/choices.rs:9-12`). The title and the keys row are oso's
  alone.
- **The bounds stay ADR 0182's:** at most 4 questions and 9 options each. Widened since, see "Widened, as amended".

### Keys

- **`C-n`/`C-p`** (and the arrows) move across every option and `Other` row of every question.
  `M-n`/`M-p` jump between questions.
- **`RET` or `SPC` on an option** takes it in a single question and toggles it in a multi one.
  It sends nothing, except in a call of one single-choice question (below).
- **`RET` on `Other…`** opens a one-line prompt (ADR 0072's float prompt, the history on
  `M-p`): `Your answer to "Platforms":`. Its text shows on the row, and it replaces the
  question's picks. A yank that turns it secret is refused, as today.
- **`C-c C-c`, or `RET` on `Send`,** sends every answer in the call's one reply, as today's last
  question does. It says which question has no answer yet, and sends nothing until each has one.
- **`C-c C-k`** declines the call. **`q` or `C-g`** hides the float and keeps the picks.
  `C-c C-j` brings it back.
- **A digit picks** (Q3, the author's choice): `1` to `9` take option N of the question at point
  (the mark's), as `RET` on that option would: taken in a single question, toggled in a multi one.
  The number is the one the float and the transcript's block show.
  - **A digit sends only where a pick sends:** in a call of one single-choice question (below).
    Elsewhere only `C-c C-c` or `RET` on `Send` sends.
  - **A digit picks nothing in the float's first 500 ms,** from a macro, or from a held key's
    repeat. It says so in the echo area. So a digit typed for something else just before
    `C-c C-j` takes effect picks nothing.
  - A digit with no such option says `No option 7` and changes nothing.
  - In the `Other…` prompt, digits are text, as that prompt is a buffer of its own.
- **A call of one single-choice question** (Q4): a pick sends at once, by `RET` on an option or
  by its digit, as today and as romacs. There is no Send row. The pick and the send are one key,
  so the gate is checked on that key: **a pick within the gate sends nothing and picks nothing.**
  That is in the float's first 500 ms, from a macro or a held key's repeat, in the quiet wait, or
  with oso's window not in front. It says so in the echo area, and the same key once the gate is
  past answers.

### The gate

- **Sending is the one gated act,** under ADR 0182's whole gate: the quiet wait, 500 ms since the
  float opened and since its last change of picks, never a macro or a held key, never the key
  right after typing.
- **With digits, the "last change of picks" carries the gate:** a digit is one key. Where Send is
  its own act, a send in the 500 ms after a digit's pick is refused, and says when it will be
  taken. Where a pick sends (one single-choice question), the digit's key is itself under the
  gate, as above. So no digit sends within 500 ms of the float showing, unlike romacs, where a
  pick that answers everything sends ungated.
- **"Read"** means that each question's rows have been in view in the float. A float that
  scrolls says `scroll to read all` on its Send row until they have.
  - **Every other field of the request** (2026-12-24, as a plan's in ADR 0182, "Reading") is in the
    float too, as the answers go back in the whole input: each that holds something, by its name and
    value, under the option or the question it is of, after oso's `also`; the request's own under the
    last question, below `Its request also gives, beside the questions:`. They are among the question's
    rows for what counts as read, and among its lines for the bound of 2000. Claude's own `answers` are
    not shown, as the person's replace them, nor its `annotations`, the notes on the answers: oso takes
    none from the person, and drops Claude's (the author, 2026-12-24).
- **Taking and toggling** are not gated, as they send nothing. The transcript shows the option's
  rows as the mark moves, as today.

### The transcript and the line

Amended 2026-12-19 ([ADR 0308](0308-the-composer-floats-over-the-transcript.md), "A request in the
row, as amended"): the block is one row that says how to answer, and the questions and their options
are in the float alone, so the mark moves nothing in the transcript. What was said of the float, its
picks, what counts as read and its gate holds.

- **The call's block** shows all its questions at once. The line says `⚠ waits on you ·
  Claude asks 2 questions · C-c C-j answers them` (ADR 0309's words).
- **Answered:** one row per call, as today, `▸ ? AskUserQuestion · Platforms → Linux, macOS ·
  Toolchain → beta`. `TAB` opens it.

### What agents and sockets see

- The float's buffer is withheld. Its rows are not given to `screen`, which lists the buffer
  float by its name alone (ADR 0294). The agent's picture paints it over. ADR 0186's
  orchestrator answers are unchanged: questions are the person's.
- The dev socket's `card.question_takes_answer` becomes the float's (`takes_send`), for e2e flows.

## Questions

The options as they were put, the recommended first:

1. **Float or dock.** (a) A float, opened by `C-c C-j`. (b) The choices dock listing every
   question, in the composer's slot.
2. **Option notes.** (a) The whole description, wrapped and dim. (b) Its first line.
3. **Digits.** (a) No digit picks, as ADR 0182 has it. (b) A digit takes option N of the question
   at point, as romacs.
4. **One single-choice question.** (a) A pick answers at once, as today, under the gate. (b) The
   same Send as every other call. (c) romacs' way, ungated.
5. **Opening.** (a) Only on `C-c C-j`. (b) On its own as the call comes.

### Answers (the author, 2026-12-13, through the orchestrator)

- **Q1 (a):** one float, opened on `C-c C-j`.
- **Q2 (a):** the whole description, wrapped and dim.
- **Q3 (b):** a digit picks, as romacs. This was not the recommendation; the rules above keep the
  gate on every digit that sends.
- **Q4 (a), as the author worded it:** with one single-choice question, a pick sends at once, as
  romacs and today; a digit pick sends too, but never within the 500 ms gate.
- **Q5 (a):** the float opens only on `C-c C-j`.
- **The trust model:** the author explicitly approved the change to ADR 0182's gate: picks are
  free, and Send is the single gated act; where a pick sends, that pick is the gated act.

How romacs does Q1 and Q4, as the author asked: its answering layer is a float over the frame, its
palette popup. It also opens by itself when the question reaches a chat in view, which oso does
not (Q5). A pick that answers everything (one single-choice question) sends at once, and there is
then no Send row, for `RET` and a digit alike (`lisp/agents/romacs-agent-ask.el:6-19`,
`:360-366`, `:382-388`).

## Changes to accepted ADRs

- **ADR 0182, "Questions"** ("A call's questions are asked one at a time, each with its own block
  and wait"; the choices dock over the answer input): a call's questions are answered together in
  one float, and sent by one gated act. The answer input becomes a prompt per question's `Other`.
- **ADR 0182, "The gate":** the gate holds the float's send, and "read" is each question's rows
  having been in view.
- **ADR 0182, "Questions"** ("No digit answers: it is text"): in the float, a digit picks. It sends
  only in a call of one single-choice question, and only past the gate.
- **ADR 0299, "One style":** the questions float takes the prompt's fill.

## REVIEW.md gates

- **The trust model / the gate:** how an answer is given changes. Picks are free, and one send
  carries every answer, under the same gate. In a call of one single-choice question the pick is
  the send, and is gated. A digit may answer there. Approved by the author on 2026-12-13, through
  the orchestrator.
- **The agent channel:** none. The buffer is withheld, the float is listed by name only, and no
  tool changes.
- **The control socket:** `card.question_takes_answer` becomes the float's, for e2e flows (dev
  only).
- **Not touched:** dependencies, `unsafe`, process spawning, file writing.

## Pull requests

1. **The float's text, pure:** from `Questions` to the buffer's text and faces, with the marks,
   wrapping, the `Other` rows and the Send row's words. Unit tests, fuzz over the bounds.
2. **Keys and picks:** moving, taking, toggling, `Other`'s prompt, hide and come back. This keeps
   today's `Questions` answers, one per question.
3. **The send and its gate,** the transcript's block of all questions, the line's words, and the
   answered row. Then the dock's one-at-a-time path is removed.
4. **Docs:** `docs/user/sessions.md`.

## Verification without window runs on the MacBook

- **Unit tests:** the float's text for 1–4 questions and up to 9 options, single and multi,
  Claude text that tries to look like oso's marks, `Other` replacing picks, send refused with an
  unanswered question, and the gate's cases (too soon, a macro, unread rows).
- **Digit tests:** a digit in the first 500 ms, from a macro or a held repeat picks nothing; a
  digit then `C-c C-c` (or `RET` on Send) within 500 ms is refused; in a one single-choice call a
  digit past the gate answers, and one within it picks and sends nothing; a digit past the options
  says so; digits in the `Other…` prompt are text.
- **The existing questions fuzz test** (`request/questions/fuzz_tests.rs`), run over the float's
  picks.
- **Text-grid snapshots** of the float at 80 and 60 columns, and in a short window.
- **e2e** with the fake `claude`'s `AskUserQuestion` (CI or `just e2e-remote`): `C-c C-j`, picks,
  `Other` with typed text, a send refused then accepted. The reply's answers are read from the
  fake's stdin.

## As built

The plan's four pull requests were built as three: PR 2 took the plan's steps 2 and 3, and PR 3
wrote these docs. The plan named `docs/user/sessions.md`; the person's guide is
`docs/user/daily-use.md`.

### PR 1: the float's text (2026-12-15)

`request/picks.rs` keeps the picks and `request/float.rs` writes the text. A request's title and
keys are on its float's edges (ADR 0315, "Content", step 5), not rows inside it: the text holds
the questions, their options, their `Other…` rows and the `↵ Send` row, which `RET` takes. This
was chosen by the orchestrator on the author's delegation, 2026-12-15: the sketch above had them
as rows inside. PR 2 drew the edges (below). The `Send` row says `Send 2 answers`,
`Send · 1 of 2 answered` or `Send · scroll to read all`. A description stands beside its label,
the question's labels lined up, where each label is one row of at most 24 cells and the
description has 20 cells; under the label otherwise.

### PR 2: the float, its keys and its gate (2026-12-15)

What differs from the decision above, or says more:

- **The float** is a buffer float of a family of its own, `FloatFamily::Request`, opened by
  `Editor::open_request_float`. Its anchor is an ask's, the window it is about, the one beneath
  it, while that has room for a prompt's 44 columns and 2 a side and 5 rows, and the editing
  area otherwise (ADR 0315). It is centred there, 80 columns wide at most, its text 78, and as
  tall as its rows while the anchor has room; past that it scrolls. Its buffer,
  `*questions: NAME*`, is internal, `Mode::Questions`, read-only, withheld from agents and does
  not wrap: it is written at the float's width, which is fixed as it opens.
- **Its edges:** the buffer's name at the left of the top edge, as any buffer float's, and the
  source chip `◆ Claude asks` at its right; the whole edge takes the request accent, as a page's
  or an agent's question. The bottom edge says `RET take · C-c C-c send · q hide`.
- **The block and the line:** the transcript's block holds every question, its title
  `⚠ Claude asks 2 questions` (`⚠ Claude asks` for one). The line says
  ` Claude asks 2 questions   C-c C-j  answers them`, wherever point is: ADR 0309's words wait
  for that ADR's own work. On the line, `y`, `n`, `N` and `C-c C-k` answer nothing and say
  `Questions are answered in their float: C-c C-j opens it`. The answered row is as before.
- **More keys:** `C-v` and `M-v` scroll the float, and `C-c C-o` hides it as `q` and `C-g` do.
  Moving past either end says so (`At the last row`). A digit with the mark on `Send` says
  `Go to a question first: C-n moves`. A click moves the mark to the row clicked, where it can
  go.
- **`Other…`** opens `Your answer to "Platforms": `, holding the words given before, with its
  own history on `M-p` (`native-question-answer`, the minibuffer's, in memory). Blank words take
  the own answer away. Words over 64 KiB, as text or as JSON, are refused, and so is a yank
  that turned them secret. In a call of one single-choice question there is no Send row, so
  own words are sent by `C-c C-c`, and the echo area says so.
- **"Read"** is each question's rows all having been in the float's view while oso's window was
  in front; a row half in view is not, nor is one under a prompt, a menu or the key list, or whose
  text a message or the search card reaches (ADR 0182, "Reading"). Until then, a send, or a pick that sends, says
  `Not sent: scroll to read every question first` and moves the mark to the first question not
  read. A send with a question unanswered says `Not sent: "Platforms" has no answer yet` and
  moves the mark there.
- **The gate as built:** the send, a pick that sends, and `C-c C-k`'s decline wait 500 ms since
  point came to the float, since the float showed, since the block came, since oso's window came
  in front, since the picks last changed, since a composition was committed and since a
  dictated text settled, and since the key before, longer after a prompt an agent opened; never
  while a dictation is under way, and never with the float not wholly shown. A send in the
  500 ms after a change of picks says
  `Not sent: the picks just changed. Send again in half a second`. A digit picks nothing in the
  float's first 500 ms and says `The questions just showed: read them, then pick`.
- **Only a key pressed now:** `RET`, `SPC`, the digits, `C-c C-c` and `C-c C-k` are answering
  commands (`dispatch/answers.rs`), so none runs from a macro, from input held while something
  else went on, or from a held key's repeat. The own words' command is refused only from a
  macro.
- **The dock's one-at-a-time path is gone:** the choices in the line's buffer, the answer input
  `*answer: NAME*` (`Mode::Answer`) and their files (`request/choices.rs`,
  `permissions/request/answer.rs`, `request/choose.rs`). The float is drawn and run by
  `permissions/request/float.rs`, its keys by `picking.rs` and its gate by `gate.rs`.
- **Agents:** while the float is selected, an agent runs no command, a look included, as a
  mark or a scroll moved there would steer what the person sends.
- **Public API (oso-core):** `Mode::Questions`, `NativeAction::Question`,
  `FloatFamily::Request`, `Editor::open_request_float` and `Editor::buffer_float_family`, which
  gives the family a buffer float is placed as, so that what is drawn inside it is on its
  anchor's grid.
- **The dev socket:** `get-state`'s `request`, while a call asks questions, says whether the
  float shows, the mark's spot, the picks, the own answers, what was read, `takes_send`,
  `takes_pick`, the refusals and the float's text; `card.takes_send` repeats `takes_send`, and
  `card.question_takes_answer` stays the y-or-n questions' (a plan's, `C-u y`'s, Remote
  Control's).
- **Tests:** unit tests of the gate's reading and of the float's keys and edges, text-grid
  snapshots at 80 and 60 columns and in a short window that scrolls, and the native-session e2e
  flows answering from the float.

### After PR 2: the line's key and a withdrawn float (#1238, 2026-12-15)

- **`C-c C-j` on the line** said `Nothing waits for you`, as the line's keymap left it to the
  global command. The request keymap binds it to `native-session-request` now, so it opens the
  float from the line, as from the transcript and the composer.
- **A withdrawn float under an own answer's prompt:** when the CLI withdrew the questions while
  that prompt was open over their float, point went back to the transcript as the prompt
  closed. `close_request` asked whether the float showed, which a prompt over it hides; it asks
  whether the buffer float is the questions' now, so the prompt closes onto the composer.
- **The e2e flows** read `get-state`'s float, not its buffer, which is the tiled window beneath
  a buffer float. The seven question flows pass on the remote Mac.

### A question taller than the float (2026-12-27)

- **It shows from its first row** as the float opens, as `M-n` or `M-p` goes to it, and as `C-c C-c` sends nothing and
  goes to a question with no answer or not read. It still does in a window of another size. The float went to the mark's
  row before, the question's first option, with the start of its text above the view, though the gate asks for all of it
  to be read. The mark stays on the first option, below the view.
- **Shown again by `C-c C-j`,** the float starts there as well while that question was not read whole. After that it shows
  the mark's row, as before. The gate does not change.

## Widened, as amended

Amended on 2026-12-27, for the questions of opencode, whose tool has no upper limit (ADR 0341, step 8.3b). It is the same float
with the same bounds for Claude Code, whose own tool asks 1 to 4 questions of 2 to 4 options, so that nothing changes there.

- **The bounds:** 32 questions, 99 options each, and for the whole call 64 KiB and 2000 lines, as before. A question's text has
  no bound of its own any more.
- **A question with no options** is asked. One row, `✎ Write your answer…`, takes the person's own words. Such a call has a
  `Send` row, also if it is of one question, as no pick could send it.
- **`1` to `9` stay the digits.** An option past the ninth has no number, and the mark takes it, by `RET` or `SPC`.
- **The first row says where the mark is,** in a call of several questions: `opencode asks 8 questions · at question 5`. In a narrow
  float the words before it are cut, not it.
- **Whole or not at all,** as before. Nothing is folded, however long: each question's rows were all in view before a send.

## Consequences

- The person sees the whole decision at once, and can change an answer before sending.
- One more float kind, in ADR 0299's one style.
- The one-at-a-time code path goes, once the float is built.

## Alternatives considered

- **Keeping one at a time, with a summary of all questions in the title:** the person still
  answers before seeing the later options in full.
- **An editable buffer with the answers as text,** as the plan buffer is: free text to parse back
  into picks.
- **romacs' digits:** see Q3.

## Own words beside a multi question's picks, as amended

Amended on 2026-12-15, by the author's choice, through the orchestrator. As first decided, the
own words written in `Other…` replaced the question's picks, and a pick dropped them, in every
question ("Keys", `RET` on `Other…`; the unit tests' `Other` replacing picks). The author ticked
options of a question where several may be taken, then wrote in its `Other…`, and the ticks went.

What holds now:

- **A question where several may be taken** keeps its picks when own words are written, and a
  toggle keeps its own words. Its answer is its picks in the options' order, then its own words,
  joined by `", "` as the picks are: `Linux, Windows, only BSD`. Own words alone answer it, as
  picks alone do.
- **A single-choice question** is as before: own words replace its pick, and a pick drops them.
- **Blank own words** take the own answer away and keep the picks, in either.
- **The float** shows both, the ticks on their options and the words on the `Other…` row, and a
  send counts the question answered while it has either.

`request/picks.rs` carries it out, checked by its unit tests and the float's text test. No e2e
flow asserted that own words drop picks, so none changes.

## The boxes drawn as images, as amended

Amended on 2026-12-15, by the author's choice, through the orchestrator. As first decided, an
option's box, `☑`/`☐` where several may be taken and `●`/`○` where one, was text in oso's face.
These characters come from a fallback font, and the author found them too small to see.

What holds now:

- **The float draws each option's box as an image**, through the marks drawn as images
  (ADR 0231, step 2): Lucide's `square-check`, `square`, `disc` and `circle`, as released,
  listed in `crates/oso-render/third-party.md`. `disc`'s dot is wider than `circle-dot`'s, which
  read too quiet beside an empty ring. Like a session's state mark, a box is drawn the full
  height of its row and spills, larger, into the blank cell after it. It is tinted by oso's
  face, as the character was.
- **Two blanks after the box.** The image takes the first, and the second keeps it apart from
  its number: an option's row starts `☑  1 Linux`, and `Other…`'s lines up with it. The lead
  of each option row grows by one cell, and its label, description and own words move with it.
- **The text keeps its characters.** Copying, search and agents see the box characters, not
  images. `[ui] marks = "text"` draws them as characters again.
- **Only the boxes oso placed** are drawn so. The float's text names the byte where each box
  starts. The same character in Claude's words stays text, and `●` and `○` stay a session's state
  marks elsewhere.

`sessions/native/request/float.rs` names the boxes, the buffer float's pane draws them, and
`oso-render` gives them their own marks (`Sprite::Picked`, `Unpicked`, `Checked`, `Unchecked`,
and `Sprites::boxes`): public-API lines approved with this amendment. Unit tests check that the
float names only its boxes, and that a named box draws as its image while a named state mark
keeps its own. The questions e2e flow's rows take the second blank.
