# 0315. Where floats appear, what they say, and how they are answered

- Status: Accepted (the author, 2026-12-13, through the orchestrator): every question as
  recommended, (a); Q7 as put again for a selected page with no header. Amended 2026-12-14
  (step 3): the window's gutter and text, a 5-row minimum, and the tiled area past a too
  narrow editing area; (step 6) defaults filled, taken or said; (step 8) two pull requests,
  and a tell's and a card's anchor. Amended 2026-12-15 (step 11, the orchestrator on the
  author's delegation): each float on its anchor's grid under cards; (step 9, the author's
  answers through the orchestrator) one-row asks over a selected page on the echo row; (the
  author's choice, through the orchestrator) `⚠ Agent asks` blinks, in "The waiting question's
  mark blinks, as amended", below; amended by 0323 (under `[ui] messages = "toast"`, a selected
  page's one-row asks and messages are chips over the live page, and 0301's B2 goes ahead);
  amended 2026-12-24 (the author, from pictures): the keys are on a float's last row, inside its
  frame, not on its bottom edge (step 5);
  amended by 0325 (the picture viewer leaves the Spaces pane free) and 0328 (a selected page has a
  header; its messages and asks go where they went).
  Amended 2026-12-25 (the author, from pictures): completion takes 44% of its anchor, from 72 to 96
  columns, and it and the date prompt open a seventh of the way down it; so do prompts and the key
  list, which share their row, while menus stay centred ([ADR 0076](0076-completion-and-m-x.md#smaller-and-higher-as-amended)).
  Amended 2026-12-25 (the author): menus open on completion's row too, and are centred only from side to side
  ([ADR 0117](0117-menus.md#menus-without-chips-as-amended)).
  Amended 2026-12-19 (the author's choice, from pictures): completion on a window too narrow for
  it, in "Completion on a narrow window, as amended", below; (the same day, the author's choice,
  from pictures) the key list after a prefix opens where completion does, in "The key list, as
  amended", below; (the same day, the author's choice, from pictures) a float opened from a
  composer is placed on the whole conversation, in "From a docked window, as amended", below.
  Amended 2026-12-20 (the author's choice, from pictures): an edge with more keys, in "A list with more
  keys, as amended", below.
  Amended 2026-12-20: a request names its asker in every window, in "Where an asker has no room,
  as amended", below.
  Amended 2026-12-22 (the author, 2026-12-22): what the person's own command asks is placed on the
  editing area, whichever window is selected, in "Asks on the editing area, as amended", below,
  which replaces two amendments of 2026-12-19 for these floats. Amended by 0353 (2026-12-24): the
  questions' float has its title and keys inside it.
  Amended 2026-12-25 (the author, from a picture): what the person's own command asks is centred beside the Spaces pane,
  in "Asks beside the Spaces pane, as amended", below, and so are views, in "Views beside the Spaces pane, as amended".
  Amended 2026-12-25 (the author, 2026-12-25): what the person went to takes their next key, in "A going takes
  no wait, as amended", below, which every ADR's quiet wait before an answer now follows.
  Amended 2026-12-25: `C-c C-j` goes to sessions too, in "One key for all that waits, as amended", below.
  Amended by 0241 (the author, 2026-12-25): a prompt with no list takes 68 columns, not 60% of its anchor, and a
  typed text's answer grows to 3 rows.
  Amended by 0121 (2026-12-25): a question that waits out of sight is told again, by "A wait is told until it is
  answered, as amended".
  Amended 2026-12-25 (the author's choice, from pictures): one chip in the header says who waits, in "A chip says what
  waits, as amended", below, and blinks as `⚠ Agent asks` did. Amended by [0393](0393-a-session-tells-the-person.md), 2027-01-02: `C-c C-j`
  goes to what a session told the person, once nothing waits for an answer
- Date: 2026-12-13

## Context

The author wants the layout of oso's floats designed as a whole before more of them are built
(2026-12-13, through the orchestrator). Each float so far was decided by its own ADR, and each
picked its own place, its own keys and its own words. ADR 0299 gave them one frame; this ADR
gives them one layout and one answer model. The browser's page layout (another session) and
the pane cards (ADR 0298) follow it where they touch floats.

### Sketches of the proposal

Four sketches come first. They show places, not one moment: several of these floats never
show together.

**A. The places, in one window.** Every float is placed in an *anchor*: the window it is
about (the selected window, or the window of whoever asks). The numbers are the families
below.

```
╭─ main.rs · oso ─────────────────────────────────────── header ─╮
│ fn main() {                           ╭──────────────────────╮ │  ⑤ tell: a toast at the
│     let x = 1;                        │ ✓ Saved main.rs      │ │    anchor's top right
│                                       ╰──────────────────────╯ │
│   ╭─ Find file ──────────────────────────────────────╮         │  ① ask: centred on the
│   │ ~/src/oso/                                       │         │    anchor, at the
│   │ ┌──────────────────────────────────────────────┐ │         │    completion row; the
│   │ │ crates/█                      ↵ crates/oso/  │ │         │    default shown dim
│   │ └──────────────────────────────────────────────┘ │         │
│   │ 3/120                                            │         │
│   │ ▌crates/oso/                                     │         │
│   │  crates/oso-core/                                │         │
│   ╰─ RET open · TAB insert · C-g leave ──────────────╯         │  keys on the bottom edge
│     foo.ba█                                                    │
│       ╭──────────────────╮                                     │  ③ at point: under the
│       │ bar      fn()    │                                     │    cursor, unchanged
│ ╭─ C-x ──────────────────────────────────────────────────────╮ │  ⑥ card: the key list,
│ │ b switch-to-buffer   f find-file   4 +other window   …     │ │    the search line, at
│ ╰────────────────────────────────────────────────────────────╯ │    the anchor's bottom
╰────────────────────────────────────────────────────────────────╯
```

**B. A browser area at the right.** The selected window, `main.rs`, is too narrow for a
completion float, so the anchor falls back to the *editing area*: the tiled area less the
browser area (ADR 0234, 0253). Nothing reaches the page, so it stays live. Views (②) are
centred on the editing area too.

```
 ┌─────────────── editing area ───────────────┐ ┌──── browser area ─────┐
 │╭─ main.rs ────────╮ ╭─ notes.md ──────────╮│ │╭─ example.com ───────╮│
 ││    ╭─ Switch to buffer ──────────────╮   ││ ││                     ││
 ││    │ ┌──────────────────────────────┐│   ││ ││  live page:         ││
 ││    │ │ ma█                          ││   ││ ││  no float of the    ││
 ││    │ └──────────────────────────────┘│   ││ ││  editing area       ││
 ││    │ 2/14                            │   ││ ││  reaches it         ││
 ││    │ ▌main.rs                        │   ││ ││                     ││
 ││    │  Makefile                       │   ││ ││                     ││
 ││    ╰─ RET switch · C-g leave ────────╯   ││ ││                     ││
 │╰──────────────────╯ ╰─────────────────────╯│ │╰─────────────────────╯│
 └────────────────────────────────────────────┘ └───────────────────────┘
```

**C. The page is the selected window.** A selected page has no header: it fills its window
inside the focus edge. A one-row ask about the page, such as find in page, reads where
isearch reads (the echo row today), so nothing covers the page and it stays live (top). A
float with a list covers the page and, until floats can be drawn over a live page, freezes it
into a snapshot (bottom). Its place is the same either way.

```
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃   the live page, its matches marked inside the page                  ┃
┃                                                                      ┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
 Find in page: kanji█   2/9                        RET next · C-g leave    ← the echo row, as isearch

┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃░░░░░╭─ Open address ───────────────────────────────────╮░░░░░░░░░░░░░┃
┃░░░░░│ ┌──────────────────────────────────────────────┐ │░░░░░░░░░░░░░┃
┃░░░░░│ │ https://ex█                                  │ │░░░░░░░░░░░░░┃
┃░░░░░│ └──────────────────────────────────────────────┘ │░░░░░░░░░░░░░┃
┃░░░░░│ 3/40                                             │░░░░░░░░░░░░░┃
┃░░░░░╰─ RET open · C-g leave ───────────────────────────╯░░░░░░░░░░░░░┃
┃░░ snapshot today; the live page once floats can be drawn over it░░░░░┃
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
```

**D. Requests from others.** A request is drawn in the asker's window and takes no key by
itself. The source is a chip on the top edge, in the request accent. In a window that is not
selected, a request is only a notice.

```
┌─ selected: session "fix-ci" ────────────────┐  ┌─ not selected: "docs" ──────────┐
│╭─ fix-ci ──────────────────────────────────╮│  │╭─ docs ────────────────────────╮│
││ ● I will run the tests in both crates.    ││  ││ ● Reading the ADRs…           ││
││ ╭─ Which crates? ───── ◆ Claude fix-ci ─╮ ││  ││                               ││
││ │ Scope   Which crates should I test?   │ ││  ││                               ││
││ │  1 ☑ oso-core                         │ ││  ││                               ││
││ │  2 ☐ oso-render                       │ ││  ││                               ││
││ │  ✎ Other…                             │ ││  ││                               ││
││ │                                       │ ││  ││                               ││
││ ╰─ ↵ Send 1 · 1-9 pick · q hide ────────╯ ││  ││ ⚠ waits on you · C-c C-j      ││
││ ╭─ ⚠ waits on you ──────────────────────╮ ││  ││         ╭────────────────────╮││
││ │ █                                     │ ││  ││         │ ✎ draft · "…" · i  │││
││ ╰─ C-c C-c answers the request ─────────╯ ││  ││         ╰────────────────────╯││
│╰───────────────────────────────────────────╯│  │╰───────────────────────────────╯│
└─────────────────────────────────────────────┘  └─────────────────────────────────┘
```

And a request asked through the question float, with its source and its keys:

```
  ╭─ Remove a worktree ─────────────────────────── ◆ Agent worker-3 ─╮
  │ Remove worktree "float-layout" and keep its branch? 2 commits    │
  │ are not on main.                                                 │
  │                                                                  │
  │                         ⟨ y ⟩ remove   ⟨ n ⟩ keep   ⟨ ? ⟩ details │
  ╰─ C-g leaves it waiting ──────────────────────────────────────────╯
```

### What oso has today

From the code at `origin/main` (2026-12-13) and the accepted ADRs. "Built" says whether the
code has it; four accepted ADRs on floats are not built yet (0299's style and motion, 0301's
toasts, 0308's floating composer, 0310's questions float).

| # | Float | Built | Where (anchor, size) | What it shows | Answered by | Takes keys | Covers |
|---|---|---|---|---|---|---|---|
| 1 | **Prompt** (text, number, passphrase, draft) 0072, 0075, 0241 | yes | tiled area, centred across; top on the completion float's top row; 60% of columns, ≥ 40; moves up when short; the PDF search sits low | label (≤ 3 rows), answer field, ` [message]`, `[2]` depth; default hidden | `RET`, `C-g`, `M-p`/`M-n` (`M-n` inserts the default); mouse dropped | yes, modal | windows beneath, hollow cursor |
| 2 | **Question** (y/n, y/n/w) 0072, 0075, 0220, 0221, 0248 | yes | as 1; the label takes up to half the rows | label, key chips with verbs; `Agent:` or `Page HOST says` prefix | `y`, `n`, `w`, `?` (agent details); `C-g` runs nothing, or refuses for a minute (0220); `RET`/`SPC` never | yes; an agent's waits 500 ms quiet | as 1 |
| 3 | **Completion** (`M-x`, `C-x b`, files, xrefs, kill list) 0076, 0236 | yes | tiled area, centred both ways; 62%, ≥ 40; 18 rows fixed; preview column when wide | count `n/N`, label, field, rows with annotations, preview | `C-n`/`C-p`, `TAB`, `RET` (selected), `M-RET` (typed), `C-g` | yes | as 1 |
| 4 | **Date prompt** 0193 | yes | the completion place, 8 calendar rows | month grid, today and default marked | `S-arrows`, `<`/`>`, `RET` (empty gives the default), `C-g` | yes | as 1 |
| 5 | **Menu** 0117 | yes | tiled area, centred, fitted to content | title, describe line, grouped heads with key chips, `q quit`, marked default | head keys, `RET` (default), `q`/`C-g`; foreign key warns, exits or runs; mouse dropped | yes | windows; never with a prompt |
| 6 | **Key list** (after a prefix) 0117 step 6 | no | frame bottom, full width, above the echo row, ≤ ¼ of the rows | keys and names, pages | none: keys go on; `C-h` pages | no | bottom rows of every window |
| 7 | **Buffer float** (`*usage*`, side questions, result lists, `*Pages*`, bookmarks, tasks) 0193, 0239, 0253 | yes | tiled area, centred, 100 cols/75% × 30 rows/60%; or the completion place | the buffer; no title, no key hint | its mode's keys; `q`/`C-g`; any other key closes it and acts beneath; press outside closes | yes (selected window) | windows; hidden under a prompt, menu, search |
| 8 | **Floating terminal** 0202, 0268, 0297 | yes | tiled area: top, centre or bottom (`C-M-p` cycles); 62% × 62%, ≥ 100 cols | the terminal; a name pill planned (0300) | the terminal's keys; oso's other keys hide it and act beneath; press outside hides | yes | windows; hidden under a prompt |
| 9 | **Completion popup at point** 0238 | yes | selected window, under the cursor row or above; ≤ 60 cols, ≤ 10 rows | candidates, annotations, first row marked | `C-n`/`C-p`, `TAB`/`RET`, `C-g`; typing narrows; click inserts | no (a transient keymap) | text near the cursor, never its row |
| 10 | **Hover at point** | yes | as 9; ≤ 80 × 20 | the server's Markdown, its name dim | `C-v`/`M-v`, `C-g`; any command or press closes | no | as 9 |
| 11 | **Echo row** 0063, 0301 A | yes (not a float) | frame bottom | messages, errors with `✕`, keys in progress, search | the next key clears it | no | nothing |
| 12 | **Toast** 0301 B | no | selected window's top right, under its header; bottom right if the cursor is there; ≤ ½ the columns, ≥ 30, ≤ 2 rows; over a page: the header's right group | the echo's text; error edge | the next key clears it | no | text at the top right |
| 13 | **Request block and line** (a native session's permission) 0182, 0309 | yes (docked) | docked in the session window: the line takes the empty composer's place | block in the transcript; ` y allow  n deny  N deny, saying why  RET its input  i write` | `y`/`n`/`N`/`RET`/`i`; `C-g` leaves, the request waits; no digits | point moves there by itself (not with a Japanese input source) | nothing (carved rows) |
| 14 | **Questions float** 0310 | no | centred over the session window; ≤ 80 cols; window height − 4 | title `Claude asks · …`, each question, numbered options, `✎ Other…`, footer of keys | `C-n`/`C-p`, `RET`/`SPC`, digits pick, `C-c C-c` sends, `C-c C-k` declines, `q`/`C-g` hide and keep picks | only after `C-c C-j`; never opens itself | the transcript |
| 15 | **Composer float** 0308 (today a dock, 0170) | no | the transcript's bottom, its width less 1 cell a side; 1–10 rows + edges | state words on the top edge (0304), send key on the bottom edge (0305) | a window: editing keys, `C-c C-c` | yes, as a window | the transcript's last rows |
| 16 | **Draft pill** 0308 | no | over the transcript's last row in view, at the right; ≤ ½ width | `✎ draft · "…" · 93 chars · i` | a click | no | one row |
| 17 | **Page dialogs** (alert, confirm, prompt, sign-in, upload) 0206 B4e | yes | as 1 and 2 | `Page HOST says: …` | as 1 and 2; the first 500 ms of keys dropped | yes, only while the page has the keys | the page: frozen into a snapshot |
| 18 | **Find in page, address prompt** 0206 | yes | as 1 and 3 | as 1 and 3 | as 1 and 3 | yes | the page: frozen; the snapshot retaken per match |
| 19 | **A page in a buffer float** (calendar) 0206 | yes | as 7 | a live page view | the page | yes | windows |

How each looks over what lies beneath:

| Beneath | Today |
|---|---|
| **A page** | A page is a native view above oso's one drawing layer (ADR 0206). Any float pixel over a page's text, its shadow's reach included, freezes the page: a snapshot is asked, the float waits up to 150 ms for it (shown over a blank background past that), and the page is a still picture until the float goes. Centred floats at 60–62% of the tiled area cross a page in the browser area at the right whenever one is open. Toasts are kept off pages (0301). Hints draw inside the page and keep it live. |
| **A terminal** | Drawn in oso's layer, so every float draws over it, live. A prompt hides a floating terminal. |
| **A transcript** | Floats draw over it. 0308 puts the composer over its last rows and keeps the newest row above it while following; 0310 centres the questions float over it, which 0180 had turned down because it "covers what the question is about". |

### Where floats disagree

| Topic | What differs |
|---|---|
| **Anchor** | Prompts, completion, menus, buffer floats and the terminal use the whole tiled area; toasts, the questions float and the composer use one window; the key list the whole frame. With a browser area, the first group crosses the page and freezes it, though the float is not about it. |
| **Vertical place** | Upper third (prompts, completion), centre (menus, buffer floats, questions float), top/centre/bottom (terminal), bottom (key list, composer, the low search prompt), top right (toast), at point (popup, hover). Some are a choice; others only fell out that way. |
| **Look** | Two looks are live: the prompt's rounded panel with a shadow, and completion's square 5 pt border for everything else. ADR 0299 unifies them but is not built. |
| **Title** | Prompts and questions have a label; menus a title; the questions float a title; buffer floats and the terminal none (a pill is planned for the terminal). |
| **Source** | Agent questions start with `Agent:`; page dialogs with `Page HOST says:`; native requests with `⚠ Bash asks to run`; the questions float with `Claude asks`. Four forms, and none says which session or space. |
| **Default** | Prompts hide it (`M-n` inserts it); the date prompt and menus mark it; completion and the popup mark the first row; questions have none by rule (0072). An empty `RET` gives the default in some prompts and not in others. |
| **Key hints** | Questions and menus show chips; the composer its edges; the questions float a footer; completion, buffer floats and the terminal show none. |
| **`C-g`** | Closes and runs nothing (prompts, questions, menus, views); refuses for a minute (0220's agent question); leaves and keeps the request waiting (0182, 0310). |
| **`q`** | Closes a view or menu; hides the questions float and keeps its picks; is text in a prompt. |
| **Digits** | Text in prompts; never an answer on the request line (0182: "it is text"); a pick in the questions float (0310); a pick on 0180's card (superseded). |
| **Foreign keys** | A view closes and replays the key beneath; a menu warns, exits or runs it; a question says `Answer y or n`; the popup closes and lets it through. |
| **Taking keys by itself** | Questions open only from the person's command (0072); the questions float and side answers never open themselves (0310, 0239); but 0182 moves point to a request line at once, and an agent's question opens in the prompt float after 500 ms of quiet. |
| **Mouse** | Prompts and menus drop presses; views close on a press outside; the popup inserts on a click; hover closes on any press. |
| **Nesting** | One prompt shows (innermost); a prompt hides a buffer float and the terminal; 0310's `Other…` opens a prompt, which hides the questions float it came from, and 0310 does not say so. |

## Decision

### Families

Every float belongs to one of six families. A new float names its family and inherits the
family's place, content rules and keys; its own ADR says only what differs.

| Family | Members | Opened by |
|---|---|---|
| ① **Ask** | prompts, questions, completion, date, menus | the person's own command |
| ② **View** | buffer floats, floating terminals, a page in a float | the person's own command |
| ③ **At point** | completion popup, hover | typing, or a command at point |
| ④ **Request** | an agent's question, a session's permission request, the questions float, a page's dialog | someone else: an agent, a session, a page |
| ⑤ **Tell** | toasts, the keys-in-progress toast, notices of a waiting request | oso, to say something |
| ⑥ **Card** | the key list after a prefix, the search line (0301 B2), the composer and its pill (0308) | the window's own state |

### Placement

**The anchor.** Each float is placed inside an anchor rectangle:

- **The window it is about:** the selected window for ①, ③, ⑤ and ⑥; the asker's window for ④
  (a session's window, a page's window). The rectangle is the window's gutter and text under
  its header (ADR 0300) and above its modeline, inside its card (ADR 0298). A selected page
  has no header, so its rectangle is its whole text area inside the focus edge.
- **The editing area, when the window is too small:** the tiled area less the browser area
  (ADR 0234, 0253). An ask whose window has fewer columns than its float needs (64 for a list,
  44 for a prompt, plus 2 columns a side), or fewer than 5 rows, uses the editing area instead.
  Completion stays on its window's rows since 2026-12-19, and a docked window's floats are on its
  host, both as amended below.
- **Views use the editing area,** as they are not about one window.
- **The tiled area only when there is no editing area** (every tiled window is in the browser
  area), or when it is too narrow for an ask's float as well: the ask then crosses the page.
- **The headers stay in view.** The editing area and the tiled area, used as anchors, start
  below the headers on the tiled area's top row (ADR 0314, proposed), so no float covers a
  window's header. A float that cannot fit below them gives up its own rows first, as
  0075's small frames do, and is no longer attached over the top edge.

**Where in the anchor:**

| Family | Place | Size |
|---|---|---|
| ① Ask | centred across; top on the completion row (0241), moving up when short | today's shares (60% for a prompt, 62% for a list) of the anchor, at least 44 / 64 columns, 96 for completion since 2026-12-19; since 2026-12-25 a prompt with no list takes 68 columns (0241); since 2026-12-25 a list takes 44%, completion 72 to 96 columns, and 62% with a preview |
| ② View | centred; the terminal keeps top, centre and bottom (`C-M-p`) | today's caps and shares, of the editing area |
| ③ At point | under or over the cursor row (unchanged) | unchanged |
| ④ Request | the asker's window: a question at the ask place of that window; the questions float centred there (0310); the request line docked (0182) | as its family member |
| ⑤ Tell | the anchor's top right, under its header; bottom right when the cursor is there (0301) | as 0301 |
| ⑥ Card | the anchor's bottom edge, its width; the key list at completion's place since 2026-12-19 | one row; the key list as large as its entries |

**Focused and unfocused windows.**

- Only floats of the selected window take keys. A float belongs to its anchor window and moves
  with it when the windows change.
- An unselected window shows no ask, view or toast. A request there is a notice in the window
  (0309's `⚠ waits on you · C-c C-j`), never a float.
- When oso is not the front application, floats stay drawn and are not dimmed (0298, 0260
  dim the panes beneath).

**Over a page** (what the browser's layout must allow):

1. **A float's place never depends on what is beneath.** Only how it is drawn does: today over a
   snapshot, later over the live page. So live-page floats change no place.
2. **Floats about another window never reach a page,** shadow included, because their anchor is
   that window or the editing area. This alone stops most freezes.
3. **When the page is the selected window,** asks with rows (the address prompt, a list) are
   placed on it like on any window and freeze it until live-page floats exist.
4. **One-row asks about a selected page and its messages** (find in page, the hint letters, a
   download's end) read and show on the echo row, as isearch and messages do today, since a
   selected page has no header to hold them. Nothing then covers the page (question 7). Once
   floats can be drawn over a live page, they take the card and tell places like everywhere
   else.
5. **0301's step B2,** which removes the echo row under `"toast"`, waits for live-page floats,
   so that a selected page's messages always have a place that does not freeze it.
6. **A page's dialogs are requests (④):** their source is the page's host, they are placed in
   the page's window, and they take keys only while the page has them (0206, as today).

### Content

- **Title.** An ask keeps its label inside (0075). A view's title is its buffer's name, on its top
  edge, as the terminal's pill (0300). A request's title is what is asked, verb first. A tell has
  none; its text is its title.
- **Source.** Shown only when it is not the person: a chip at the right of the top edge, `◆ Agent
  worker-3`, `◆ Claude fix-ci`, `◆ Page example.com`, with the frame's edge in the request accent
  (the colour of 0309's `⚠`). It replaces the `Agent:` and `Page HOST says:` prefixes in what is
  drawn; `get-state`, `screen` and the agent channel keep today's label text, so nothing they
  report changes.
- **Default.** An ask with a default shows it at the field's right, dim, with `↵`, while the field
  is empty; an empty `RET` takes it; `M-n` still inserts it. A list's selected row and a menu's
  marked head are their defaults, as today. A question has no default (0072).
- **Keys.** Every ask, view and request says its keys on its bottom edge (on its last row, inside
  its frame, since 2026-12-24), in the words of 0305:
  `RET open · TAB insert · C-g leave`. A question keeps its chips in its own row. Tells and cards
  say no keys, but a notice says the one key that goes to its request.
- **Withheld text** follows today's rules unchanged: a float shows what its family shows, and a
  secret buffer's rules apply to everything in it.

### The answer model

| | ① Ask | ① Question | ② View | ③ At point | ④ Request | ⑤ Tell, ⑥ Card |
|---|---|---|---|---|---|---|
| **Takes keys** | when it opens | when it opens | when it opens | no (transient keymap) | only once the person goes to it (`C-c C-j`) | never |
| **`RET`** | the field, the selected row, or the shown default | nothing | its mode's | inserts | takes the marked choice | — |
| **Letters, digits** | text | `y`, `n` (and a third) | its mode's | text narrows | `y`/`n` on a question; digits pick where no field has point | — |
| **`C-g`** | leaves, nothing runs | leaves, nothing runs | closes | closes | hides it; it keeps waiting | — |
| **`q`** | text | `Answer y or n` | closes | closes, then acts as `q` | hides it | — |
| **Another key** | goes to the field | `Answer y or n` | closes it and acts beneath | closes it and acts beneath | goes to the field, or `Answer …` | acts as usual; the toast goes |
| **Mouse** | inside acts; outside nothing | as ask | inside acts; outside closes | a click inserts; outside commits and closes | as ask | a click on a notice goes to its request |

Two rules carry it:

- **Nothing someone else opened takes the keys by itself.** 0072 already holds it for questions
  and 0310 for the questions float; this extends it to 0182's request line and to agents'
  questions (question 5).
- **`C-g` never answers.** It leaves: an ask closes and runs nothing; a request hides and waits
  (question 6).

### Nesting

- One ask shows at a time (the innermost, with `[2]`), as 0072 says.
- An ask opened from a view or a request hides it while it reads and brings it back after, as a
  prompt hides a buffer float today; 0310's `Other…` follows this.
- Tells and cards never hide anything; an ask hides the key list.

## Questions for the author (recommended answer first)

1. **The anchor of asks** (prompts, completion, menus).
   (a) The selected window, falling back to the editing area when it is narrower than the float
   needs (recommended): the float sits over what it is about and stays off pages.
   (b) The editing area always: one place for every ask, off pages, but not over the window when
   windows are split side by side.
   (c) The tiled area, as today: crosses a page in the browser area and freezes it.
2. **The anchor of views** (buffer floats, floating terminals).
   (a) The editing area (recommended). (b) The selected window. (c) The tiled area, as today.
3. **The vertical place of asks.** (a) The completion row, as today (recommended). (b) The
   anchor's top edge. (c) The anchor's centre, where menus are now, and menus stay there.
4. **Showing a default.** (a) Dim at the field's right with `↵`; an empty `RET` takes it
   (recommended). (b) In the label, `Find file (default main.rs):`. (c) Hidden, as today.
5. **Requests from others take no keys by themselves.**
   (a) Yes: an agent's question and a session's request show in the asker's window, or as a
   notice, and `C-c C-j` goes to them (recommended); this changes 0182's point move and when an
   agent's question opens (0220). (b) As today: the request line takes point, and an agent's
   question opens in the prompt float after 500 ms of quiet.
6. **`C-g` on a request.** (a) Hides it, and it waits; `n` refuses (recommended). (b) Refuses,
   as 0220's agent question does today.
7. **One-row asks and messages over a selected page,** which has no header, until floats can be
   drawn over a live page. (a) On the echo row, as isearch and messages are today, so the page
   stays live; 0301's B2 waits for live-page floats (recommended). (b) At the card and tell
   places, as anywhere, freezing the page while they show. (c) A header row shown over the page
   while one reads, which resizes the page each time.
8. **The source.** (a) A chip on the top edge and the edge in the request accent (recommended).
   (b) A prefix in the label, as today.
9. **Key hints on the bottom edge** of every ask, view and request. (a) Yes (recommended). (b)
   Only where they are today: questions, menus, the composer.
10. **The key list after a prefix.** (a) The bottom of the selected window, its width
    (recommended): it stays off pages and near the cursor. (b) The frame's bottom, full width,
    as 0117 says. (c) Centred, as menus.
11. **Digits.** (a) Pick an option wherever no field has point: menus, the questions float, a
    request's choices (recommended). (b) Only in the questions float, as 0310 says.

### Answers (the author, 2026-12-13, through the orchestrator)

1. Asks are placed on the selected window, and on the editing area when it is too narrow.
2. Views are placed on the editing area.
3. Asks keep the completion row.
4. A default shows dim at the field's right with `↵`, and an empty `RET` takes it.
5. Requests from others take no keys by themselves; `C-c C-j` goes to them.
6. `C-g` hides a request, and it waits; `n` refuses.
7. A selected page has no header (the browser's layout), so the question was put again. The
   author chose (a): one-row asks and messages over a selected page go on the echo row until
   floats can be drawn over a live page; then they take the card and toast places, and 0301's
   step B2 can go ahead.
8. The source is a chip on the top edge, with the edge in the request accent.
9. Every ask, view and request says its keys on its bottom edge.
10. The key list is at the bottom of the selected window, its width. (Where completion opens since
    2026-12-19, as amended below.)
11. Digits pick wherever no field has point.

## Migration order

Each step is one pull request and changes what the person sees in one way.

1. **One anchor, no visible change.** `Editor::float_anchor(family)` in `oso-core` gives the
   anchor rectangle for a family, and every placement function in `frame` and `minibuffer`
   takes that rectangle instead of the frame's layout. Prompts, completion, the date prompt,
   menus, buffer floats and the terminal move to it, with the tiled area as the anchor for now.
   The popup and hover are already placed in their window's text area and stay as they are.
2. **The editing area** (Q2, and Q1 (b) or the fallback of (a)): views and asks avoid the browser
   area. Pages in the browser area stop freezing.
3. **The window anchor** (Q1 (a)) with its fallback.
4. **One style** (0299 PR 2, already accepted): the edges this ADR writes on need it.
5. **Edges:** a view's title, a request's source chip, the keys on the bottom edge (Q8, Q9).
   Amended 2026-12-14: the words sit on a row of padding along the edge, so completion grows
   to 20 rows, the date prompt by 1, and buffer floats and the floating terminal grow by 2.
   Amended 2026-12-24 (the author, from pictures): on the edge, the keys hung half a row past the
   float and cut the text behind it. They are on the float's last row now, inside its frame and in
   line with its text, on no tab. A question's are at the left of its answers' row, which costs no
   row. A completion's float keeps 2 rows more and a prompt's 1, for the room around what they show
   ([ADR 0299](0299-one-float-style-with-motion.md), "The room inside a float, as amended"). The
   title and the source stay on the top edge.
6. **Defaults shown** (Q4). As built: an offered default shows dim and an empty `RET` takes
   it; a prompt that opens filled holds a value to edit; query-replace's pair is shown only,
   its empty answer reusing the pair as before. The date prompt's day, the floating
   terminal's number, `100` for an image's percentage and pdf-occur's pattern are offered.
   jejeje's own run command and `claude`'s `C-u` directory and name are not shown yet: the
   host works them out, where the prompt does not open.
7. **Requests** (Q5, Q6, Q11): no key taken by itself, `C-g` leaves, digits.
   As built (the author, 2026-12-14): point goes by itself to no request line, answer input or
   plan card (0180 too). An agent's question waits off the prompts until the person goes to it
   with `C-c C-j` (`request-go`, global; in a native session its own request comes first; a
   terminal in semi-char mode opens a waiting question with it and otherwise keeps its own, and
   org keeps its `C-c C-j`); the modeline starts with `⚠ Agent asks · C-c C-j` and
   one echo line names the asker as it comes. `C-g` puts it back to wait; `n` refuses. What the
   person's `y` runs asks at once. The agent channel lists a waiting question as before; the
   dev state adds `agent_question.waits`. In an answer input, a digit 1 to 9 picks while the input
   is empty (single-select takes as `RET` would, multi-select marks as `TAB`); after text it is
   text. Menus have no digits.
8. **Tells and cards:** 0301's toasts (B1) and the key list (0117 step 6) on the anchor (Q10).
   Amended 2026-12-14: two pull requests, 8a the toasts and 8b the key list, as each changes
   what the person sees in its own way. A tell's anchor is the buffer float's inner cells while
   it shows and holds the keys, as 0301 places a toast; otherwise it is an ask's, for a toast's
   30 columns. A card's anchor is a tell's, so the key list sits under the toast's place, at the
   bottom of the same window, and a toast goes over it.
9. **A selected page's one-row asks and messages** on the echo row (Q7), with the browser's
   layout work. As built (the author's answers through the orchestrator, 2026-12-15): while
   the selected window shows a page and no buffer float is open, an ask of the person's own
   that reads one row reads on the echo row, in no panel. That is a text, a number, a
   passphrase or a question, with no list, and a label that leaves the answer its room on the
   row. The row shows the label, the answer, its message (`[2/9]`) and, where the row has
   room, the keys at its end, as an edge names them (`C-s next  RET stop  C-g leave` for a
   page's find). This holds also when the page is too narrow for the float, which would then
   go beside it. Nothing covers the page, so it stays live: a find's marks and scroll show as
   the page draws them, with no snapshot taken for them, and they make a warm snapshot
   (ADR 0313, L4) old. A message, or anything else the echo row says, takes the row until the
   next key, as it takes isearch's line. A request (an agent's question, a page's dialog, any
   prompt with a source chip), a list, a date and a draft stay floats, and so does the key list
   after a prefix, which covers the page while it shows. The agent channel's screen and the dev
   state give the prompt's cells as before, now the echo row's. Messages and the hint letters
   were already on the echo row over a page (step 8a). Floats over a live page wait for ADR
   0313's section 3 B, its L6 spike and then an ADR of its own; then these asks take the card
   and tell places, and 0301's step B2 can go ahead. Public API: `Editor::prompt_on_echo_row`.
10. **0308 and 0310** are built on this scheme when their turn comes; they need no change to
    their decisions but their anchor's name.
11. **Each float on its anchor's grid** (the open question found in step 8b; chosen by the
    orchestrator on the author's delegation, 2026-12-15, as recommended: every float at once,
    not one at a time). Under cards (ADR 0298) a float is drawn on the grid of the window its
    anchor's first cell is in. Before, every float was on the selected window's grid, which
    shifted a float on the editing area right by the gaps before that window and could cut it at
    the frame's edge. A float anchored on the selected window stays on that window's grid. A
    float on the editing area or the tiled area, as every view is, is on the top-left window's
    grid. Every other window's grid is right of and below it, so the float stays inside the
    frame, up to a gap or two left of a window to its right. A tell or a card inside the buffer
    float is on the float's grid. A float at point, the completion popup or a description, is on
    the grid of the region its cursor is in. A popup and a toast on the editing area can show
    together on two grids, so each pane names its own (`Pane::origin`, from
    `Editor::float_origin(family)` or `Editor::selected_origin`). Clicks, the wheel, the IME,
    the PDF search's cover, the agent picture's covers and the dev state's pixels go through the
    same grids.

## Changes to accepted ADRs

Each holds as the author answered.

- **0072, 0075, 0241** (Q1, Q3): "centred across the tiled area" becomes "centred across the
  anchor". With 0314, a float that reaches the top no longer hangs from the
  frame's top edge over row 0: it stops under the top row's headers.
- **0076** (Q1): completion's place and width are the anchor's.
- **0117** (Q1, Q10): menus are centred on the anchor; the key list is at the anchor's bottom.
- **0193, 0202, 0297** (Q2): buffer floats and floating terminals are placed on the editing
  area.
- **0182** (Q5): point no longer moves to a request line by itself. (Q11): digits pick a
  request's choices.
- **0220, 0221, 0248** (Q5, Q6): an agent's question opens when the person goes to it, and `C-g`
  leaves it waiting.
- **0206 B4e** (Q8): a page's question shows its host as a source chip; its label text in
  `get-state` is unchanged. (Q7): find in page reads on the echo row.
- **0301** (Q7): "Over a web page … the message goes to that window's header's right group
  instead of a toast" now reads: while the selected window shows a page, the message goes to
  the echo row, as a selected page has no header. Step B2 (no echo row under `"toast"`) waits
  until floats can be drawn over a live page.
- **0301**, otherwise: its toast place, under the selected window's header, is already this
  ADR's tell place.
- **0314** (proposed): this ADR keeps its rule that floats leave the top row's headers in view.
- **0113, 0138 step 14, 0193, 0206, 0231 6c, 0297** (Q4): a prompt's default shows dim at the
  field's right with `↵` while the field is empty, and leaves the label; an empty `RET` takes
  it (query-replace's pair as before). A prompt that opens holding a value to edit has no
  default: an empty answer stays empty.

## REVIEW.md gates

- **Public API:** `Editor::float_anchor` and `frame::FloatFamily` are new public items in
  `oso-core`, and `frame::float_regions` and `minibuffer::layout` take the anchor (step 1), so the
  public-API snapshot changes.
- **Agent channel and socket:** none planned. Labels keep their text; the source chip is drawn,
  not reported. If the author wants `get-state` to report a float's family or source, that is a
  separate gate.
- **Protected files:** e2e flows that check where a float sits may need new cells (step 2, 3).
- No dependency, `unsafe`, process or file writing.

## Consequences

- One float has one place for its family, so a new float costs no layout decision.
- Floats stay off pages they are not about; the freezes the person sees come down to the pages
  they are working on.
- Requests never take a key the person meant for something else.
- With windows split side by side, asks move with the selected window instead of sitting in the
  frame's middle; the eye follows the cursor's window.

## The waiting question's mark blinks, as amended

Amended on 2026-12-15, the author's choice, through the orchestrator. As first decided (step 7),
the modeline starts with `⚠ Agent asks · C-c C-j` while an agent's question waits, and it stood
still. The author did not notice it.

What holds now:

- **It blinks** in the rhythm of the sessions' `⚠ N` (ADR 0121): three times dark then lit, each
  phase 300 ms. Dark, it is drawn as blanks as wide, so nothing after it moves, in the modeline
  and in the header's pill.
- **When:** as a question comes to wait, as one is put back to wait (`C-g`), and as oso's window
  is focused while one waits; then again every 5 s while one waits.
- **Not while oso is not focused:** nothing is due then, so no timer runs. Nor while nothing
  waits, as when the person went to the question with `C-c C-j`.
- **Only the drawing blinks.** The status keeps the mark's text, so the agent channel's and
  `get-state`'s modeline read `⚠ Agent asks` whole in a dark phase too: a flow or an agent that
  reads it as the question comes is not met by blanks. The sessions' `⚠ N` is unchanged.

`sessions/attention.rs` carries it out (`AsksBlink`, sharing the sessions' blink). The host tells
the editor with `Editor::set_agent_asks_dark`, and draws `Status::agent_drawn`: two public-API
lines approved with this amendment. Unit tests check the phases, the 5 s, the stop, the focus and
what is drawn. No e2e flow changes.

## One key for all that waits, as amended

Amended on 2026-12-25, after the author said that they often miss that something waits. As first
decided (step 7), `C-c C-j` went to agents' questions, and to a native session's own request inside
that session. While another session needed input it said `Nothing waits for you`, and neither it nor
`session-next-waiting` reached a second one before the first was answered.

What holds now:

- **`C-c C-j` (`request-go`) goes to whatever waits:** a session that needs input, which shows in its
  space, a native one with point at its request; or an agent's question, which opens.
- **The order:** in a native session whose own request waits and point is not at it, that request.
  Then what the person has not gone to, the longest waiting before the rest. Then what they went to and left
  unanswered, the one gone to longest ago first. So the key pressed again goes through all of it.
- **A question put off with `C-g` counts as gone to,** so it comes after what was not, where it came
  back at once before. A session that comes to wait again has not been gone to.
- **`session-next-waiting` (`C-c a n`)** takes the same order, over sessions alone.
- **Under an open prompt** only an agent's question is gone to, the first of them: no other buffer is
  shown under a prompt (ADR 0072).
- **In a terminal:** in semi-char mode as elsewhere, and silent with nothing waiting; from its copy it
  goes back to the terminal first; in char mode the key is the program's, and `M-x request-go` serves.
- **What cannot be gone to is said:** `NAME waits outside oso`, for a session oso does not host, which
  the modeline's `⚠` counts too; and `This session waits: answer it here`, with nothing else waiting.
- **A request that came under point by itself, and still waits,** is gone to first: the key ends its wait, as
  "A going takes no wait" says. Pressed again, it goes on to the next.
- **What it goes to takes the next key** once a frame showed it, as any place the person goes to. Nothing is
  gone to by itself.

`sessions/waits.rs` holds the order, pure, and `app/sessions/watch/waiting.rs` carries it out. The host
does it, as only the host knows a session's state: `SessionRequest::GoWaiting`, and
`Editor::go_to_waiting_prompt` for a question by its name, are the new public API.

## A chip says what waits, as amended

The author, 2026-12-25, from pictures: they often miss that something waits for them. The header said `⚠ 2` for sessions
and `⚠ Agent asks · C-c C-j` for an agent's question: two signs, and neither said who waits. **One chip takes the place of
both.** It changes ADR 0121's "The global mark", and "The waiting question's mark blinks" holds for the whole chip.

```
( ● tide.rs  Rust ) ──────────────  [ ⚠ fix-login approval · +2  C-c C-j ]   ● 3  12:5  oso
```

- **It says** who waits, for what, how many more do, and the key. The word is `*Spaces*`' (`approval`, `question`, `plan`), and `asks` for
  an agent's question. It stands left of the frame's marks in the selected window's header, a web page's too, on a request's ground
  (ADR 0353). In a modeline it is text, first on the row.
- **Whom it names is whom `C-c C-j` goes to:** the longest waiting that the person has not gone to. A session outside oso
  counts, and is named only where the key has nowhere to go.
- **What the selected window's own conversation waits for is left out,** as its card says it. The key still goes to that request first
  while point is not at it.
- **It blinks 3 times** as something more waits, and as the person comes back to oso, and again every 5 s until all of it is
  answered, for sessions as for agents' questions. Dark, it has no ground and no mark, and keeps its words. No timer runs while
  nothing waits or oso is not focused.
- **A name is cleaned** (`WaitSign::new`), as one can come from outside oso: controls, bidi controls and invisible characters go.
- **A narrow header** gives up what the session waits for, then cells of its name, then the name, whose place the count of all
  that wait takes: `⚠ 3  C-c C-j`. The key goes last, only where the window's own name would be cut to fewer than 8 cells. The mark and
  the count stay. On a web page the name goes before the site does, and all of it in a very narrow row.
- **An agent does not read it.** `screenshot` paints headers over, and `screen` and `state` leave it out (ADR 0294), as they left out
  the marks before.

`Editor::set_wait_sign` and `WaitSign` are the new public API; `set_agent_asks_dark`, `agent_drawn` and `SessionMarks::needs_input` are
gone, and `SignBlink` takes the place of `AsksBlink`. `app/sessions/watch/sign.rs` says what it shows, and `draw/tiled/header/chip.rs` lays it out.

## Completion on a narrow window, as amended

Amended on 2026-12-19, the author's choice from pictures of the draft, through the orchestrator. As
first decided, completion on a window with fewer than 68 columns went to the middle of the editing
area, away from the window it is about: in a frame split in three, `M-x` in the right window opened
over the middle one.

What holds now, for completion only (`FloatFamily::Completion`):

- **Its float needs 96 columns,** 2 a side ([ADR 0076](0076-completion-and-m-x.md), as amended). A
  window with room for that is its anchor, as before.
- **A narrower window in the editing area** gives it an anchor of its own: the window's rows, over
  100 columns or as many as the editing area has, centred on the window, then moved in from the
  editing area's edges. The float goes past its window's edges, over the windows beside it, and
  never over the browser area or past the frame.
- **As before:** on a window of fewer than 5 rows it goes to the editing area. On a selected page in
  the browser area it is on the page while that has 68 columns, and on the editing area otherwise.
  Where the editing area has fewer than 68 columns it takes the tiled area.
- **Under cards** it is on the grid of the window its anchor's first cell is in (step 11), which is
  left of or is its own window, so it stays inside the frame.

Over a page the float covers, a change of its height draws over the page's snapshot (ADR 0206). A
page it no longer covers shows its view again, as when any float closes.

The date prompt and menus keep `FloatFamily::List`'s anchor, and buffer floats theirs. Public API:
`FloatFamily::Completion`.

## The key list, as amended

Amended on 2026-12-19, the author's choice from pictures of the draft, through the orchestrator. As
first decided (question 10), the key list after a prefix was a band along the bottom of the selected
window, as wide as it. Its entries read in groups now
([ADR 0117](0117-menus.md#the-key-list-in-plain-words-as-amended)), which a band a quarter of the
window high has no room for, and the author looks for a list where the other lists open.

What holds now:

- **Its anchor is completion's** (`FloatFamily::Completion`), with that float's grid under cards, and
  its top is that float's top, or higher where the list would go past the anchor's last row but one.
- **It is as large as its entries,** centred across, and has further pages where the anchor is too
  small for them.
- **It says its own keys on its bottom edge,** as an ask does (question 9).
- **As before,** it takes no keys but `C-h`, goes with the next key, never shows with an ask or a
  menu, is over every float but a toast, and freezes a page it covers.

The search card stays at the window's bottom, and is what `FloatFamily::Card` places now.

## From a docked window, as amended

Amended on 2026-12-19, the author's choices from pictures of the draft, through the orchestrator. As
first built, a float opened from a session's composer, a window docked in the conversation's
([ADR 0170](0170-docked-windows-under-a-sessions-transcript.md),
[ADR 0308](0308-the-composer-floats-over-the-transcript.md)), took the composer for its window. Under
5 rows, that put it on the editing area, across the Spaces pane or another window. From 5 rows on it
went inside the draft: completion with 5 rows of candidates, a menu cut short, a toast over the
draft's first row, and no key list, for lack of room.

What holds now, from the composer and from any other docked window:

- **Prompts, questions, dates, menus, completion and the key list** are placed on the whole
  conversation: the host's gutter and text with its docks and its footer. The draft's height no
  longer counts.
- **They open in the same place from the conversation itself.** Its anchor has its docks and footer
  too now, so a float no longer moves between the two. The questions float (ADR 0310), placed as an
  ask is, takes the same anchor.
- **A toast and the search card** are placed on the conversation's text, above the composer that
  floats over it: the toast at its top right, the search card on the row above the composer. Neither
  covers the draft. They too are in the same place from both sides, but the card goes to the top
  while the cursor is on its row (ADR 0301, B2b), as in any window.
- **As before:** in a conversation too narrow or too low for it, a float goes to the editing area.
  Completion and the key list go past the edges of a narrow one instead, over part of the Spaces
  pane too, which the author saw and accepted. Views use the editing area.

No public API changes.

## A list with more keys, as amended

Amended on 2026-12-20, the author's choice from pictures, with the list of a space's pull requests in a
float ([ADR 0243](0243-a-spaces-pull-requests.md)). An edge named at most four keys, and where they did
not all fit, the last left first.

- **An edge names up to eight keys.** The other floats name those they did.
- **That list's keys that do nothing now are dim,** by what is chosen in it, in the line numbers' grey.
- **On that list, the key that closes it stays** where the keys do not all fit: the others leave from the
  end. `*usage*` keeps its own too (the author, 2026-12-24, ADR 0208). The other floats drop their last
  key first, as before.

## Where an asker has no room, as amended

Amended on 2026-12-20. As first decided ("Content", **Source**), a request's chip replaces the words
that name the asker in the label drawn.

What holds now:

- **A request names its asker in every window.** Where the chip has no room, in a narrow or a low
  one, the label drawn keeps the words the chip stands for. The float's layout decides it once, and
  both the label and the chip are drawn from that.
- **An agent's chip** gives up the agent's name first, and says `◆ Agent`.
- **A site shows whole, or `…` in its place,** in a page's question too, as in the modeline and the
  chips ([ADR 0313](0313-a-page-pane-that-shows-its-state.md), "A site is never cut, as amended").
  A sign-in's "(not encrypted)" goes with its site, and an upload's path with its.
- **A page's question whose site would not show whole is not asked.** It is answered no, as if
  dismissed, and oso says so, with the site where that fits. It says so once for a page, until a
  question of the page shows, even if the page changes its address. The question before a page is
  left is asked all the same, as the person's own act. One already open whose window gets too
  small shows `…`.
- **The prompt for a file to upload** is a list's float, which has no room for a chip, and says
  "The page in this window". The question that follows, before anything is sent, names the site.
- **Public API:** `Editor::set_prompt_sites`, `Editor::prompt_sites_shown` and
  `Editor::prompt_source_chip` are new.

## Asks on the editing area, as amended

Amended on 2026-12-22 (the author, 2026-12-22). As first decided (question 1, a), what the person's
own command asks was placed on the selected window. With the Spaces pane selected, that put
completion at the frame's left edge, half over the pane and half over the conversation beside it.

What holds now:

- **Prompts, questions, drafts, dates, menus, completion and the key list** are centred across the
  editing area, the tiled area less the browser area, whichever window is selected: a window of a
  split, the Spaces pane, a session's composer, or a page. This is question 1's (b).
- **Where the editing area is too narrow,** with fewer than 48 columns for a prompt or 68 for the
  others, they take the tiled area, as before.
- **Up and down as before:** their top is on the completion row (0241), now the editing area's, and
  moves up when the float is short of room; menus are centred.
- **From a selected page,** a float with a list opens beside the browser area, so the page stays live.
  An ask of one row reads on the echo row or the page's ask line, as before (question 7, ADR 0323).
- **Under cards** they are on the grid of the frame's top-left window, as views are (step 11).

It replaces, for these floats, "Completion on a narrow window, as amended" whole; in "From a docked
window, as amended", the first two points and what the last says of completion and the key list; and
point 3 of "Over a page". The key list keeps completion's anchor.

**Unchanged:** floats at point; a toast and the search card, on their window, and above the composer
in a conversation; views; and requests. A request is a call's questions' float, a session's request
line, or a prompt an agent or a page asks with, which stays on the window it is about, or on the
conversation from its composer. A prompt with a list or a date is placed as the person's own,
whoever asks.

**The cost,** which the author accepted: in a frame split side by side, a float opens away from the
window being typed in, over the middle windows. This was the reason against (b).

No public API changes.

## Asks beside the Spaces pane, as amended

Amended on 2026-12-25 (the author, from a picture of a wide window). Centred on the editing area with the Spaces pane open,
completion stood left of the middle of the conversation. It shows more since completion is narrower.

This changes what the centre is counted from in "Asks on the editing area, as amended". That they open in one place whichever
window is selected, the Spaces pane too, stays.

- **Prompts, questions, drafts, dates, menus, completion and the key list** are centred on the editing area less the Spaces
  pane: from the leftmost window beside it to the end of the rightmost. The picture viewer has the same area (ADR 0325).
- **Where that is too narrow,** with fewer than 48 columns for a prompt or 68 for the others, they take the whole editing
  area, and then the tiled area, as before.
- **With the pane closed** nothing changes.
- **Under cards** they are on the grid of the first window beside the pane.
- **As before:** a request or a toast whose window has no room, on the whole editing area. Views follow below.

No public API changes.

## Views beside the Spaces pane, as amended

Amended on 2026-12-25 (the author, from a picture). With asks beside the Spaces pane, the floating terminal was the one left
centred on the whole editing area. In a window of 1400 points it lay over the pane's edge, and in a wide one it stood left of
the place `M-x` opens at. This replaces question 2's (a) while the pane is open, and what "Asks on the editing area, as amended"
and "Asks beside the Spaces pane, as amended" say of views.

- **Every buffer float, the floating terminal and a page in a float** are centred on the editing area less the Spaces pane,
  the area asks have, and take their shares of its columns. A view is narrower while the pane is open.
- **Up and down as before:** the terminal keeps its three places (`C-M-p`).
- **Where fewer than 86 columns are left,** 80 of text, the float's padding and 2 a side, they take the whole editing area,
  over the pane, as before. Programs in a terminal expect 80 columns. With 86 to 105 columns the terminal has less than its
  usual least of 100, and fills them. Views never take the browser area.
- **When the pane opens or closes** a view that shows moves and is resized, and a terminal's program with it.
- **With the pane closed** nothing changes.

No public API changes.

## A going takes no wait, as amended

Amended on 2026-12-25 (the author, 2026-12-25). An agent's question and a request took no key until 500 ms had
passed with none, counted from the person's own `C-c C-j` too: a `y` right after it did nothing. The wait
was there for a key meant for something else. Since a request takes no keys by itself (question 5), going to
it says whom the next key is for.

What holds now, wherever an ADR says that such an answer waits 500 ms or for a quiet moment:

- **A place the person went to takes their next key,** as soon as a frame that was presented showed it whole. This
  holds for an agent's question, a call's and a plan's line, a questions' float and a plan's edit, and for
  `C-c C-j`, `C-x o`, a click, and the key that opens the edit. Neither the going nor the keys typed before it
  start a wait.
- **Before that frame a key is refused,** never held until later: `Not drawn yet: press it again`. An agent's question
  had no such check, as the wait stood in for it. It has one now. One too long for its float still shows cut, and is
  answered so (ADR 0220, ADR 0221).
- **The wait of 500 ms stays for what the person did not go to:**
  - a request or a question that takes the place of one just answered, so that the second press of a double `y`
    answers nothing;
  - a request that shows again as a prompt over it closes, for 1.5 s more if an agent opened that prompt;
  - what changed after they had seen it: a plan drawn anew or in rows of another width, or a line that its window
    showed only a part of;
  - whatever is in front as oso's window comes in front or in sight again.
- **Going to it ends that wait too:** `C-c C-j` does so also where point is there already.
- **It counts from what came or changed alone,** no longer from the key before.
- **A change of picks starts no wait.** `RET` or `C-c C-c` right after the digit that picked sends (ADR 0310). A digit
  picks as soon as a frame showed the float.
- **Reading takes no time** (ADR 0182, "Reading"). A row is read with the first presented frame that shows it whole,
  under that section's other conditions, and so is each page scrolled to. The author takes back the 500 ms a view had to
  stay unmoved.

**What did not change:** answers come from the keyboard only, never from an agent, a macro, a held key's repeat, a
composition or a dictated text, with oso's window in front and the line shown whole, and each is bound to the
request it was given to. `y` allows only what was read. These keep their waits: a chord that answers from the composer,
where the person writes (ADR 0308); the questions asked before an answer, as `Allow unread?` and a plan's; Remote
Control's question; and a page's dialogs.

**What it gives up,** which the author was told and chose:

- Going to a request and typing on answers it, if the first letter is one of its keys. So does a letter typed after a
  click or `C-x o` that reached the line by mistake.
- `SPC SPC SPC y` allows a long call that nobody can have read in that time. That it was read now says only that it was
  shown.
- A digit and `RET` send a wrong pick before it can be noticed.

Considered and not chosen: a view that a going brings is read at once, but a page scrolled to only after 500 ms, which
keeps `SPC SPC SPC y` from allowing; and holding a key pressed before the first frame until that frame shows, which would
answer something the person had not seen.

## Open questions

- None. Step 11 settles the grid of a float on the editing area, found in step 8b.

## Alternatives considered

- **Every ask at the frame's top edge, as the first float was (0072):** one fixed place, but far
  from a cursor in a lower window, and over a page in the browser area.
- **Every float centred on the frame:** simple, and the current habit, but it crosses the
  browser area and freezes pages.
- **Moving a float away from a page instead of anchoring it:** keeps today's places, but the
  float jumps when a page opens, and the place depends on what is beneath.
- **Requests taking keys after a quiet wait, as now:** fast to answer, but a key typed in another
  window can still meet the request first.
- **A title row inside every float:** clearer, but costs a row in every prompt, which 0075 sized.
