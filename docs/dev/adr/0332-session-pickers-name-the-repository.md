# 0332. Session pickers name the repository

- Status: Accepted (the author's choice, 2026-12-21, from pictures of a draft)
- Date: 2026-12-21

## Context

`C-c a l` (`space-session-switch`) reads a session of the space in front, and `C-c a b`
(`session-switch`) one of any space's. Each row reads as `*Spaces*`' tree calls the session, after
its state's mark, with its state, its space in `C-c a b`, and its recap
([ADR 0136](0136-issue-spaces.md), "Session switches, as amended").

A space may hold several repositories, and `*Spaces*` lists each session under its own. The pickers
do not say which: the sessions of one repository among another's are told apart only by reading
their recaps.

The author chose, on 2026-12-21, from pictures of a draft: where the space has two or more
repositories, each row of `C-c a l` names its session's repository, dim, in a column, and typing a
repository's name narrows to it. `C-c a b` names the repository too, next to the space's name,
where the session's space has two or more.

## Decision

### `C-c a l`

- **Where the space in front has two or more repositories, each row names its session's repository**
  in a column of its own, between its name and its state, in the annotation's face. No face is added:
  in `dusk` that face is at 4.6:1 on the float, and the floor is 4.5:1 (ADR 0330).
- **The column starts where the annotations would,** two cells after the longest name shown, at most
  halfway across (ADR 0076). The state and the recap start two cells after the widest repository
  shown, so they still read as a column. A repository's name longer than 20 cells is cut in its
  middle, so that both its ends show.
- **What is typed matches the repository as it matches the name:** each word is found in either.
  `site` keeps the sessions of `weather-site`; `we rain` keeps those whose name or repository has
  each word; `!site` leaves out `weather-site`'s, even where the session's buffer's name would match.
  What matched is coloured in the column, as in the name. `&` matches the state and the recap, as
  before.
- **A session with no repository says nothing there:** the space's orchestrator, which runs in the
  space's own directory, and a session whose repository is not known. Its state and recap start in
  the same column as the others'.
- **A space with one repository shows nothing new.**

### `C-c a b`

- **A session of a space with two or more repositories names its repository after the space's
  name,** `done · Fix the forecast · weather-site`, in the annotation, which `&` matches (the
  author's choice, 2026-12-21: a middle dot, not a slash). A session of a space with one
  repository reads as before.

### On a narrow row

In this order, so that what picks the row goes last:

1. The state and the recap are cut with `…`, and go below 8 cells, as ADR 0076 cuts an annotation.
2. The repository goes, unless what is typed matched in it.
3. A row whose repository matched what is typed cuts its name first, down to 16 cells; then the
   repository goes.
4. The name is cut at its end, as before.

### Only the row changes

The text a row reads as, what `RET` gives, the order, the history, and the buffer's name that also
picks a row stay as ADR 0136 has them.

## Where it lives

- **`oso-core`:** a candidate may have a text in a column of its own that input matches as its text,
  boxed with what few candidates have (`complete/rare.rs`), matched in `complete/query.rs`; the
  column's place and cuts are in `minibuffer/candidates.rs`, beside the annotation's.
- **`oso`:** the tree names each session's repository where its space has two or more
  (`sessions/list/tree.rs`), the switches' rows say it (`app/sessions/watch/switching.rs`), and
  `app/draw/float/row.rs` draws the column.
- No new crate, crate edge, dependency, public trait or module. `oso-core`'s public API gains
  `Candidate::with_aside`, `Candidate::aside`, `Query::aside_highlights` and, in `minibuffer`,
  `aside_columns`, `aside_row` and `AsideAt`.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- **[ADR 0076](0076-completion-and-m-x.md), "A row", "Annotations form a column" and "When a row is
  narrow":** a row with a column between its text and its annotation places and cuts it as this ADR
  says.
- **[ADR 0136](0136-issue-spaces.md), "Session switches, as amended":** `space-session-switch`'s rows
  still name no space; they name the repository where the space has two or more. In
  `session-switch`, the space is followed by the repository where the space has two or more.
  "Nothing is added to `oso-core`" held for that step; this one adds the column above.
- **[ADR 0330](0330-rows-that-pick-a-file-or-a-buffer.md), "What stays":** the sessions' rows keep
  their look, with this column added.

## Consequences

- In a space of several repositories, a session is found by its repository at a glance, and by
  typing part of its repository's name.
- A word typed in `C-c a l` may match a repository rather than a name, so more rows stay than
  before; adding a word narrows them.
- The rows of a space with one repository, and of a list of one space's sessions with none, do not
  change.

## Alternatives considered

- **The repository before the name:** rows of one repository would line up, but the name is what is
  looked for, and the same repository on most rows would push every name to the right.
- **In the annotation, after the state:** no column, but it would not read down the rows, and only
  `&` would match it.
- **A group per repository, with its title on a row (ADR 0313):** it would move the rows out of the
  order that makes `RET` alone show the session the person was at before.
- **A column in `C-c a b` too:** the author chose the repository next to the space's name, which the
  row already says there.
- **`Fix the forecast/weather-site` in `C-c a b`:** it reads as a path, and a space's name may hold
  spaces; the author chose the middle dot.
