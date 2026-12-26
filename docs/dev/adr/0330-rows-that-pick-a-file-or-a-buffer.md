# 0330. Rows that pick a file or a buffer

- Status: Accepted (the author, 2026-12-20, from pictures of a draft), amended by 0332 (sessions' rows gain a repository column), 0333 (the rows of `claude`'s float of sessions), 0355 (an icon on every row, in colour) and 0076 (2026-12-26: the fact is faint on a row that is not selected)
- Date: 2026-12-20

## Context

`C-x b` says a buffer's modified mark, size, mode and whole path
([ADR 0088](0088-switching-and-killing-buffers.md)), and `C-x C-f` a file's permissions, size and age
([ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md)). The lists of recent
files and of projects show whole paths ([ADR 0148](0148-recent-files.md),
[ADR 0197](0197-switching-projects.md)), and a project's files their paths in it
([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)).

- **What is looked for is hard to find in a row.** Two buffers are told apart by the end of a long
  path, and that end is the part a narrow row cuts.
- **Most of a row seldom decides anything:** permissions, a buffer's size, its mode.
- **What would decide is not said:** a page's row does not say whether the page is secure.

The author asked for calmer rows, and chose from pictures of these at 139 and 60 columns.

## Decision

### A row

- **A name, then one fact.** Only a list of files has a third column.
- **The fact is in the annotation's face,** and starts at one column, as ADR 0076 places
  annotations. No face is added. The third column has the same face: in `dusk` that face is at 4.6:1
  on the float, and the floor is 4.5:1, so nothing dimmer would read.
- **A word may follow the fact,** after ` · `: `weather/docs · not open`.

| List | Name | Fact | Word | Third column |
|---|---|---|---|---|
| `C-x b`, `C-x k` | the buffer's, then `●` if modified | its place, or what it is | `loading`; a page's security | |
| the recent files in `C-x b` | the file's | its place | `not open` | |
| `C-x C-r` | the file's | its place | `open` | |
| `C-x C-f`, `C-x C-w` | the file's, then a lock if no one may write to it | its age; a link's target | `missing`; `another user's` | its size |
| `C-x p f` | the file's | its directory in the project | | |
| `C-c p p` | the project's | the directory that holds it | `open` | |

- **A directory in `C-x C-f` has a name and no more.** Its size and age say little of what is in it.
  One that is a link says where it leads.
- **When earlier segments match several directories** (ADR 0087), the path that tells two rows apart
  is the fact, and the age and the size are the third column.
- **A buffer with no file says what it is:** `terminal · weather` and `session · weather`, with the
  place of its directory; `web page`; `log`, for oso's four logs; `no file`, for one of the
  person's; and any other its mode's name, as its header does. A directory's listing says the place
  it lists.

### A place

- **In a project that a buffer has open, from the project's name on:** `weather/src/forecast`, and
  `weather` for a file at its root. The innermost project counts. So two open projects need no
  column of their own.
- **Anywhere else, from `~/` or `/`.** A place in a project never starts with either, so the two
  read apart. The home directory is never written as a project's name, even where it is one's root.
- **Where two open projects have one name,** the places of both are written from `~/`.
- **Two files of one name:** a buffer's name keeps what tells them apart, `mod.rs<forecast>` (ADR
  0088), and the place says it too. Among files, the place alone does.

### Only the drawing changes

- **A row whose text is a path is drawn name first.** Its text stays the path. So what typing
  matches, the order, the history, `TAB`, what `RET` gives and the sockets' `rows` stay as they are.
- **`&` matches what a buffer's row said before, but its size:** the mode, the whole path and the
  modified mark, and now the word too. `&rust` narrows to Rust's buffers, and `&secure` to pages
  that are not.

### A match that is not drawn

A match that nothing on its row shows must not look like a fault. So whatever is typed that says what
must match, its match is coloured on the row, or the `…` that stands for it is:

- **A place with a match before the part drawn is written whole.** `work` matches
  `~/work/weather/src/rain.rs`, whose place then reads `~/work/weather/src`, with `work` coloured. A
  row with no such match keeps its short place.
- **While an `&` is typed, the fact is all that `&` is matched against,** with what matched
  coloured: `Rust  ~/work/weather/src/rain.rs`. It colours nothing in other lists, as before.
- **A `…` is coloured where a match is under it.** It says that there is one, not what it is.

This holds in a list of 40 cells or more. Below that a word may be cut too.

### On a narrow row

In this order, so that what decides something goes last:

1. The third column goes, where it would leave the fact fewer than 20 cells, or cut one shorter than
   that. On a row whose name it would cut, it goes from that row.
2. `open` goes, on a row whose place it would cut, unless it is what `&` matched.
3. A file's age goes, where it does not fit whole. The name matters more.
4. The fact is cut in its middle, so that both its ends show, down to 16 cells.
5. The name is cut in its middle, so that its extension and its `<forecast>` show, down to 16 cells.
   A site in a page's name is never cut: it shows whole, or the name is `*web: …*`, as a part of a
   site can read as another's ([ADR 0313](0313-a-page-pane-that-shows-its-state.md)).
6. The fact is cut further, at last to a `…` alone, and then the name.

The `●`, the lock and every word but `open` stay through all of these.

### A page's security

- **Every page's row says it, in the header's words:** `https`, `not secure`, `certificate refused`,
  `failed`, `ended`.
- **Where oso does not know, the row says `security not known`.** So no row reads as secure by
  leaving a word out.
- **No page, file or directory can write these words for oso.** They are said only after the fact
  `web page`, which is oso's, as the last words of the row. What a page or a file names is in two
  other places:
  - **the name,** in the text's colour, and in `C-x b` and `C-x k` always followed by oso's fact or a
    place;
  - **a place,** which starts with `~/`, `/` or a project's name. A project whose name holds ` · ` is
    written from `~/`, so a directory called `web page · https` reads `~/web page · https`.

### A buffer that may hold secrets

The selected row says `may hold secrets`
([ADR 0232](0232-c-x-b-previews-in-the-window-behind.md)) after its place and its other word, which
stay: `web page · not secure · may hold secrets`.

### Marks

- **A mark before the name says the kind of what is not a plain file:** a directory, a web page, a
  terminal, a session, or a list or log of oso's. A plain file has none, so the few that differ are
  found at a glance.
- **In `C-x b`, `C-x k`, `C-x C-f` and `C-x C-w` only.** Their names start in one column, with a
  mark or without, whatever is typed. The other lists hold one kind each. A prompt that reads a
  file's path as `C-x C-f` does is drawn as it is; one that reads a directory's has no mark.
- **Five icons of Lucide 1.88.0,** the set ADR 0231 embeds, and under its licence: `folder`,
  `globe`, `square-terminal`, `message-square` and `list`. They are in the annotation's face.
- **With `[ui] marks = "text"` there is no mark** and no room kept for one. The words say the kind,
  and a directory ends in `/`. The lock is then `%`, as in the header.
- **The headers keep no icons** (ADR 0300, ADR 0314).

## Where a fact that leaves the rows still shows

| Fact | Where |
|---|---|
| Permission bits, so also whether a file can be run | Dired, `C-x d` |
| A directory's, and a link's own, size and age | Dired |
| A buffer's mode | its header, and while `&` is typed |
| A buffer's size | nowhere at a glance; a large file still asks before it opens |

## What stays

- **`M-x`'s rows,** and those of every other list: sessions, the address prompt, pages, searches,
  diagnostics and references.
- **The float's place, height and width** (ADR 0076, ADR 0315).

## Where it lives

- **`oso-core`:** a candidate may have the parts of such a row, boxed, as few lists have them
  (`complete/rare.rs`), or be drawn as a path, which costs it no allocation, as `C-x p f` lists up
  to 100,000. The parts' columns and cuts are in `minibuffer/`, beside an annotation's.
- **`oso`:** what each list says, in `dispatch/buffers.rs`, `app/files.rs` and
  `app/project_lists.rs`, and the spans in `app/draw/float/`.
- **`oso-render`:** the icons, in `sprite.rs`.
- No new crate, crate edge, dependency or public trait.

It is built in three steps: the rows with `C-x b` and `C-x k`; the lists of files and projects; the
marks.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- **[ADR 0076](0076-completion-and-m-x.md), "A row", "Annotations form a column" and "When a row is
  narrow":** they hold for every list but those in the table above, whose rows and cuts are as this
  ADR says.
- **[ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md), "Rows",
  "Annotation":** the permissions go, and the age comes before the size.
- **[ADR 0088](0088-switching-and-killing-buffers.md), "A row":** the size and the mode go, the path
  is a place, and `*` is `●`. "The list's annotations are cut first" holds no more.
- **[ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md), `project-find-file`:**
  a file is drawn name first.
- **[ADR 0148](0148-recent-files.md), "`C-x C-r`", "A row", its Q8 (a), and "`C-x b`":** the path is
  drawn name first, and `file` reads `not open`. Q8 refused "(c) the name with its directory as the
  annotation", which is now what is drawn.
- **[ADR 0197](0197-switching-projects.md), "A row (Q6 (a))":** the path is drawn name first.
- **[ADR 0231](0231-images-and-pdfs.md):** five marks are added, which say a kind and not a state.
- **[ADR 0232](0232-c-x-b-previews-in-the-window-behind.md):** `may hold secrets` follows what the row
  says, and replaces nothing.

## Consequences

- A buffer is found by its name and place, and at 60 columns both ends of a long place show.
- A row no longer says a file's permissions or a buffer's size; the table above says where they are.
- A place changes when a project's first buffer opens or its last one goes, as it is then written
  from the project's name or from `~/`. It is settled when the list opens.
- While `&` is typed, or a match is before a place's start, rows are longer, and a narrow one is cut
  more.
- On a row too narrow for both, two long names that differ only in their middle may read alike, and
  so may two places. Typing the part that differs leaves the one that matches.
- `oso-core`'s public API gains the parts of a row and where they go; `oso-render`'s five marks.

## Alternatives considered

- **A mark on every row:** one look for all, but most rows of `C-x b` are files, and the same mark
  on each tells nothing apart.
- **No marks:** no asset to add, but a terminal among twenty files is then found only by reading.
- **A column for the project's name:** it repeats on most rows what the place can start with.
- **Places from the current project's root:** shorter still, but `src/main.rs` would then be in one
  project or another by where the person stands.
- **A dimmer third column:** it would go under the contrast floor in `dusk`.
- **`https` left unsaid,** as in the pictures the author chose from: calmer by a word, but a row
  whose word was lost or not known would then read as secure.
- **Colouring nothing where the match is not drawn,** as a session's other name does (ADR 0136): the
  row would seem to have come up by mistake.
- **The size after the age in one column:** sizes are compared down a column.
