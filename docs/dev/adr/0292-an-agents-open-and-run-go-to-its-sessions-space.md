# 0292. An agent's open and run go to its session's space

- Status: Accepted (the author, 2026-12-13, through the orchestrator)
- Date: 2026-12-13

## Context

The agent channel's `open` ([ADR 0085](0085-agent-channel-and-oso-mcp.md),
[ADR 0094](0094-buffers-already-open-and-switching-for-the-agent.md)) shows the file in the
selected window of the tree in the frame. Since spaces have their own trees
([ADR 0121](0121-agent-sessions-and-spaces.md), [ADR 0136](0136-issue-spaces.md)), that tree is
the space in front's, whichever session asked. The author saw it: a space's orchestrator opened
six pictures while the author worked in another space, and they opened there, in the author's
view.

[ADR 0253](0253-a-browser-area-for-each-space.md) ("A page a session shows") already settled
this for `browser_show`: a hosted session's page, while its space is open and not in front,
goes to that space's area, and the front does not change. `open` and `run` (the `look` and
`change` tools) never got the same rule. `run` acts on the frame's selected window too, so a
session's `goto-line` or insert lands in the person's view.

## Decision

### Whose space

- **The rule of ADR 0253:** a connection whose hosted session's space is open and not in front,
  with spaces on, is *away*. Its `open` goes to its space (step 1) and its `run` runs there
  (step 2). Anything else is as before: a session whose space is in front, a session with no
  space or not hosted by oso, a closed space, and spaces off.

### Step 1: `open`

- **Loaded and judged as before:** the same checks, limits and deadline, and the same
  refusals.
- **Not shown in the frame:** no window, selection, point or layout of the space in front
  changes. The space holds the file, the one opened last replacing any it held. The ones before
  stay open buffers, as several `find-file`s leave them. The file is also the space's last file,
  which a space never entered shows beside its last session (ADR 0121).
- **The person sees** one line in the echo area: "Opened NAME in space SPACE", the buffer's
  name only. `*Agent*` gets a line too. There is no focus change and no flash.
- **The agent hears** the buffer, its name, the space, `"shown": false`, and that the file
  shows beside its session once the person goes to that space.
- **Once the space is in front,** by whatever way in, the file shows after what that way
  showed (ADR 0254's orchestrator included), at its line. It goes in the tree's window that
  already shows it; else the selected window if it shows no session; else the first window in
  the tree's order that shows none. With none free, the selected window splits side by side,
  the session staying at the left and selected, the file at the right. Where the frame has no
  room to split, the file takes the selected window. While a prompt is open the file waits.
  A file killed meanwhile shows nothing.
- What opening a file starts waits for the person as for a file shown
  ([ADR 0118](0118-what-an-agents-open-or-save-starts.md)).

### Step 2: `run`

The author's decision: an away session's commands go on in the background, on its own space,
and never touch the front's view.

- **A visit:** within one event, with no frame drawn, the space's tree is swapped into the
  frame (`Editor::swap_window_tree`), the command runs, and the front's tree is swapped back.
  The space's tree keeps what the command did. A space never entered gets its first tree and
  keeps it. The space in front, entry order and the browser area stay the front's. The tree's
  window is selected for the visit if the side window was. The front's selected window and
  buffer order are restored.
- **The same refusals, on the space's tree:** a buffer there that may hold secrets, the
  person's waits, the reach.
- **Only what acts on the tree and buffers at once:** a table in `app/agent/away.rs` lists the
  commands an away session may run. They are movement, `goto-line`, the mark and region,
  editing and inserting text, kills and yanks (oso's ring), case, indent and comment, a small
  undo or redo, saves, `switch-to-buffer` by name, splitting, deleting and selecting windows,
  and scrolling. Any other command is refused while away: one that opens a prompt, float or
  menu; starts work that shows later (loads, greps, compiles, shells, terminals, a language
  server's answers, pages); acts on the browser area; changes spaces or the frame; or undoes
  across events ([ADR 0119](0119-undoing-large-steps-in-slices.md)). The agent hears: "NAME
  runs only while space SPACE is in front (why); use `open` for files, or ask the person to go
  to space SPACE". A test runs each listed command in a visit and checks that the front's
  windows, selection, point and echo area stay as they were and that nothing was asked or
  queued.
- **The echo area:** what the command said goes to the reply and `*Agent*`, not the echo area.
- **`state`** from an away session reads its space's tree, its windows and selected buffer,
  with its space and `"in_front": false`.
- **`screenshot`** from an away session is refused: a picture can only show the space in
  front.
- **A buffer shown in both spaces** may be changed by an away session, as by any agent's
  change; the person's cursors there move with the text.
- **The person, entering the space,** sees its tree as the commands left it.

## Changes to accepted ADRs

- [ADR 0085](0085-agent-channel-and-oso-mcp.md), `open`: "visits … in the selected window".
  Now in the selected window of the session's space when that space is away. `run` from such
  a session runs on that space's tree (step 2).
- [ADR 0094](0094-buffers-already-open-and-switching-for-the-agent.md): a buffer already open
  that `open` shows for an away session is held for its space the same way.
- [ADR 0254](0254-a-space-switch-shows-its-orchestrator-and-the-open-sessions-mark.md): after
  a switch shows the orchestrator, a file the space holds shows beside it.

## Consequences

- An orchestrator can open files and work in its own space while the person is elsewhere, and
  finds nothing of its own in the person's view.
- Step 1 adds a held file to each space (`sessions/spaces/held.rs`) and shows it after every
  event once its space is in front (`app/agent/held.rs`). `App::session_space_away` moves from
  the browser's code to `app/sessions/watch/placing.rs`, as `open` asks it in builds without
  the browser too.
- A held file is not carried over a restart; the buffer is.
- Step 2 swaps two trees per away command. The swap lays out only the windows of each tree, and
  the session tools' limit of calls a minute bounds how often.

## Alternatives considered

- **Refusing `open` and `run` while the session's space is away.** Safe and small, but the
  author wants an orchestrator to keep working while they are elsewhere.
- **Showing the file in the away tree at once,** in its selected window. That needs a new
  oso-core function to show a buffer in a tree out of the frame. ADR 0254's switch would then
  put the orchestrator back over the file in a one-window tree.
- **Replacing the selected window on entry** instead of splitting beside the session. That
  hides the orchestrator that ADR 0254's switch just showed.
