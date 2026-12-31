# 0292. An agent's open and run go to its session's space

- Status: Accepted (the author, 2026-12-13, through the orchestrator); step 1 amended by
  step 2, the same day; "While spaces are off, as amended" (2026-12-29);
  "A session in no space, as amended" (2026-12-31)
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
  changes.
- **Shown in its space's tree at once** (as amended with step 2), through a visit (step 2), at
  its line. It goes in the tree's window that already shows it; else the selected window if it
  shows no session; else the first window in the tree's order that shows none. With none free,
  the selected window splits side by side, the session at the left, the file at the right.
  Where the frame has no room to split, the file takes the selected window. The file's window
  becomes the tree's selected one, so that what the agent runs next in the space acts on it.
  First, if no window of the tree shows the session a switch to the space shows (ADR 0254: its
  orchestrator, else its first session), the tree's selected window shows it, as the switch
  would. The switch then finds it shown and only selects its window, and the file stays in
  view. A space never entered gets its first tree for it.
- **The person sees** one line in the echo area: "Opened NAME in space SPACE", the buffer's
  name only. `*Agent*` gets a line too. There is no focus change and no flash.
- **The agent hears** the buffer, its name, the space, `"shown": false`, and that the file is
  shown in its space, its window selected there.
- **As first built,** the space held the file and showed it only once the space was in front.
  The agent's next command then acted on whatever the space's tree had selected, not on the
  file, so the author chose to show it at once.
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
  runs only while space SPACE is in front: it may ask the person, start work that shows later,
  or act on the frame or the browser area; use `open` for files, or ask the person to go to
  space SPACE". A test runs each listed command in a visit and checks that the front's windows,
  selection, point, buffer order and text stay as they were and that no prompt, float, menu or
  search opened.
- **The echo area:** what the command said goes to the reply (`said`), not the echo area,
  whose line is put back as it was. A question a command opens is closed with the visit, and
  the command is refused: it needs the space in front.
- **`state`** from an away session reads its space's tree, its windows and selected buffer,
  with its space and `"in_front": false`.
- **`screen`** ([ADR 0294](0294-the-screen-as-text-for-agents.md)) from an away session reads
  its space's tree through a visit as `state` does, its text's first line naming the space.
  What it shows follows `channel/sight.rs`'s rule as in front, applied to that tree: a window
  the agent may not read says its kind alone, and a buffer that may hold secrets shown there, or
  a composition or the kills open, withholds every window's rows. The person's echo line is
  out of the frame for the visit, so it is never told.
- **`screenshot`** from an away session is refused: a picture can only show the space in
  front.
- **A buffer shown in both spaces** may be changed by an away session, as by any agent's
  change; the person's cursors there move with the text.
- **The person, entering the space,** sees its tree as the commands left it.

## Changes to accepted ADRs

- [ADR 0085](0085-agent-channel-and-oso-mcp.md), `open`: "visits … in the selected window".
  Now, for a session whose space is away, beside the session in that space's tree, its window
  selected there. `run` from such a session runs on that space's tree, for the commands
  listed; `state` reads that tree; `screenshot` is refused.
- [ADR 0294](0294-the-screen-as-text-for-agents.md): `screen` from such a session gives that
  space's tree, not the frame in front, by the same rule.
- [ADR 0094](0094-buffers-already-open-and-switching-for-the-agent.md): a buffer already open
  that `open` shows for an away session is shown in its space the same way.
- [ADR 0254](0254-a-space-switch-shows-its-orchestrator-and-the-open-sessions-mark.md): a
  switch to a space finds the file an agent opened there beside the session it shows.

## Consequences

- An orchestrator can open files and work in its own space while the person is elsewhere, and
  finds nothing of its own in the person's view.
- `sessions/spaces/visit.rs` makes a visit, `sessions/spaces/beside.rs` places a file beside
  the session, and `app/agent/away.rs` holds the commands that run away and answers `run`,
  `open`, `state`, `screen` and `screenshot` for an away session. `App::session_space_away` moves from
  the browser's code to `app/sessions/watch/placing.rs`, as `open` asks it in builds without
  the browser too.
- oso-core gains `Editor::keep_echo` and `Editor::put_back_echo` with `KeptEcho`: the echo
  area's line taken out and put back exactly, and what was said meanwhile.
- A visit swaps two trees per away request. The swap lays out only the windows of each tree,
  and the session tools' limit of calls a minute bounds how often.
- A large undo or redo run away goes on over later events in the buffer (ADR 0119). Its
  progress line shows in the front's echo area.

## Alternatives considered

- **Refusing `open` and `run` while the session's space is away.** Safe and small, but the
  author wants an orchestrator to keep working while they are elsewhere.
- **Showing the file in the away tree at once,** in its selected window. That needs a new
  oso-core function to show a buffer in a tree out of the frame. ADR 0254's switch would then
  put the orchestrator back over the file in a one-window tree.
- **Replacing the selected window on entry** instead of splitting beside the session. That
  hides the orchestrator that ADR 0254's switch just showed.

## While spaces are off, as amended

Amended on 2026-12-29, the author's choice. "Whose space" (2026-12-13) left spaces off "as before":
a session's file landed in the frame, and what it ran acted on the frame's selected window. That is
reversed:

- **With spaces off, a hosted session whose space is open is away,** as with another space in
  front, the space the person was in as they turned spaces off included. Its `open`, `run` (the
  `look` and `change` tools), `state` and `screen` go to its space's tree, and `screenshot` is
  refused.
- **What such a session can no longer do while spaces are off:** read the windows the person looks
  at with `state` or `screen`, act on them, take a picture of them, or run a command that is not on
  the list in `app/agent/away.rs`. With `[spaces] enabled = false` that holds all the time. The
  tools that name a buffer or a file work as before.
- **What reads the selected window reads the space's,** with spaces on or off: `text` with
  `region`, and `diagnostics` with no buffer named. Until now both read the person's.
- **Why all of them and not `open` alone:** a session that opened a file would next insert its
  text in the buffer the person has selected.
- **As before:** a session in no space or whose space is closed, and an agent from outside oso,
  act on the frame.
- **The echo area** says "Opened NAME in space SPACE; C-c t s turns spaces on", with the keys
  `spaces-mode` is bound to. A refused command says to ask the person "to go to space SPACE and
  turn spaces on".
- **As spaces come on,** the space the person left has the file in its tree. Where there is none to
  go back to (a start or a restart with spaces off, or that space closed meanwhile), the first
  session's space comes in front (`Spaces::adopt_own`): with its own tree if the frame shows
  `*scratch*` alone, else with the frame's, so that the person's windows from before any space
  stay. The file is then open, but in no window.
- **A restart** carries the file's buffer, not its place in the space's tree, as for every tree
  out of the frame ([ADR 0194](0194-spaces-on-and-off.md), "Restarts").

## A session in no space, as amended

Amended on 2026-12-31, following the author's choice of that day that a session the person starts
while spaces are off is in no space ([ADR 0194](0194-spaces-on-and-off.md)). "Whose space"
(2026-12-13) and "While spaces are off, as amended" (2026-12-29) left a session in no space to act on
the frame, whatever it showed. Such sessions were rare; now they are ordinary, and with a space in
front theirs would be that space's windows, which this ADR was made to stop.

- **Its own windows are those of spaces off.** While spaces are on and a space is in front, it is
  away, as any other space's session is: its `open`, `run`, `state` and `screen`, `text` with
  `region` and `diagnostics` with no buffer named go to those windows, out of the frame, and
  `screenshot` is refused. The same commands may run there, and the same are refused.
- **At home it acts on the frame:** while spaces are off, or while the person has its windows in
  front with spaces on. So a session started with spaces off reads and acts on the windows the
  person looks at then, unlike a space's session.
- **What it hears** is what another space's session does, with `no space` for the space's name:
  `"space": null` and `"in_front": false`, and a refusal says to ask the person to show the session.
  The echo area says "Opened NAME in no space".
- **A page it shows** goes to the browser area of spaces off in the same way
  ([ADR 0253](0253-a-browser-area-for-each-space.md)), and its agent's own pages are listed there.
- **As before:** a session whose space is closed, one that no space could be made for yet, and an
  agent from outside oso act on the frame. A device the person lent is looked at and acted on by its
  loan, whatever is in front ([ADR 0357](0357-a-device-pane.md)).
