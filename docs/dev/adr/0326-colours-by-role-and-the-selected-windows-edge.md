# 0326. Colours by role, and a clearer edge for the selected window

- Status: Accepted (the author, 2026-12-20, from pictures of a draft, through the orchestrator):
  every choice as recommended; the name of the space in front takes the accent (the author,
  2026-12-20). Amended by 0353 (the bar beside what waits for the person takes attention's amber)
  and 0354 (three strengths of text);
  amended 2026-12-24 (the author, from pictures): a key in the key list after a prefix is bold, on
  no chip, in "Keys"; and 2026-12-25 by 0301 (a message's mark and edge have a fuller red) and by 0117 (a menu's keys
  are bold on no chip, whatever they do, and its titles are bold, so a quiet chip is no more);
  and 2026-12-26 by 0076 (a list's keys are in the accent on its selected row only, and faint on the others)
  and by 0374 (the edge of a composer that holds a shell command is pink)
- Date: 2026-12-20

## Context

oso's three themes have 216 faces, and each was given its colour when its part of oso was built.
Each was checked for contrast ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)), but
nothing said what a colour means from one part to the next. So one role has several colours, and
one colour several roles:

- **The selected window is hard to find.** Its edge ([ADR 0298](0298-panes-as-cards.md)) is one
  device pixel, at the 3:1 a focus mark needs at least, and stands at 2.0:1 to 2.2:1 to the other
  windows' edges. The names of the other windows are as bright as the text.
- **A key to press** is white on grey in a question, pale blue, coral or amber in a menu ([ADR
  0117](0117-menus.md)), and a bright blue in a completion list. In the light theme the coral is
  0.03 from the error's red in OKLab, and in the dark and light themes the amber is 0.03 from the
  warning's. Two faces that must be told apart are 0.05 apart at least.
- **Amber** waits for the person, warns, switches something on in a menu, and marks a review's
  current hunk.
- **An error's red** is a terminal's bright red, a pale pink in the dark theme.

## Decision

### The roles

What oso draws around the text takes its colour from its role: windows' edges and headers, floats,
keys, and the marks of a list's or a review's current row.

| Role | Colour | What has it |
|---|---|---|
| Accent | blue | the selected window's edge, the bar at the current row or hunk, a key to press, the name of the space in front in *Spaces* |
| Attention | amber, as today | what waits for the person, and a warning |
| Error | red | what failed |
| Success | green, as today | what runs, and what went well |
| The rest | the base's shades | everything else around the text |

- **Attention's amber is what ADRs 0310 and 0315 call the request accent,** and it keeps its colour.
  "The accent" alone is the blue.
- **A colour says nothing alone.** An error has its `✕`, a wait its `⚠`, an added line its `+`.
  For red-green colour blindness, the bands of added and removed lines are 0.01 apart, so the
  signs stay.
- **The text keeps its own colours:** syntax, Markdown, Org, Git, and a terminal's 16.
- **Exceptions that stay:** `● REC` is red (ADR 0175), and a session's states but failed keep their
  colours (ADR 0131).
- **No face and no setting is added.** The colours are in each theme's palette, under two names
  more.

### The accent and the error's red

| | `dark` | `light` | `dusk` |
|---|---|---|---|
| Accent | `#71a4ff` | `#265bc0` | `#a2caff` |
| on the text's background | 7.8:1 | 6.1:1 | 6.1:1 |
| on every float's fill and a list's selected row, at least | 4.5:1 | 4.6:1 | 4.6:1 |
| Error | `#ff8a82` | `#a72126` | `#ffb1a8` |
| on the text's background | 8.5:1 | 7.0:1 | 6.0:1 |

- **The accent is blue,** as the selected header's pill is. It keeps 4.5:1 on the text's background
  on every float's fill and on a list's selected row, so that a key reads in it, and is at least
  0.05 from the error's red, attention's amber and success's green, in a test. With the two common
  kinds of red-green colour blindness simulated, it is 0.11 or more from each.
- **What failed takes the error's red:** a language
  server's error, a failed session, a plan's limit past 90%, and a link in Dired to nothing. A
  failing program in a terminal keeps the terminal's red.
- **A failed message's mark and edge have a second, fuller red** (ADR 0301, as amended 2026-12-25), as no words are read in it.

### The selected window's edge

- **1.5 points wide, in the accent:** 3 device pixels at scale 2 and 2 at scale 1, at 13 pt. A
  point follows the font's size, as the corner's radius does, and the edge is at least one pixel.
- **It takes no room from the text:** it grows outward, into the gap. With `[ui] pane_gap = 0` it
  reaches into the neighbour's padding. It is never wider than that padding, so it meets no text at
  any font size. It is drawn after the other windows' edges, so that none cuts it.
- **A float whose edge is in this face has it as wide:** a composer while the keys go to it ([ADR
  0308](0308-the-composer-floats-over-the-transcript.md)).
- **Unchanged:** the other windows' edges and other floats', one device pixel; which window has
  the edge; and that no window has it while oso is not in front, with one window alone, or with
  `[ui] pane_cards = false`.

### A window that is not selected

Its name in the header is in the quiet text's colour, as the rest of its header is, and keeps 4.5:1
on its pill at the default dim. Its text does not change.

### The header's right group

- **In this order: the state, the position, where the window belongs,** then an encoding worth
  saying.
  - State: the language server and its counts, or a session's note, and what waits.
  - Position: the line and column, and the region's size.
  - Where it belongs: the project, `restricted`, and the space.
- **Two blanks part the groups,** and ` · ` the parts of one:
  `rust-analyzer · E1 W1  12:4  oso · colours`.
- **A project and a space of the same name are said once.** `restricted` is always said.
- **Unchanged:** the marks before the group, the order in which a narrow row drops its parts, and a
  session's running cost, which no other place shows without being asked. `Status`, `get-state`
  and the agent channel say what they said: only the drawing is put in order.
- **As amended by [ADR 0354](0354-strength-weight-and-size-of-osos-own-text.md):** the state and an encoding are quiet.
  The position and where the window belongs are faint, and so are the dots in them.

### A review's current hunk

The bar beside it takes the accent, as it marks the current row. The bands keep their colours, and
so does a changed line's amber one, the author's choice in [ADR
0199](0199-the-reviews-diff-aligned-and-marked.md). In the dark theme, the current hunk's amber band
is 0.009 from the band of a question's title; their shapes and words differ, and the author kept it.

### Keys

- **Every key to press is in the accent.**
  - **A filled chip:** a key that ends what shows it, as one that closes a menu, or answers a
    question or a request.
  - **A quiet chip, the letter in the accent:** a key that keeps its menu open, and a switch's,
    which has its `[x]` besides.
  - **The letter alone:** where there is no chip, as in a float's own keys, in a composer, a list's
    bindings, and a prefix in the key list.
  - **The key list after a prefix, as amended (2026-12-24):** each key is the letter alone, bold, in
    `KeyListKey`. The list has some 45 keys, and as many filled chips were louder than the words
    they are there for. A filled chip stays where the key answers what shows it: a question, a
    request, a menu.
- **The rules a test holds:** a filled chip stands at 3:1 on what it is on, and its letter at 4.5:1
  on it. A quiet chip is a ground and no mark, so it has no 3:1; its letter keeps 4.5:1 on it.
- **A menu's titles** are in the quiet text's colour, as they are no keys. The key list's groups' are
  in the text's colour and bold, in `KeyListGroup`, as no rule is under them (2026-12-24).

### The bar at the current row

The bar at point in *Spaces*, and the line around the picture at point in a grid, which share a
face, take the accent.

### The space in front, in *Spaces*

Its name takes the accent, and is bold; no other space's is (the author, 2026-12-20, from pictures;
[ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "A calm pane, as amended"). As the
accent marks the window the person is in, it marks the space they are in. It says nothing alone:
the name is bold too.

## Changes to accepted ADRs

- **[ADR 0298](0298-panes-as-cards.md), "Sizes, colours and settings":** the focused edge's width
  is 1.5 points, not one device pixel, and its colour the accent, not the selected modeline's hue
  lightened to 3:1 (its answers 2 and 3).
- **[ADR 0299](0299-one-float-style-with-motion.md):** a float whose edge says it has the keys has
  an edge as wide as a window's. Every other float's is one device pixel.
- **[ADR 0308](0308-the-composer-floats-over-the-transcript.md), "Its edge says who has the keys":**
  the blue is the accent, at that width.
- **[ADR 0300](0300-a-pane-header-in-place-of-the-modeline.md):** the order of "Right-aligned",
  and an inactive pill's name, which "As built" has in `Face::Float`.
- **[ADR 0314](0314-what-the-pane-header-shows-beyond-0300.md):** the order in its
  sketches. What each window shows holds.
- **[ADR 0117](0117-menus.md), "Faces (Q8)":** the three key faces are told apart by a filled or a
  quiet chip and the `[x]`, not by hue, and the quiet chips have no 3:1. `MenuTitle` is quiet.
- **[ADR 0241](0241-the-prompt-float-opens-where-completion-does.md), "The key chips":** a
  question's chips are filled chips in the accent, not a step off the fill.
- **[ADR 0076](0076-completion-and-m-x.md), "A row":** a binding's light blue is the accent.
- **[ADR 0201](0201-a-reviews-two-panes-show-whole-files.md):** `diff.current-mark` is the accent.
- **[ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "The bar at point":** the accent,
  not the palette's azure. The name of the space in front has it too.
- **ADR 0131, "Each state its own colour, as amended", [ADR 0138](0138-language-servers.md),
  "Faces", and [ADR 0208](0208-a-usage-view.md):** the red is the error's, not a terminal's
  colour 9.

[ADR 0089](0089-built-in-themes-switched-at-run-time.md)'s floors hold, with two more: the accent's
and the error's.

## Pull requests

1. This ADR, the accent, and the selected window's edge.
2. The names of windows not selected.
3. The header's right group.
4. The bars: a review's current hunk, *Spaces* and the grid.
5. The keys and a menu's titles.
6. The error's red.

After the first, in any order. The pictures the author chose from do not show a question's filled
chips or the bar in *Spaces* and the grid, so 4 and 5 show the author those before they merge.

## REVIEW.md gates

None: no dependency, `unsafe`, process, file writing, control-socket or agent-channel change, and no
public item.

## Verification

- **Theme tests,** in every theme: the accent's and the error's floors and distances, and the rules
  for chips.
- **Scene tests:** the edge's width at each face and scale; a float's chips and its edge where its
  pane ends; the drawing order.
- **In the running app,** at scales 1 and 2, with `pane_gap = 0` and at 32 pt; and the e2e flows on
  windows and focus.

## Consequences

- The window with the keys is found at a glance, at 4.0:1 or more to the other windows' edges.
- A new part of oso picks a role, not a colour.
- What a menu's key does is said by its chip's weight, which is less loud than a hue.
- The terminal's reds and oso's are two colours, so a theme has one more to tune.

## Alternatives considered

- **A teal accent:** as bright, but for red-green colour blindness it comes within 0.04 of the
  error's red in `dark` and `dusk`.
- **An edge of 1 point or of 2:** 1 is still easily missed, and 2 is heavier than it needs to be at
  scale 2; at scale 1, 1.5 and 2 are the same.
- **The text of the other windows dimmed more:** ADR 0298's dim is a setting already, and more of it
  costs reading.
- **The cost out of the header:** a narrow header drops it by itself, and without it the person
  would have to ask for *usage* to see the total.
- **A changed line's band in violet,** so that amber only ever waits for the person: it gives up the
  author's choice in ADR 0199 for a clash that shape and words already settle.
- **Each line of a changed pair in its side's red or green:** ADR 0199 turned it down, as a changed
  line looked like an added one.
- **A setting for the accent:** nobody has asked, and each theme's is checked against its fills.
