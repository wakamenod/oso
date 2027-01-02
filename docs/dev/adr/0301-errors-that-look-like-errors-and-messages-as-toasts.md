# 0301. Errors that look like errors, and messages as toasts

- Status: Accepted (the author, 2026-12-13, through the orchestrator), amended by 0315 (over a
  selected page, messages go to the echo row; step B2 waits for live-page floats), 0313 (the
  same for a page, until floats draw over it) and 0314 (the same, as a page's window has no
  header row); amended by 0323 (under "toast", a selected page's tells and one-row asks are
  chips over the live page, and B2 goes ahead), 0328 (a page's window has a header row; its
  messages stay chips) and 0355 (an error's mark). B1 built (2026-12-14, ADR 0315 step 8a); A2
  built (2026-12-18); B2a built (2026-12-18); B2b built (2026-12-19);
  B2e built (2026-12-19); docs written (2026-12-19). Amended 2026-12-19 (the author's choice, from
  pictures): the keys tell gives way to the key list, in "B2a: the keys tell". Amended by the
  author, 2026-12-21, from pictures: done words, and a toast's width, in "Done words and a
  toast's width, as amended". Amended by the author, 2026-12-25: a notice goes after 5 s, in
  "Notices go by themselves, as amended"; and an error's words in the text's colour, in "An error's words are in
  the text's colour, as amended"; only what went wrong is an error, in "Only real failures are errors,
  as amended"; and what a prefix key is for, after the keys, in "The keys tell says what the prefix is
  for, as amended"; and a message's toast is larger, and an error's mark is a circle with "!", in "A larger toast, and a
  sign for an error, as amended"; and it is at most 420 points wide with the rows its text needs, in "A narrower toast with
  all its rows, as amended". Amended by [0393](0393-a-session-tells-the-person.md), 2027-01-02: what a session tells the person is a
  notice too, also of a failure, as the header keeps it
- Date: 2026-12-13

## Context

The fourth polish item from the author's romacs comparison
(<https://github.com/romacs-org/romacs>, prior art for the look only). There, a message is a
small float in the selected pane's top-right corner, and an error has an icon and an outline in
the error colour. There is no echo line.

What oso does today:

- **One echo row** at the frame's bottom (ADR 0057, 0063). A message stays until the next key
  (ADR 0063:121).
- **Errors look like any message.** The echo area draws its warnings in `Face::Warning` and
  everything else in `Face::Text` (`crates/oso/src/app/draw/echo.rs:27-39`).
- **A message has no kind.** `Editor::message`, `note` and `echo`
  (`crates/oso-core/src/editor/messages.rs:106-298`) take text only. The dispatcher's errors
  reach the echo area through the same calls:
  - a command that failed and an unknown command (`crates/oso/src/dispatch.rs:399-407`);
  - a command that panicked (`dispatch.rs:426-428`);
  - an undefined key (`dispatch.rs:561`, `dispatch/hidden.rs:61`).
- **The echo row holds more than messages:**
  - isearch's string and what an input method composes after it (`echo.rs:1-2`, ADR 0158);
  - keys in progress, `C-x-` (`messages.rs:323`);
  - in a frame of two rows, the modeline's warnings (ADR 0063:76).

  Prompts are floats, not on the echo row (ADR 0241). A prompt's own messages end its answer's
  row (ADR 0076).
- **What may be echoed is guarded.** Around a secret buffer, echoed text is withheld or dropped
  (ADR 0063:96-123). `get-state`'s `echo` (ADR 0063) and the agent channel's `sight::echo`
  (ADR 0294) read the same `Status.echo`.
- **A float over a web page freezes the page** into a snapshot while it shows (ADR 0206, B3c).
- **Error colour exists:** `Face::DiagnosticError` (palette red, `crates/oso-render/src/theme/faces.rs:286`).
  oso bundles ten Lucide icons (`crates/oso-render/src/sprite/lucide/`), among them `x` and
  `triangle-alert`.

## Decision

### Part A: errors in an error face

- **A message gets a kind:** `Info` or `Error`. `Editor::error(text)` logs and echoes as
  `message` does, and marks the echo as an error. `Status` gains `echo_error: bool`.
- **The dispatcher's errors use it:** a failed command, an unknown command, a panic and an
  undefined key. Other call sites move one at a time, only where the text is a failure (the
  1,380 `message` calls are not audited at once).
- **Drawn as:** a mark, then the text, both in `Face::EchoError`. The mark is Lucide's
  `circle-x`, added beside the ten oso bundles, drawn as the sessions' marks are; until it is
  added, the mark is the text `✕`. A mark is needed because colour alone must not carry the
  meaning (WCAG 1.4.1).
- **`Face::EchoError`** takes `DiagnosticError`'s colour on the text's background, and keeps
  4.5:1 in every theme (ADR 0089's tier for secondary labels; a theme test checks it).
- **The next key clears it,** as it clears any message. `*Messages*` keeps the text as it is.
- **Nothing reaches the socket or the channel:** `echo_error` is drawn, not reported.

### Part B: messages as toasts (behind a setting)

- **`[ui] messages = "echo"`** (default) or **`"toast"`**.
- **A toast** is one float with ADR 0299's style, in `Layer::FLOAT` above other floats:
  - **Where:** the top-right of the selected window's text, under its header (ADR 0300). If
    the primary cursor's cell is under it, it goes to the bottom-right. While a float holds the
    keys (a floating terminal, a buffer float), it goes to that float's top-right.
  - **Size:** at most half the window's columns, and at least 30; at most 2 rows, wrapped, the
    rest cut with `…`. The whole text is in `*Messages*`.
  - **How many:** one. A newer message replaces it, as on the echo row.
  - **How long:** until the next key, as the echo row. There is no timer.
  - **An error toast** has its edge in `Face::EchoError` and the mark of part A.
- **What a toast shows is exactly `Status.echo`,** so the secret-buffer rules, `get-state` and
  the agent channel see no change. Screenshots and the agent's picture show the toast as they
  showed the echo row.
- **Over a web page,** a toast would freeze the page into a snapshot at every message. So
  while the selected window shows a page, the message goes to that window's header's right
  group (ADR 0300) instead of a toast.
- **The echo row stays in step B1** and keeps isearch and keys in progress. So toasts can be
  tried without moving anything else.
- **Step B2 removes the row** under `"toast"`:
  - isearch's string and its composition go to a one-row float at the bottom of the selected
    window, in ADR 0299's style;
  - keys in progress go to a small toast at the bottom-left;
  - a two-row frame's warnings go to the header.

  The frame then gains one text row.

### Performance

- Part A adds no cost. Part B's toast is one float: one rounded box, its shadow and one or two
  shaped rows, shaped only when the message changes, as the echo row is now.
- Budget: no change in `just perf`'s thresholds.

## Questions for the author (recommended answer first)

1. **Part A now, alone?** Yes: it is small and independent of the other ADRs (recommended).
2. **The error mark:** Lucide's `circle-x` as a sprite (recommended); the text `✕`; or colour
   only (fails WCAG 1.4.1).
3. **Toasts by default?** No. `[ui] messages = "echo"` stays the default until you have used
   toasts (recommended); or toasts by default once B2 lands.
4. **How long a toast stays:** until the next key, as the echo area (recommended); or also a
   timeout, as romacs' 2.5 s, which needs a timer and a frame.
5. **Several toasts:** one, replaced (recommended); or a stack of up to three.
6. **Over a page:** the selected window's header (recommended); or a toast anyway, which
   freezes the page for as long as it shows.
7. **Removing the echo row (B2):** only under `"toast"` (recommended); or never, keeping the row
   for isearch and keys even with toasts.

### Answers (the author, 2026-12-13, through the orchestrator)

1. Part A ships now, on its own.
2. The mark is Lucide's `circle-x` as a sprite. The SVG is added only after the orchestrator
   says yes; until then the mark is `✕`.
3. `[ui] messages = "echo"` stays the default until the author has tried toasts.
4. A toast stays until the next key, with no timer.
5. One toast, replaced by the next.
6. Over a page, the message goes to the selected window's header.
7. The echo row is removed only under `"toast"`.

## Changes to accepted ADRs

- **ADR 0063, "Messages":** a message has a kind, and an error is drawn in `Face::EchoError`
  with a mark. Under `"toast"`, the echo area's text shows as a toast. Its rules on what is
  withheld, logged and cleared hold unchanged.
- **ADR 0057, "Regions"** (B2 only): under `"toast"` there is no echo row, and a small frame
  gives up the header and then nothing more.
- **ADR 0158** (B2 only): isearch's composition is drawn in the search float, not on the echo
  row.
- **ADR 0026:** "the echo area is for messages only" already gave way in ADR 0063; nothing
  more.

## REVIEW.md gates

- **No control-socket or agent-channel change:** `Status.echo` is unchanged, and `echo_error`
  is not reported. If the author wants `get-state` to say a message is an error, that is a
  gate and a separate step.
- **New asset:** one Lucide SVG (ISC, as the ten already bundled). This is not a crate
  dependency, but I would ask before adding it.
- No `unsafe`, process or file writing.

## Pull requests

1. **A1:** `Editor::error`, `Status.echo_error`, the dispatcher's four paths, `Face::EchoError`,
   the `✕` mark. XS.
2. **A2:** the `circle-x` sprite and more call sites, each a failure.
3. **B1:** the toast float behind `[ui] messages`, placement, the page rule. The echo row stays.
4. **B2:** the row removed under `"toast"`: the search float, the keys toast, warnings in the
   header. This touches the input path (isearch and IME), so its e2e flows run.
5. **Docs:** `docs/user/ui.md`'s echo area section and `docs/user/daily-use.md`'s `[ui]`.

## As built

### B1: toasts (2026-12-14)

Built as ADR 0315's step 8a, on its tell anchor. What differs from the decision above:

- **Where:** the anchor is the buffer float's inner cells while it shows and holds the keys,
  and otherwise the selected window's gutter and text, as an ask's anchor is, for 30 columns:
  a window with fewer than 34 columns or 5 rows gives the editing area, and the tiled area
  where that is too narrow too. The toast sits a column in from the anchor's right edge, on its
  top row, and on its last row while the primary cursor's cells are under it. On the frame's
  top row, where a panel would hang from the frame's edge, it floats a row lower. Its shadow is
  cut to the anchor.
- **Over a web page:** while the selected window shows a page and no buffer float holds the
  keys, the message stays on the echo row (ADR 0315, Q7), in place of the header's right group.
- **What the echo row keeps:** keys in progress, an undo's progress, a jump's line and
  isearch's, which are not messages (`Status::echo_is_message`). While a toast shows a
  message, the row shows only a small frame's warnings; a search's line comes back with the
  next key, as on the echo row, where a message takes its place until then.
- **Look:** the list's fill (`FloatFill::Surface`), the text in `Face::Text`, a column of
  padding a side and none above or below, over every other float. A row ends after its last
  space where the next word would not fit; a word longer than the row breaks inside it. The
  error's mark is the text `✕` until part A2's sprite.
- A theme test checks the text at 4.5:1 and the error's mark at 3:1 on the toast's fill.

### A2: the error's mark as a sprite (2026-12-18)

- **The mark is Lucide's `circle-x`,** from `lucide-static` 1.88.0 like the other icons
  (`crates/oso-render/third-party.md`). It is Feather's `x-circle`, so it is MIT, under the
  same licence file. It is `Sprite::Error`, the character `✕`, which no other mark uses: a
  failed session's `✗` stays `x`.
- **Where it is drawn:** on the echo row and in a toast, where the producer placed it, as the
  modeline's sessions' marks are. `Status.echo` holds no mark, so `get-state` and the agent
  channel see no change, and `[ui] marks = "text"` draws the character as before.
- **Size:** as other state marks, it spills into the space after it. So the drawn mark has a
  second space, which keeps a gap before the text; as text it keeps one.
- **Public API:** `oso_render::Sprite::Error`.

### A2: more call sites as errors (2026-12-18)

- **The rule** (the author's choice): a message becomes `Editor::error` only where it carries
  an underlying error, what an operation gave back as its `Err`: I/O, a process or a thread
  that did not start, git or `gh`, a regex that does not compile, an edit, a prompt or a split
  refused. Its text is unchanged.
- **What stays a message:** a reason oso's own checks give, such as "Nothing here to stage" or
  "Last page", and an `Err` that holds either kind. `Editor::note` and the unlogged messages
  are left as they are.
- **First, the app's own code** (`crates/oso/src/app`, but sessions, dictation and terminals):
  55 calls, in the browser and its updater, git, dired, reviews, images, loads and reloads,
  servers, the agent channel's start and the completion history.
- **Then the rest:** 53 calls, in sessions, spaces, worktrees and session hosts, native
  sessions' prompts, floats, permissions and prompt history, terminals, dictation's fix,
  emergency copies, the dispatcher's branch list and held commands, and `oso-core`'s completion
  popup. Commands that return their error already showed it as one (part A).

### B2a: the keys tell (2026-12-18)

The first step of B2, with the echo row still there. Under `"toast"`:

- **What it shows:** keys in progress (`C-x-`) and an undo's progress
  (`Status::echo_is_tell`). They are not messages, and the author chose that an undo's progress
  goes with the keys. isearch's and query-replace's lines stay on the echo row until the search
  card (B2b).
- **A jump's line** shows where a message's toast does, at the top right, and is never an
  error (`Status::echo_is_message` says so for it). The author chose this after the window run:
  at the bottom left it lay over the column where a line jump's labels are, and it would have
  moved over the first rows' labels, as the jump leaves the cursor on the bottom row.
- **Where:** in the tell's anchor, as a toast is, at its bottom left, a column in from the
  edge. While the key list after a prefix shows, there is no tell of the keys, as the list's
  first row says them (since 2026-12-19,
  [ADR 0117](0117-menus.md#the-key-list-in-plain-words-as-amended); first it sat just above the
  list). While the primary cursor's row is one of the tell's rows, it is at the
  anchor's top left. The row counts, not the cell, as the author chose: a cursor at a line's
  start is left of the panel, which would cover the rest of its line. A selected page keeps the
  echo row, as for a message (ADR 0315, Q7).
- **Look and size:** a toast's: the list's fill, the float edge, a column of padding a side, as
  wide as its text needs up to half the anchor's columns or 30, and two rows at most. It is
  never an error.
- **One at a time:** keys in progress take the echo line's place, so a message's toast and the
  keys tell never show together; the message comes back when the keys end, as on the echo row.
- **The echo row** keeps only a small frame's warnings while the tell shows its line.
- **Public API:** `Status::echo_is_tell`. `get-state`'s `echo` and the agent channel are
  unchanged.

### B2b: the search card (2026-12-19)

The author chose the recommended answer to each of the plan's three questions (2026-12-19,
through the orchestrator).

- **What it shows:** isearch's and query-replace's line, the same text the echo row showed, in
  a one-row card (ADR 0315's ⑥) while either is under way, under `[ui] messages = "toast"` only.
  The echo row then keeps only a small frame's warnings.
- **Where:** on the card anchor's last row, its panel a column in from each side and its line
  a column in from that, as the key list's. While the primary cursor's row is that last row,
  the card goes to the anchor's top row, below the frame's top edge where the anchor starts at
  it, so that it covers no match (the author's Q1). A selected page with no buffer float keeps
  the echo row, as for a message (ADR 0315, Q7).
- **A message during a search** shows as a toast, and the card keeps the search (Q2):
  `Status::search` holds the card's line whatever `Status::echo` says. Toasts are placed beside
  the card: the keys tell on a card at the bottom, a message's toast below a card at the top.
- **What an input method composes** in a search is drawn in the card, underlined as it was on
  the row, and the cell it gives the input method for its candidates is the card's (ADR 0158's
  change above). `Status::search_composed` says where in the line it is.
- **The card's look** is the row's line as it was (Q3): a title chip, the count at the right
  and key hints on its edge could come later.
- **The editor knows the setting:** `Editor::set_toasts`, from the settings on every look;
  `Editor::search_card` places the card, for drawing and the input method alike. B2e lays the
  frame out without the echo row with it.
- **Public API:** `Editor::set_toasts`, `Editor::search_card`, `Status::search` and
  `Status::search_composed`. `get-state`'s `echo` and the agent channel are unchanged.
- **e2e:** `isearch.rs` gains a flow under toasts: a Japanese composition's cell is on the
  window's last text row, `echo` is as it was, and a commit searches.

### B2e: no echo row (2026-12-19)

- **Under `"toast"` the frame has no echo row,** on one grid of cells or as cards, where the gap
  over the row goes too, and the windows take its cells. `Editor::set_toasts` lays the frame out
  again when the setting changes, so a change applies at once, and the row is back under
  `"echo"`. `FrameLayout::echo` is then a rectangle of no rows at the frame's bottom.
- **A small frame** follows "Changes to accepted ADRs": two rows hold a header and text, and
  the header has the warnings; one row holds text. However a frame of split windows shrinks,
  the selected one keeps its header, so none needs the row for its warnings. (The plan for B2's
  steps, in no ADR, had kept the row in a frame too short for a header. There is no such frame
  but that of one row, which never had an echo row.)
- **A message its anchor has no rows for,** as in a window of one text row, is cut to the rows
  there are, with `…`. Before, one of two rows there went on the echo row. `*Messages*` has what
  `Editor::message` and `Editor::error` say whole, but by ADR 0056 not what `Editor::echo` and
  `Editor::echo_error` say, as an undefined key's message, which may quote what was typed.
- **A search card too narrow for its line** keeps what was typed, which B2b cut off at the
  line's end. `[migemo]` goes first, then the label is cut with `…` until the string has 8
  cells, as on a page's ask line (ADR 0323), then the string's start; the count has what is
  left, and a longer reason is cut with `…`. A failing search says so in any width, by the
  label's first word or, where that has no room, by `✕`. `get-state`'s `echo` is whole.
- **What shows nowhere:** a message in a frame of one row whose window shows a page, as the
  status chip has that row, or in a frame too narrow for a letter and the toast's sides.
  Neither frame is of use, and the first had no echo row before.
- **Over a selected page** the rest of what read on the row is in ADR 0323's "B2e".
- **Public API:** unchanged. No `unsafe`, dependency or asset.
- **e2e:** `config.rs` gains a flow: the window takes the row when the file says `"toast"`, what
  `get-state` says of messages and prompts stays, and the row comes back with `"echo"`.

### Docs (2026-12-19)

- The echo area section is in `docs/dev/ui.md`; there is no `docs/user/ui.md`, which step 5
  named. It says what shows where under `"toast"`, over a page too, and so do its passages on
  the frame, a page's chips and a frame of two rows.
- `docs/user/daily-use.md` says it for the person, under "Messages as toasts". Where the rest of
  both files says "the echo area", what stands for it under `"toast"` is meant, so those passages
  stay as they are.

## Verification without window runs on the MacBook

- **Scenario tests:** an undefined key, a failing command, an unknown id and a panic set
  `echo_error`. A plain message does not. The next key clears it, and the wheel does not.
- **Unit tests:** toast placement as a pure function (cursor under it, a float holding the
  keys, a page in the selected window, narrow windows), wrapping and the cut to 2 rows.
- **Scene tests (fake atlas):** the error face and mark on the echo row, and the toast's box,
  edge and faces.
- **Theme test:** `EchoError` keeps 4.5:1 in every theme.
- **Secret buffers:** the existing tests of what is withheld, run with `"toast"` as well.
- **On the Mac mini, with your OK:** for B2, the e2e flows for isearch, IME and messages;
  `verify-in-app` screenshots of a toast and an error at 1x and 2x.

## Consequences

- Errors stand out at once (part A), at almost no cost.
- With toasts, messages appear where the eye already is, and a frame gains a row after B2. A
  toast can cover a little text; it moves away from the cursor but not from what the eye reads.
- Two ways to show messages must both keep the secret-buffer rules. They read the same
  `Status.echo`, which keeps that to one place.

## Alternatives considered

- **Toasts that stack and time out, as romacs':** they keep more on screen, but add a timer,
  frames when nothing happens, and messages that vanish while the person looks away.
- **A coloured background for the whole echo row on an error:** very visible, but it reads as an
  alarm for "Search failed", and the row's background would be a new surface to theme.
- **Kinds for every message at once:** complete, but it means auditing 1,380 call sites in one
  change. The dispatcher's four paths cover most failures a person sees.

## Done words and a toast's width, as amended

Amended by the author, 2026-12-21, from pictures. Under `"toast"`, `Mark set` covered the text
as long as a question about trust did, until the next key, and a long message was a band across
half the window. What holds now:

- **Done words.** `Editor::done`, `Editor::done_unlogged` and `Editor::echo_done` say a done word,
  in every other way as `Editor::message`, `Editor::message_unlogged` and `Editor::echo` say a
  line. Under `"toast"` it shows dim, in `Face::Prompt`, in the selected window's header: left of
  the right group, a blank before it and two after, where the blanks between the groups hold it,
  and otherwise in place of the project and the space ([ADR
  0314](0314-what-the-pane-header-shows-beyond-0300.md), "A done word, as amended"). Where
  neither holds it, it is a toast with Part B's look. It goes after 1.5 s or at the next key,
  whichever is first: one wake and one frame a word, as the cursor's flash takes. The echo area
  keeps it until the next key, so `get-state`, the agent channel, `*Messages*` and the log see no
  change; only the drawing ends early. In a buffer float that holds the keys, and over a web
  page, it is a toast as any message, over a page until the next key. Under `"echo"` nothing
  changes. "There is no timer" holds for every other message.
- **The rule a done word meets**, in `Editor::done`'s doc comment, so the author of a new
  message decides at the call: all three of (1) it answers the person's own key at once, and is
  no news that comes later; (2) the command did exactly what it always does, with no refusal,
  failure, limit or partial act; (3) nothing is lost if it is never read: it names no key to
  press next and no choice, and says nothing of secrets, trust, agents, saving or restarting. In
  doubt it is a message, so a message nobody thought about stays as visible as before. The words
  said so first: `Mark set`, `Mark deactivated`, `Mark popped`, `Mark saved where search
  started`, `Quit`, the keyboard macro's `Defining keyboard macro...` and `Keyboard macro
  defined`, a major mode's name and a minor mode turned on or off, `Truncate long lines …`, inline
  images, Org's links and emphasis markers and a session's pictures' thumbnails on or off,
  `Theme: …`, the text's size, a page's zoom, Org's fold words (`FOLDED`, `CHILDREN`, `SUBTREE`,
  `OVERVIEW`, …), `Winner undo (2 / 5)` and `Winner undid undo`, `*Spaces*: 40 columns`,
  `Copied …` of a commit, a pull request's or an issue's address and a page's address, dired's
  `3 marks removed` and `(Wraparound for next marked file)`. `Agent comments folded` and the
  copies of an agent's reply or answer stay messages, by (3).
- **A toast's width.** Part B's "at most half the window's columns, and at least 30" is now: at
  most 40%, at least 30, and no wider than two rows as even as they can be need. An error's toast
  keeps half. oso's own words that two rows of 40% do not hold take up to half, so none is cut
  more than before. What is at point, a diagnostic or a link's target, which
  `Editor::echo_at_point` says, keeps to 40%: it is the long line that comes most often, and a
  diagnostic's first line is whole in `M-g d`. The floor of 30 columns stays, so a window of up
  to 61 columns sees no change. The keys tell keeps half.

## Notices go by themselves, as amended

Amended by the author, 2026-12-25. A toast such as `fix-login is done` stood at the top right all
the time: it stayed until the next key, and the author often only reads. **This changes the
author's answer of 2026-12-13, "A toast stays until the next key, with no timer", for notices
only.** For every other message that answer holds. What holds now:

- **A notice** is news from the background that no key of the person's caused. It goes after 5 s,
  or at the next key, whichever is first.
- **An error** stays until the next key, as before. So does **the answer to the person's own key**,
  however late it comes. **Done words** keep their 1.5 s in the header.
- **What is a notice:**
  - a session needs input, failed, is ready for review or is done, and the lines that count
    several;
  - a request no longer waits for the person, as its `claude` stopped waiting by itself;
  - what an agent did that asked the person nothing: it archived or renamed a session, started or
    resumed one without asking, made a space or added a repository without asking, closed a space
    or will once its turn ends, or set a wake rule. After the person's `y`, the same line answers
    their key, so it stays.
- **What stays, though no key is behind it:** a failure, a refusal or a loss; what asks for a key,
  as an agent's question; an agent's restart; an orchestrator's answer to a request; `Reloaded …`,
  as nothing else says that the text changed; a language server's own words; and what oso says as
  it starts, or of its updater and the agent channel. One exception: the end of a run that failed is a notice, as the
  header keeps the failure in view ([ADR 0361](0361-running-builds-and-tests.md), step 2e).
- **The call says which it is:** `Editor::notice`, in every other way `Editor::message`. Its doc
  comment has the rule. In doubt a line is a message, so one nobody thought about stays.
- **The 5 s count only while the person can see it:** oso's window is in front and not hidden, and
  no keys in progress show in the line's place. Otherwise the notice waits, and has its whole 5 s
  once it is back in sight. If oso is in front and the person is away from the desk, it goes.
- **One that needs the person goes too:** `*Spaces*` keeps showing that the session needs input,
  and the notice asked the system for attention. Since later that day it asks nothing on macOS
  ([ADR 0121](0121-agent-sessions-and-spaces.md), "No bounce, and words apart from the system's sign,
  as amended"): there the header's mark and `*Spaces*` alone keep saying it.
- **Both settings:** the rule is the same under `"echo"` and `"toast"`.
- **The line itself goes,** not only its drawing, unlike a done word. So `get-state`'s `echo` and
  the agent channel say nothing after it, as after a key. `*Messages*` and the log keep the text.
- **Cost:** one wake a notice, and one frame, or the few of its toast's fade (ADR 0299). No timer
  runs while no notice is in sight.
- **Public API:** `Editor::notice`, `Editor::notice_said` and `Editor::notice_over`.

## An error's words are in the text's colour, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). Part A has the mark and the text both in
`Face::EchoError`, while a toast's words were in the text's colour from the start. A whole line in red is harder to read, and
the echo row and the toast said the same error in two ways.

- **Only the mark is in `Face::EchoError`,** and a toast's edge as before. The words are in the text's colour, on the echo row,
  in a toast and over a web page.
- What makes a line an error, how long it stays and what the socket and the channel say of it stay as they are.

## Only real failures are errors, as amended

Amended on 2026-12-25 (the author, from pictures of toasts, through the orchestrator). A mistyped key and the end of a
buffer had the error's look, while a save that failed looked like any message.

**This takes back two rules:** part A's, by which every error of the dispatcher is drawn as one (2026-12-13), and in A2
the regex that does not compile (2026-12-18). What holds now:

- **An error says that something went wrong,** and the person must know: an operation gave back an error, a command
  panicked, or text is not safely on the disk.
- **A refusal is a message:** "End of buffer", "No match", "Buffer is read-only". So is an undefined key, an unknown
  command and mistyped input, such as a regex that does not compile in query-replace.
- **Saving:** a save that is refused or fails is an error. So is one that wrote the file but lost its quarantine
  flag, or that the disk did not confirm; its words say that the file was written. "Wrote …" and "(No changes need to be
  saved)" are messages.
- **A command says which it is:** `CommandError::new` is a refusal and `CommandError::failed` a failure. Commands
  mostly refuse, as what can fail runs in the background. So beside saving, only the registers' list that could
  not be shown and two of trust's answers are failures.
- **Not done here:** some failures in the background are still plain messages, such as "Dictation could not start".
- **The other calls of A2 stay errors,** those for a refused edit, prompt or split outside commands too.
- How an error looks, how long it stays and what the socket and the channel say of it do not change.
- **Public API:** `CommandError::failed` and `CommandError::is_failure` come; `Editor::echo_error` goes, as nothing
  that is only echoed is an error now.

## The keys tell says what the prefix is for, as amended

Amended on 2026-12-25 (the author, from pictures, through the orchestrator). B2a has the keys alone, `C-x-`. The key list says
what a prefix is for, but only after its delay.

The author decided:

- **The words come after the keys,** `C-x-  Files, buffers, windows`: the keys bold, the words in the quiet colour, two cells
  between them.
- **They are those of the key list's title row** ([ADR 0117](0117-menus.md#the-key-list-in-plain-words-as-amended)): oso's own,
  or the person's in `[key-list.labels]`.
- **Nothing else is said there,** as that `C-h` shows the list. A prefix without words shows its keys alone.

Proposed with it, and accepted by the author on 2026-12-25:

- **Whole or not at all.** Where the keys and the words do not fit on one row, the keys show alone. The words are never cut or
  wrapped.
- **Past half the window.** With its words the tell may be as wide as its anchor, a column in from each side, not half of it. So
  `C-x` has its words in a window split in two.
- **The echo row says them too,** by the same rule, and so does the chip over a web page.
- **Keys alone where no key list may show:** in a prompt or a menu, during a replay or `describe-key`, and while the keys are
  withheld around a secret. `[key-list] enabled = false` turns off the list, not the words.

As before:

- The tell gives way to the key list. On the echo row the line stays as it is while the list shows.
- `Status::echo` stays `C-x-`, so `get-state` and the agent channel say what they said. The words are the frame's alone.

## A larger toast, and a sign for an error, as amended

Amended on 2026-12-25 (the author, from pictures of drafts, through the orchestrator). A toast's text was as large as a
buffer's, in a panel that touched it above and below, so it was easy to miss. The error's crossed circle was thin, in a
pale red.

**This takes back:** B1's look (text on the frame's cells, a column of padding a side and none above or below) and its place
(a column in from the right edge, on the anchor's top row); and A2's mark, its size and the reason for its colour's floor.

- **The text is 1.2 times as large,** in the scaled font that headings have (ADR 0246). It takes one or two rows, as before.
- **Room and place, in points:** 10 on each side of the text, and 11 between the box and its anchor's edges. The box is
  placed in pixels, off the frame's cells. While the cursor is in a cell it covers, it goes to the bottom.
- **The shares of its width stay,** 40% or half, now of its anchor's points. The floor is 30 columns of a buffer's cells, so a
  narrow window's toast is no wider than it was, and holds less text.
- **An anchor too low for two rows of it** has the toast as it was, on the frame's cells.
- **Over a web page** a message's chip has the same text, room and place.
- **The keys tell and the echo row's text** stay as they are.
- **An error's mark is a circle with "!",** Material Design Icons' `alert-circle-outline` 7.4.47, as released (Apache 2.0). The
  circle is nine tenths of its row high. The echo row has it too, so one message has one sign. As text, and over a web page,
  which draws no image, it stays `✕`.
- **A failed session keeps its own mark,** in *Spaces*, the header and a transcript. That mark says how something ended, in a
  list one reads down. A toast's sign says "look here" about a line that explains itself.
- **`Face::EchoError` has a red of its own,** fuller than the one words are read in: `#f4473f` in `dark`, `#d3222a` in `light`,
  `#ff7a70` in `dusk`. On a toast's fill they are 4.8:1, 4.8:1 and 3.5:1. Its floor is 3:1, WCAG's for graphics, no longer
  4.5:1: only a mark and an edge have been in this face since an error's words took the text's colour. Words in it would need
  4.5:1 again.
- **Public API:** `PaneRows::Boxed` in `oso-render`; `FrameLayout::cell_sizes`, `FrameLayout::points` and
  `PixelGrid::with_line` in `oso-core`.

## A narrower toast with all its rows, as amended

Amended on 2026-12-25 (the author, from pictures of drafts, through the orchestrator). In a wide window a toast of 40% or half
of it was a band across the text, and a long error lost its reason after two rows.

**This takes back:** B1's "at most 2 rows" (accepted 2026-12-13); the shares of the anchor's width as a toast's usual width (40%,
or half for an error and oso's own words, 2026-12-21), which are now its limit in a narrow anchor; and "one or two rows" of the
section above. It holds for what is at point too.

- **At most 420 points wide,** or 30 columns of a buffer's cells where those are more, as with a large font. The shares hold
  where they are less: 40% for what is at point, half for an error and for oso's own words, which take that half before another
  row. Rows are as even as they can be, but an error's, and no row breaks a word that a row holds.
- **As many rows as the text needs,** at most those its anchor holds with the room around the box. The last one ends with `…`
  where text is left out. A message has at most 4096 bytes, so laying it out has a bound.
- **The cursor's row stays free.** A toast of one or two rows moves to the other end of its anchor when it covers the cursor's
  cell, as before. A taller one does so when it covers any of the cursor's row. If it fits at neither end, it is on the side of
  that row with more room, cut to it.
- **A path that no row holds is `…/` and its last name.** That is a word that starts with `/` or `~/`, after a quote or a bracket
  or none. One that a row holds stays whole. Only the drawing is short: `*Messages*`, `get-state` and the agent channel have the
  message as it was said.
- **One toast shows at a time,** as before, so none is stacked under a tall one. One that fades has layers of its own: a panel is
  drawn in all of its anchor, and the renderer takes no two that overlap in one layer.
- **Over a web page** the same holds. The page has no cursor to keep free.
- **In an anchor too low for a box** a message is on the frame's cells, with the rows the anchor has, 420 points wide at most.
- **The keys tell stays** as it is: half its anchor and two rows.
