# 0207. Marking what RET opens in a native transcript

- Status: Proposed; "Resumed turns drawn in slices, as amended" (2026-12-05)
- Date: 2026-11-30

## Context

[ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md) made `RET` on a native
session's reply open the address or the path at point, found only when the key came, and drew
nothing: "Underline bare addresses and paths as ECC does" was turned down. The author now finds
that without a mark they cannot tell that `RET` will open something, and asks that what can be
opened be opened, as their Emacs package ECC does. ECC is GPL: its behaviour was read (its
Markdown linkifier and its `ecc-visit-find-written`), and none of its code is here.

ECC marks every word shaped like a path or an address, with no look at the disk, and resolves a
path written short in order: as written against the session's directory, then the project's
root, then the file picked for it before, the files the session handled and those Emacs visits
in the project, the project's files, the files Emacs visits outside it, and last the machine
(`mdfind` or `locate`, asked each time). Several that match are offered with `completing-read`,
and the pick is remembered.

## Decision

The author's choices of 2026-11-30, through the space's orchestrator: mark by shape, as ECC does;
open what can be opened, as ECC does, but never search the machine; offer several in a prompt and
remember the pick; paths underlined, addresses not (below).

- **What is marked:** every address and path `RET` opens in a reply's line, by its shape alone,
  with no look at the disk (ADR 0198's shapes). The mark and the key read a line with the same
  parser (`sessions::native::marks`, a leaf that `render`, `markdown` and `links` use) and the
  same rule for each piece of it, so a byte is marked exactly where `RET` opens something; a
  property test holds it over any reply. A line of a fence's code opens nothing and has no mark,
  whatever else it holds, a quote's or a list's marks; inline code opens and marks paths but no
  address; a link's words, and a target that shows, keep their own look and open as before.
- **The look:** a path as a link's words are (`SessionLink`): underlined, in a link's colour. An
  address as a target that shows: in a link's colour, with no line under it, as
  [ADR 0165](0165-native-claude-sessions-the-route.md) part F keeps one, as "a line could cover
  the marks below a letter that tell an address from another" (the author's choice). Part F's
  bound holds: a row draws at most 8 lines under its text; past them a mark keeps its colour.
- **Where the marks are found:** as a reply's line is drawn into the transcript, and kept as its
  highlights, and again where a reply's highlights are laid over it (`markdown::project` and
  `plain`), so a highlighted reply keeps them. A finished reply is not drawn again, a growing one
  from its last line only, and nothing is scanned as a frame is drawn. A line is read once,
  O(line), with no copy; one with no `.` or `/` is not read, nor one past 16 KiB, and past 64
  addresses and paths in a line the rest of it is prose, for the key too.
- **Where a short path is looked for,** after ADR 0198's session directory and repository root,
  if it has no `..`, as the end, on a directory boundary, of: the file picked for it before in the
  session, while it is there; a file the session's calls named, or one oso visits in the project
  (its repository's root, else the session's directory), at most 4096 each; one of the project's
  files as `project-find-file` lists them ([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)),
  within its limits, no link among them, at most 300 that match; a file oso visits outside the
  project. The first place that has one ends the look. The walk never takes a root that is or
  holds the home directory, by its real place, and a newer look stops it. No machine search:
  nothing is spawned from `RET` (the author's choice).
- **Never looked at, through a link either:** each link on the way to a path, written, matched or
  picked, is read by its words, hop by hop (at most 40), and judged by ADR 0198's rule (another
  computer, an automounter's `/net` or `/Network`, a device's) before it is followed.
- **Several that match:** a prompt, `Open PATH:`, offers them in ECC's order: the session's own
  first, then the nearest to its directory, then the shortest as shown, then by name, each named
  as the echo area names it, escaped. It is `native-session-visit-pick`'s
  (`SessionRequest::VisitPick`), keeps no history, as a withheld transcript's paths go nowhere
  else, and the pick is told by its place: two that read alike open neither. The one picked opens
  and is remembered for the session and that path, at most 256 picks of all sessions, and opens
  at once next time (the author's choice). Run from `M-x`, the command opens nothing.
- **When the prompt opens:** when the look ends, only if no key came after the `RET` that asked
  and the window it was pressed in still shows the transcript; else the echo area says how many
  files match, and the next `RET` on the path offers them from its own command. So nothing
  typed while the look ran picks a file (ADR 0072's reason, below).
- **Public item:** `oso_core::editor::SessionRequest::VisitPick(String)`, the file picked as the
  prompt offered it.

## Changes to accepted ADRs

- **ADR 0198, "Where":** "only a reply's lines, and only the one point is on, read when the key
  comes: drawing costs nothing more" becomes: what `RET` opens is marked as it is drawn, above;
  the key still reads only the line point is on.
- **ADR 0198, "Paths":** "Only one that is there … opens" holds; the places looked in are those
  above, and "No project-wide or machine-wide search" becomes: the project's files are searched,
  the machine never is. Its rule on paths never looked at now holds through links too.
- **ADR 0198, "Alternatives considered":** "Underline bare addresses and paths as ECC does" is
  taken, for paths; "Search the project's files and the machine (`mdfind`)" is taken for the
  project only.
- **ADR 0198, "Consequences":** "A path written relative to another directory than these three
  is not found" becomes: one the project does not hold and no buffer visits is not found.
- **ADR 0165, part F:** "a link's words (`SessionLink`) underlined" holds for a path a reply
  writes too, and "No line is under a target that shows" for an address it writes. "Nothing opens
  a link, as before" no longer holds (ADR 0198).
- **ADR 0072, "A question opens only from a command":** a completion prompt the host opens when a
  look the person's key started ends is allowed, as it is no question and nothing typed after
  that key reaches it: it opens only if no key came since.
- **ADR 0114:** `walk::walk_files` has a third caller, `RET`'s look, on `oso-transcript-look`,
  with the project's limits, refusing a root that holds home as `project-find-file` does.

## Consequences

- What `RET` opens shows before the key; a path that is nowhere is marked too, and `RET` on it
  says where it was looked for.
- A short path the session never named is found in the project, at the cost of a walk on the
  look's thread, bounded by ADR 0114's limits.
- Drawing a reply costs more. Measured in release on the author's Mac, a 1 MiB reply drawn whole
  and put in the buffer, p50 before and after (21 runs each): lines that each name a path, an
  address and code 1.65 and 3.68 ms (30k and 85k runs); prose 1.11 and 2.21 ms; 16 KiB lines of
  crafted addresses 3.13 and 3.26 ms; a crafted path on each line (`/a`, 350k lines) 12.5 and
  24.5 ms (0.7M and 1.05M runs). A streamed delta on a crafted 16 KiB last line, 0.75 and 3 µs.
  Resuming a session draws its earlier turns, up to 8 MiB, in one event, as before, now at about
  twice the cost; drawing them in slices is a follow-up.
- Paths in tool rows' headings and diffs are still neither marked nor opened.

## Alternatives considered

- **No mark** (ADR 0198 as accepted): the person cannot tell what opens.
- **A line under an address too:** overturns ADR 0165's rule on targets.
- **Mark only what is there:** a look at the disk for each path drawn; ECC marks by shape.
- **Open the first of several, and say `1 of N`:** a key less, but the wrong file may open.
- **Search the machine (`mdfind`, `locate`),** as ECC does when asked: a process for a key and a
  search of every file of the person's; the author left it out.
- **Open the prompt whenever the look ends:** a key typed meanwhile could pick the first file,
  which would then be remembered.
- **Find the marks as a frame is drawn,** only for the rows in view: no cost for rows never
  seen, but a scan each frame, and the renderer reads highlights, not replies.

## Resumed turns drawn in slices, as amended

Amended on 2026-12-05, the author's choice through the space's orchestrator. "Consequences" above
left resuming a session to draw its earlier turns, up to 8 MiB, in one event, and named drawing
them in slices as a follow-up. Measured, that event held the UI thread for 67 to 94 ms. Almost
all of it is drawing the rows: their Markdown walked and drawn (55 to 60 ms, the marks about 5 ms
of it on replies that name paths and addresses) and the text put in the buffer (19 to 28 ms).
Reading the rows, wrapping and laying out the frame cost under a millisecond. Laying the marks in
slices alone would have left about 60 ms, so the rows themselves are drawn in slices.

- **The event that brings them** draws the note before them and the newest rows, until 256 KiB
  of their replies are read or of their text drawn, at least one row: a reply of up to `wire`'s
  1 MiB costs what a live one drawn whole does. The rows before those take no bytes in the buffer
  yet.
- **After each event,** one more slice of that size is drawn, the newest rows that wait first,
  put before what is drawn of them in one change of the buffer. Sessions a window shows go first,
  then the others; a frame is asked for while any row waits, so the next event comes.
- **A row that waits and changes** (its turn opens, or a result lands on its call, part 5b of ADR
  0165) is drawn at once where it is; its slice draws it again, as it was. A row added while
  others wait goes after them, as always.
- **`RET`** reads the line point is on, as above, never the marks drawn: any row that is in the
  buffer opens what it marks. A row that waits has no bytes for point to be on.
- **Highlighting** (ADR 0165, part 2g): a slice's whole replies are asked for after those that
  wait, the newest first, while fewer than 256 wait; a row that waits is never asked for. So the
  newest replies keep going first, and the oldest are the ones left as drawn past the bound.
- **Tables** of earlier turns are drawn for the width the newest first, so past ADR 0165's
  131,072 cells it is the older replies' tables that stay as written, until drawn for a width.
- **The trade-off** (the author's): until the last slice, about half a second at 8 MiB, the older
  turns are not in the buffer yet. The note before them stands right above the newest; `C-s`,
  `M-s l` and the agent channel's `text` see only what is drawn so far.
- **Measured** (release, this Mac, loaded; a synthetic transcript of 8.1 MiB, 1000 turns, each a
  short message and a reply of about 8 KiB naming paths, addresses and inline code, with lists
  and fences; a 64 by 120 window that wraps; p50 of 7 in each of four runs), from the rows read
  to the frame laid out: in one event before, 67 to 94 ms; now 3.1 to 5.8 ms for the event that
  brings them, with the slice drawn after it, and 2.9 to 6.5 ms at most for each of the 31 slices
  after that. The text drawn in slices is the text drawn in one event, byte for byte.

### Changes to accepted ADRs

- **ADR 0165, part 5a, "Rows":** "The rows added are drawn in one change of the buffer" becomes:
  they are drawn in slices, as above.
- **ADR 0165, "The look: Markdown", "A resume's rows, once":** "Past one frame at the bound, once a resume:
  accepted" no longer holds: no event draws more than a slice, or one reply.
- **ADR 0165, "The look: tables", "Earlier turns are put in at once, so past 131,072 cells a
  reply's tables are as written":** they are drawn the newest first, so it is the older replies' tables that are as
  written.
