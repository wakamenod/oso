# 0294. The screen as text for agents

- Status: Accepted, amended by 0292 and 0352
- Date: 2026-12-13

## Context

An agent on the channel ([ADR 0085](0085-agent-channel-and-oso-mcp.md)) reads oso through
`state`, which gives the windows, their cursors and the selected window's rows as buffer lines,
and through `text`, which gives a buffer's lines. It sees how they look through `screenshot`
([ADR 0259](0259-a-picture-of-osos-window-for-agents.md)), a PNG of the windows it may read
with everything else painted over. To know what the person sees, an agent today takes a picture
and reads its pixels: slow, costly in tokens, and blind to everything painted over, the
modelines among them.

The author asked for a tool that gives the whole visible frame as text, so that agents look at
the screen as text and take a picture only to check how something looks. For each window, in
its place: its buffer's name and kind, its rows as drawn (wrapped as on screen), point, the
region and the modeline; the echo area, an open prompt's label (never what was typed), the
floats and menus whose text may be given, and which window is selected. It must withhold exactly
what the picture withholds, and the two must not drift: ADR 0259 warns against masking by a
list.

What exists:

- What the picture may draw was decided in three places: `picture::refusal` (a page never, any
  other window as `text::refusal` says), `state::unreadable` (a docked window of a withheld buffer
  is left out), and `refused(Now)` in `app/agent/picture.rs` (no picture while a buffer that may
  hold secrets is shown, a prompt is open, a composition is open or the kills are listed).
- `state` decides on its own what of a prompt and of the echo area it tells.
- The frame's rows are built once a frame by `Editor::drawn_screen_of` (ADR 0100, ADR 0104), and
  drawn from `row_clusters`, which the renderer and the text-grid snapshots share. Every piece is
  public in `oso-core` already.
- romacs has a similar tool, `romacs_observe` (GPL, read only for ideas, not copied):
  `~/Projects/GitHub/romacs/lisp/agents/romacs-mcp-session.el`.

## Decision

The author approved this on 2026-12-13, through the orchestrator: the tool `screen`, one shared
rule in `channel/sight.rs` for it and the picture, the modeline by an allowlist of segments, the
windows' rows withheld while a prompt or a composition is open, and an end-to-end flow.

### One rule for what an agent may see

`channel/sight.rs` holds it; `screenshot`, `screen` and `state` all call it.

- **`sight::window`** says of a window: `Read`; `Withheld` with its kind and `text`'s reason; or
  `LeftOut`, a docked window of a withheld buffer, whose size says how much the person wrote
  (ADR 0170). A web page's window and a native session's transcript are always withheld, the rest
  as `text::refusal` says. The kinds: a web page, a session transcript, a terminal (not let read,
  or reading a password: which is not said), a draft, a buffer that may hold secrets, the
  person's only, and a file still opening.

  *As amended by ADR 0352 (2026-12-27):* one tool gives an agent something of another session's work. `session_report_read` gives
  **the text of the commands a worker ran, and how each ended**. It gives them only to the current orchestrator of the worker's space
  and to the session that started the worker. It never gives what a command printed, what the agent or the person wrote, or another
  tool's call. A command that may hold a secret is withheld whole, and its place is said. `sight::window` does not change: `screen`,
  the picture, `text` and `state` withhold a transcript from every agent, as before, and a terminal as they did.

- **`sight::hold`** is `refused(Now)` moved here: what the person is in the middle of that the
  windows would show and the state never gives. The picture is refused then, as before.
- **`sight::modeline`** gives the segments it names: the warnings, the buffer's name, the
  project, `restricted`, the language server and its counts, `waits`, and the position, mode and
  encoding. Never the channel's mark, a dictation, the sessions' counts, the space's name or a
  web page's words, and no segment added later until it is named there (default deny). A
  terminal's says its mode alone: its note is its program's title, which the state never gives
  (ADR 0120, Q16).
- **`sight::prompt`** and **`sight::echo`** are `state`'s rules, moved: a prompt tells its kind
  and who opened it, and its label only for a question the agent caused; the echo area is
  withheld while a buffer that may hold secrets is shown, keys are withheld or in progress, a
  search began around a secret, or an input method composes in isearch.

So a new kind of window, prompt or modeline segment is withheld from both tools until this one
module says otherwise.

### What `screen` gives

The channel's method `screen`, with no parameters, read-only, for every caller alike, as `text`
and the picture are. It replies `{"text": ..., "truncated": bool}`; `oso mcp` gives the tool
`screen` its text as it is, not as JSON. For example:

```
frame 40 rows x 160 columns; selected window 3
window 3 [selected]: rows 0-38, columns 0-79
  buffer 7 "main.rs" (file, Rust)
  point 11:4, region 9:0-11:4
    11 │fn main() {
    12 │    let x = "a long line that wraps and goes on ↩
       │past the edge";
    13 │}
  modeline: main.rs  oso  lsp E1  12:4  Rust  UTF-8 LF
window 5: rows 0-38, columns 81-159
  withheld: session transcript
echo: "Saved main.rs"
prompt: complete, by the person, rows 10-20, columns 40-120
float: buffer "*Pages*", waiting
menu: "Spaces"
```

- **The frame's size and the selected window**, then each tiled window in the tree's order: its
  id, `[selected]`, `[docked]` or `[browser area]`, and its cells, to its modeline's row, as
  `state`'s `area`.
- **A window the agent may read:** its buffer's id, name and kind (`file`, `buffer` or
  `terminal`, with the mode); point and the region as `state` gives them (buffer lines from 0, a
  tab's cells counted), and how many cursors if more than one; its rows as the frame draws them,
  each after its gutter (a sign letter and a line number) and `│`, wrapped as on screen with
  `↩`, a fold's placeholder, a line's prefix, a completion's preview, a block below a line as
  `[block, N px]`, and trailing blanks dropped; and its modeline. A terminal's rows are its
  screen's, from the host, only where `text` would give them. A picture's or a PDF's window says
  so, as `state` gives its size.
- **A window the agent may not read:** `withheld:` and its kind. No buffer's name, row, point or
  modeline.
- **While `sight::hold` holds:** the reply says why, and no window gives its rows, point, region
  or modeline. The layout, each window's buffer and kind, the echo area and the prompts are given
  as `state` gives them. A prompt's previews and matches follow what the person types, so the
  rows are held rather than shown, as the picture is refused.
- **Then** the echo area if it may be told and is not empty, each prompt open, the outermost
  first (the innermost with its cells), the buffer float by its buffer's name and its cells, or
  `waiting` under a prompt, a search or a menu, and the menu's name. No other float is described;
  `state` tells nothing of them either.

### Size

At most 256 KiB of text, within the channel's line of 1 MiB once escaped; it stops at a line's
end and says it was cut. The rows read are those in view, so a frame of 100 rows and 340 columns
gives about 35 KB.

### Cost

On the UI thread, as `state` is: for each window the agent may read, the screen a frame builds
already, the gutter, and each row's clusters; for a terminal, its rows in view, as `text` copies
them. No GPU work, no pane list, no thread. There is no pace, as `state` has none.

Measured (2026-12-13, the MacBook, release build, a 1,700-line file of 85-column lines with
line numbers, `screen` called 20 times after one to warm up; a temporary test, not kept):

| Frame (cells) | Windows | Median | Worst | Text |
|---|---|---|---|---|
| 56 x 152 | 1 | 0.09 ms | 0.10 ms | 5.4 KB |
| 56 x 152 | 2 | 0.16 ms | 0.16 ms | 9.1 KB |
| 100 x 340 | 1 | 0.16 ms | 0.16 ms | 9.6 KB |
| 100 x 340 | 3 | 0.47 ms | 0.55 ms | 27 KB |

It grows with the windows and their rows, not the buffer. A frame drawn after a key costs more
(1.3 to 2.3 ms, ADR 0259), so a `screen` takes less than a quarter of a frame's UI work.

### Other spaces and other callers

`screen` shows what the person sees now, the space they are in, as the picture does (ADR 0259,
"Other spaces"). If the channel's reads come to be scoped by a caller's space, that scope goes
into `sight::window`, and both tools follow it. A web page's window stays a placeholder: its
content is not the editor's text, and an agent reads its own or a lent page with the browser's
tools (ADR 0206). If the author wants such a window to say more, that goes into the page arm of
`sight::window`.

### Code

- `channel/sight.rs`: the rule above, with its tests.
- `channel/screen.rs`: the text, a function of the editor, the menu's name and the host's
  terminal rows.
- `channel/picture.rs` and `app/agent/picture.rs` call `sight::window` and `sight::hold`;
  `state.rs` calls `sight::window`, `sight::prompt` and `sight::echo`. What each tool gives is
  unchanged by the move.
- `app/agent/reads.rs`: `agent_screen`, which logs `screen` to `*Agent*` as `state` is logged.
- No public API, no dependency, no `unsafe`.

### Tests

- Unit: each kind of window withheld says its kind alone, never its name, rows or modeline; a
  file's rows wrapped with the mark and line numbers, its point and region; a secret shown and a
  prompt hold the rows, and the prompt says its kind alone, never what was typed; a docked draft
  is left out and its host's area does not change with its length; a terminal's rows are asked
  of the host only where it may be read; the modeline's segments; the cap.
- End to end (`agent_screen.rs`), over the channel's socket: a file's rows as drawn beside a
  terminal not let read and a buffer only the person reads, which are placeholders; a prompt the
  person opened holds the rows and its typed text never shows.

## Changes to accepted ADRs

- [ADR 0259](0259-a-picture-of-osos-window-for-agents.md), "Code": "`text::refusal` is the rule
  for a window's buffer": the rule is `sight::window` now, which calls it; the refusals of
  "When a picture is refused" are `sight::hold`'s. What a picture draws and refuses is unchanged.
  "Follow-up: … the modeline, if the author wants it, segment by segment": decided here for
  `screen`, by `sight::modeline`; the picture still paints every modeline over.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "What the channel can do": the channel gains
  `screen`, which reads and changes nothing.
- [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), the page's modeline: "the agent channel
  never carries the modeline": it carries the segments `sight::modeline` names, of windows the
  agent may read, which a web page's never is; so a page's title still never reaches the
  channel.

## Consequences

- An agent sees the whole screen as text, cheaply, and the places a picture would paint over
  are named by their kinds.
- One rule decides what both views withhold, so they cannot drift; a REVIEW.md gate (the agent
  channel) covers it.
- While a person works in a prompt, `screen` gives the layout but no rows, as the picture gives
  nothing.
- Floats other than prompts, the buffer float and the menu are not described. A later change can
  name one in `sight` when its text is decided.

## Alternatives considered

- **Each tool with its own checks:** what this replaces; a change to one would leave the other
  showing what it withholds.
- **Buffer lines, as `state` gives them:** not what the person sees: no wrapping, folds,
  prefixes or gutter. `state` and `text` still give them.
- **The whole modeline:** it holds the sessions' counts, the space's name, a page's title and a
  terminal's title, none of which the state gives.
- **Refusing `screen` outright while a prompt is open, as the picture is:** the prompt's kind,
  and an agent's own question's label, are what an agent most needs then, and `state` gives them
  already.
- **Every float by its pane:** the pane list is built only when a frame is drawn; floats'
  contents are decided one by one, so the ones not decided say nothing.
- **JSON with each row as an entry:** larger for an agent to read, and the MCP tool would print
  it as one string anyway. The text is meant to be read.
