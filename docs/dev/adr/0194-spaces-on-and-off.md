# 0194. Spaces on and off

- Status: Accepted, amended by 0234 and 0253; by 0140's "`C-c a s` shows and hides, `C-u` enters,
  as amended" (2026-12-21); by 0253's "A session's page while spaces are off, as amended" and
  0292's "While spaces are off, as amended" (2026-12-29)
- Date: 2026-11-29

## Context

oso assumes spaces ([ADR 0121](0121-agent-sessions-and-spaces.md),
[ADR 0136](0136-issue-spaces.md)). `*Spaces*` shows at the frame's left while a session runs
([ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md)), each space keeps its own window
tree, and a session shown from another space switches to that space first. On 2026-11-29 the
author asked for a switch: spaces on, as now and by default, or off. With spaces off, oso is used
like plain Emacs, with files, windows and buffers and no space context. A switch either way keeps
the side it leaves exactly as it was, and switching back gives it back.

Most of this exists already. oso-core's window trees (`editor/sessions/trees.rs`) take a whole
tree out of the frame and put it back. The windows keep their buffers, cursors, views, places,
pairs and which window was selected last. On the way back the tree is settled: a window whose
buffer was killed shows what a kill would have shown, places in killed buffers are forgotten, and
cursors are clipped to the text. Each space keeps its tree with the trees kept behind it, a
zoom's and the review layout's ([ADR 0160](0160-the-review-layout.md)). "No space in front" is a
state oso has today, before its first session joins a space. The author answered the plan's
eight questions on 2026-11-29, each with the plan's first option.

## Decision

### The switch

- **`spaces-mode` toggles spaces** and switches at once, while oso runs. A positive prefix
  argument turns them on, zero or a negative one off, as Emacs's minor modes read it (Q1 (a)).
  It is on the toggles menu as `C-c t s`, "spaces", with `[x]` while spaces are on. Its reach
  is `Person`, as `space-switch`'s is: it changes what is in front of the person's keys.
- **`[spaces] enabled`** (a boolean, `true` by default) sets the state at each start. A change of
  it while oso runs does not switch the frame. The reload's echo says that it applies at the next
  start, and that `C-c t s` switches now (Q8 (a)).
- **A quit forgets the state** in force; the next start follows the configuration. `oso-restart`
  ([ADR 0133](0133-keeping-terminals-over-an-update.md)) and `oso dev`'s handoff carry it (Q2 (a)).

### Two sides

There are two sides: **spaces** and **plain**. Each keeps its own window tree and the trees kept
behind it (a zoom, the review layout).

- **Off:** refused while a prompt is open ("Close the prompt first"), as a space switch is.
  Otherwise, as a space switch does, the review layout's state is kept
  ([ADR 0184](0184-continue-a-review-where-it-was-left.md)) and the space in front records the
  session or file it showed last. The frame's tree becomes the space in front's own tree, its
  kept trees staying with that space. With no space in front, the spaces side keeps the tree and
  the frame's kept trees itself. `*Spaces*` is hidden, and the plain side's tree comes in. The
  first time, that tree is one window showing `*scratch*`.
- **On:** the plain side keeps the frame's tree and its kept trees. The spaces side's come back:
  the space it left, if that space is still open; else the space oso would adopt, entered as for
  the first time; else `*scratch*` alone. `*Spaces*` shows again if it showed as spaces went off.
  If the person had hidden it (`C-u C-c a s`, `C-x 0`), it stays hidden.
- **Exactly as left:** each window's buffer, point and other cursors, region, scroll and places;
  the pairs; the shape; the selected window; a zoom and the review layout, which go with their
  side. What changed meanwhile is settled as for any space's tree: a killed buffer's window
  shows what a kill would have shown, else `*scratch*`; places in killed buffers are forgotten;
  cursors are clipped to the text as it is now.
- **Buffers belong to neither side,** as in Emacs: `C-x b`, the recent files and the sessions'
  buffers are the same on both. Only windows are a side's.

### While spaces are off

- **No space is in front.** The modeline names none ([ADR 0159](0159-space-new-starts-the-orchestrator-and-display-names.md)).
  What acts on "the space in front" acts as it does before any space exists. Nothing enters or
  adopts a space, a restart's handover included, and `*Spaces*` never shows by itself.
- **Sessions run on.** `C-c a b`, `n`, `d`, `m`, `@` and `e` work. Showing a session puts it in
  the frame's tree and switches no space (Q4 (a)). Notices and the modeline's `⚠ N` and `● N`
  stay (Q6 (a)). A session the person starts (`C-c a c`, `C-c a w`) starts in the selected window.
  It joins a space by ADR 0136's rule with no space in front, and is listed there once spaces are
  on (Q7 (a)).
- **Agents' tools work as they do now** and are not refused. The session tools act on the
  caller's recorded space, never on the space in front, and what an agent starts starts in the
  background. Orchestrators run on. `move_to_space` finds its space not in front, so its session
  comes up behind. `look` and `state` see the frame, that is, the plain side's tree. No agent can
  run `spaces-mode`.
- **Commands that need spaces are refused before any prompt opens**, with "Spaces are off; C-c t
  s turns them on" (Q5 (a)): `sessions` (`C-c a s`), `space-switch`, `space-new`, the space
  menu's commands (`space-add-repo`, `space-remove-repo`, `space-use-repo`, `space-instructions`,
  `space-directory`, `space-rename`, `space-orchestrator-start`, `space-orchestrator-replace`,
  `space-close` and `space-reopen`).
- **What still works while off:** `space-confirm` (it answers a question oso already asked),
  `space-zoom` and `review-layout`. The last two act on the plain side's own kept trees. A review
  continued while off is laid out in the frame and enters no space.
- **A file opened while off** opens in the frame's tree. No space's tree or last file changes,
  so it shows in a space only where the person shows it there.

### Restarts

- The state's `spaces` field says `"off"` while spaces are off, and is left out while they are
  on. An instance from before ignores it, and a state without it is on. The state's version is
  unchanged.
- The front side's tree is carried as the tree in the frame is now. The side away is not (Q3
  (a)), as other spaces' trees and a zoom are not: after a restart, off starts again from
  `*scratch*`, and on enters the spaces from their last buffers. Carrying every kept tree, the
  side away's included, is one later change of the state's format
  ([open questions](../open-questions.md)).

## Changes to accepted ADRs

- **[ADR 0121](0121-agent-sessions-and-spaces.md)**, step 3, "It shows by itself while oso has a
  session that is not archived": only while spaces are on. "A restart leaves the side window
  out": it also carries whether spaces are off.
- **[ADR 0136](0136-issue-spaces.md)**, "the space in front": none while spaces are off. A
  session that names no space joins as ADR 0136 says with no space in front, and showing a
  session enters no space.
- **[ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md)**, the pane: hidden while spaces
  are off and shown again as they come on, unless the person hid it.

## Consequences

- One switch turns oso into plain Emacs and back. The spaces' window trees and every running
  session are untouched by it.
- The plain side reuses the space trees' code. Its exactness is theirs, and so are their known
  limits: a restart keeps only the frame's tree.
- Everything that reads "the space in front" behaves as before the first space, a state already
  in use. Only entering, adopting and `*Spaces*` showing by itself need a guard.
- `oso-core` gains `SessionRequest::SpacesMode(Option<bool>)` and the editor's copy of the state,
  `Editor::set_spaces_on` and `Editor::spaces_on`, which the toggles menu's `[x]` and the commands'
  refusals read. The host keeps the sides in `sessions::spaces`.
- An orchestrator's question (an offered repository, a review's question) still comes up while
  spaces are off. `space-confirm` answers it, but the session it shows comes up in the frame's
  tree.
- Follow-up: carry the kept trees across a restart, the side away's included.

## Alternatives considered

- **A key on the agents menu, such as `C-c a q`, or on both menus** (Q1 (b), (c)): the switch is
  a global mode like the other toggles, and `C-c t` is where the toggles are.
- **The last state written to the state directory, ahead of the configuration** (Q2 (b)): a file
  the person never wrote would override the one they did, and layouts are not kept across a quit
  anyway.
- **Carry the side away across a restart now** (Q3 (b)): it changes the state's format, which is
  best changed once for every kept tree.
- **Turn spaces on and enter the session's space when a session is shown** (Q4 (b)): it would
  bring back the space context while off. A session is a buffer like any other.
- **Turn spaces on before a space command runs** (Q5 (b)): the switch would happen as a side
  effect; one key turns it on instead.
- **Hide the modeline's counts** (Q6 (b)): sessions keep running and may need the person.
- **Refuse starting sessions while off** (Q7 (b)): there is no reason to; the session joins a
  space by the usual rule.
- **Switch on a reload of the configuration** (Q8 (b)): an edit to a file would move the frame
  under the person.

## A hosted session's tools act on its space, as amended

Amended on 2026-12-29, the author's choice. "While spaces are off" (2026-11-29) said that agents'
tools work as they do now, that `look` and `state` see the frame, and that a file opened while off
opens in the frame's tree. For a hosted session whose space is open, that is reversed: its page and
file go to its space, its `look`, `change`, `state` and `screen` act on and read that space's
windows, never the frame the person looks at, and `screenshot` is refused
([ADR 0253](0253-a-browser-area-for-each-space.md), "A session's page while spaces are off, as
amended"; [ADR 0292](0292-an-agents-open-and-run-go-to-its-sessions-space.md), "While spaces are
off, as amended"). The session tools stay as they were. So do a file the person opens, an agent
from outside oso and a session in no open space, which act on the frame. Where the spaces side has
no space to go back to, the space adopted shows its own tree, if it has one, in place of
`*scratch*` alone.
