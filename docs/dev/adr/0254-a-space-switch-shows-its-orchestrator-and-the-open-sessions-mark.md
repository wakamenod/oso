# 0254. A space switch shows its orchestrator, and `*Spaces*` marks the open session

- Status: Accepted, amended by 0292 and 0140 ("A calm pane, as amended", 2026-12-19)
- Date: 2026-12-08

## Context

The author asked for two changes to spaces on 2026-12-08, through the coordinator.

**`C-c a j` (`space-switch`) shows only the space.** A switch puts the space's own window tree
in front, as it left it ([ADR 0121](0121-agent-sessions-and-spaces.md),
[ADR 0136](0136-issue-spaces.md)). The first time, it shows the session of its own shown last,
beside the file shown last ([ADR 0136](0136-issue-spaces.md), "A first entry, as amended"). So
after a switch, the person still has to find the session they came to talk to. `RET` on a
space's row in `*Spaces*` already shows the space's orchestrator, and only enters the space when
it has none.

**Which session is open is still hard to see.** The session shown in the tree's window has its
own purple band and its name in the front's colour
([ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "The session shown, as amended").
The author still could not tell at a glance which of a space's sessions is open. The band
changes the row's background only, and the name's colour is near the colours of other names.
The author suggested an arrow.

## Decision

### A switch shows the orchestrator, else the first session

- **`space-switch`** puts the space in front as before, then shows its orchestrator. A space with
  no orchestrator shows the first session that its section of `*Spaces*` lists. The space in
  front works the same way: `C-c a j` to the space already in front shows its orchestrator again.
- **"First"** is the order of the space's rows, whatever is folded (a space not in front is
  folded): its orchestrator, the earlier orchestrators, then each repository's worktrees (the
  main checkout first, then the newest made), and in each worktree its families, each top
  session before the sessions nested under it. Only a session oso hosts, not archived, with a
  buffer to show counts. A stopped session that was never resumed in this instance has none.
- **Shown** as `session-switch` shows a session: the window of the space that already shows it is
  selected, so the layout stays; else it replaces the tree's selected window's buffer.
- **Only the space's own.** A session counts only if it is in the space just entered, as
  `show_session` places it: a session whose record names no space may have joined another one,
  and showing it would leave the space the person asked for. An orchestrator such as that is
  passed over too.
- **No such session:** the space's windows stay as it left them, as before.
- **A switch a prompt refuses** shows nothing.
- **`RET` on a space's row** does the same. Before, with no orchestrator, it only entered the
  space.

### The open mark

- **`→`** (U+2192) in the first cell of the row of the session the tree's window shows: the cell
  that every row leaves blank ([`LEAD`]). One row at most, the row that has the band. The band
  and the name in the front's colour stay. The reason line under the row does not get the mark.
- **Colour:** the front's colour (`Highlight::SessionFront`), checked at 4.5:1 on the session
  shown's band and on point's band in the three themes (10.0, 7.6 and 5.2 on the band; 8.1, 7.3
  and 7.5 on point's band, dark, light and dusk).
- **The bar gives way.** While the pane is selected, the bar at point fills the first cell of the
  row at point in Azure. The mark in the front's colour on it would read at 1.3:1 to 1.4:1. On
  the session shown's row, the bar is not drawn and the mark keeps its cell; point's full-row band
  still shows where point is.
- **Read past as a blank:** the end-to-end flows' readers of `*Spaces*`' text skip it as they
  skip blanks and guides. `row_mark`, the one rule keys and the mouse read rows by, and
  `unmarked`, which strips what could pass for a row's start from names and reasons, treat `→`
  as a blank. The indent a row reads as is the same with or without it.
- **Drawn as text:** the mark is not one of the marks drawn as images
  ([ADR 0231](0231-images-and-pdfs.md)), so the font draws it.
- **`?`** says `→ open` after the state marks, before the keys.
- **Updated** as the band is: each time the list is made again, which a change of the buffer
  selected brings.

## Changes to accepted ADRs

- [ADR 0136](0136-issue-spaces.md), "A window tree a space": "entering a space shows its own
  tree". Now `space-switch` and `RET` on a space's row show the orchestrator, else the first
  session that can be shown, in that tree. Other ways in, such as a session shown in another
  space, enter as before.
- [ADR 0136](0136-issue-spaces.md), "Step 2, as built" (Q2): "`RET` on a space's row enters it".
  Now it shows the orchestrator, else the first session, else enters the space.
- [ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), "The session shown, as amended":
  the session shown's row also has the open mark in its first cell, and the bar at point is not
  drawn on it. [`LEAD`]'s doc, "The first cell of every row, where the bar at point goes", holds
  except on that row.

## Where it lives

- `sessions/list/tree/order.rs`: `Tree::space_order`, the keys of a space's rows in order,
  sharing the placement (`place`, `families`, the worktrees' order) with the drawn tree.
- `app/sessions/watch/requests/jump.rs`: `App::jump_to_space`, for `SessionRequest::Space` and
  `RET` on a space's row.
- `sessions/list/row.rs` draws the mark; `commands/agent_sessions/list.rs` has `OPEN_MARK`,
  `row_mark` and the legend; `app/draw/spaces.rs` leaves out the bar.
- No new crate, crate edge, public trait or library module; `oso-core`'s API is unchanged.

## Consequences

- One key takes the person to the session they talk to in a space, and back to it in the space
  in front.
- A switch can change what the selected window of the space shows, where before it showed the
  space as left. The other windows of the space stay as they were.
- `space_order` builds the tree once per switch, off no frame.

## Alternatives considered

- **The mark on every session shown in a window:** the author chose the tree's window's session
  alone, as the band has.
- **`❯` or `➜`:** less sure to be in the font as one cell; the author chose `→`.
- **The mark in the second cell, beside the bar:** in the by-state grouping a top-level row's
  state mark is there.
- **The mark in the text's background colour on the bar:** its colour is the list's highlight,
  so each move of point would make the list again, or the frame would need an override of its
  own.
- **Resuming the first stopped session when none can be shown:** a switch would start a process.

[`LEAD`]: ../../../crates/oso/src/sessions/list.rs
