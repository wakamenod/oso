# 0252. `RET` gives a name typed whole

- Status: Proposed
- Date: 2026-12-08

## Context

In a prompt that reads a path, `RET` on a directory's row goes into it
([ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md)), and typing a name
selects its first match ([ADR 0141](0141-the-directory-a-buffer-stands-in.md)). So a directory's
name typed whole, `sub`, needs two `RET`s: the first goes into `sub/`, and the second gives it.
Emacs's `read-file-name` gives what is typed at the first `RET`. dired's `j` showed it: `j sub RET`
left the prompt open on `sub/`, where Emacs moves to the row.

The selected row also wins over what is typed. `.` typed selects the first name that starts with
`.`, such as `.git`, so `RET` goes into `.git/` and not the directory typed. Emacs gives the
directory.

The author decided on 2026-12-08, through the orchestrator:

- (a) `RET` on a directory's name typed without `/` gives it at once. `TAB` or `/` goes into it.
- (b) A name typed that is exactly a candidate's name wins over the row selected, so `.` gives
  `.` and not `.git`.
- Only a name typed whole, not vertico's `RET` on any directory row: `C-n` … `RET` and a prefix
  still go into the row.

## Decision

### A name typed whole

In every prompt that reads a path (`C-x C-f`, `C-x C-w`, `C-x d`, dired's `j`, `C` and `R`
targets, `+`, and `C-u`'s directory prompts), `RET` with no row moved to since the input last
changed gives the name typed after the last `/` when it is one of these:

- **A row's name, byte for byte,** without a directory's `/`. That row is given whatever row is
  selected: a file as before, and a directory with `/` at its end, at once, not gone into. Among
  rows of one name, which differ only in the directories a segment matched, the selected row
  wins, else the first.
- **`.` or `..`:** the directory typed or the one above it, which no row stands for, given as
  typed with `/` at its end. A prompt for a file expands it, as before (ADR 0087), and a prompt
  for a directory gives it as typed, which the host cleans.

Giving a directory with `/` at its end reuses what a path typed with `/` already does:
`find-file` lists it at once, `write-file` writes into it, dired's `C` and `R` put the rows into
it, and `j` moves to its row.

What stays as it was:

- **A prefix** (`su` with `sub/` selected), **a row moved to** (`C-n`, `C-p`), and **`TAB`**: `RET`
  on a directory's row goes into it, and `TAB` puts the row in.
- **`M-RET`**, the input selected, and a directory typed with `/` give what is typed.
- **A link not yet looked at** is held for its look as before when it is the selected row, which
  an exact name is, as the matcher ranks it first. Once the look says it leads to a directory, it
  is given as one.

### The typed case decides

A name is typed whole only byte for byte. On a file system that ignores case, such as APFS by
default, `Sub` typed where the directory is `sub`: the matcher's smart case makes an upper-case
input match case-sensitively, so `sub/` does not match, the input is selected, and `RET` gives
`…/Sub` as typed, as before. The file system then finds it: `C-x C-f`'s loader finds a directory
and lists it, spelled `Sub`. Typed `sub`, `sub/` is given at once. One directory cannot list both a
file `sub` and a directory `sub`, so an exact name never matches two rows of one directory.

### `j` with `.` and `..`, the one difference from Emacs

Emacs 32's `dired-goto-file` matches a trailing `.` or `..` literally: `d/.` moves to the `.`
row and `d/..` to the `..` row (`d/sub/..`, `d/./b.md`, `d/` and `d` find no row). oso's `j`
reads a file prompt, whose answer is expanded (ADR 0087): `d/.` comes to `j` as `d/`, and `d/..`
as the directory above. `j` cannot tell them from the directory typed, so `j .` and `j ..` move
nothing, as before.

Not taken: reading the listing's own directory as the `.` row would make a bare `j RET` on the
default text jump to `.`, where Emacs stays; an answer that is not expanded for `j` alone would
add a prompt kind to `oso-core`'s API for one rare case.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR
named gains `amended by 0252` once this ADR is accepted.

- [ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md), "**`RET` on a
  directory enters it,** as `TAB` does": still so for a row selected by a prefix or moved to. A
  directory's name typed whole is given at once (this ADR).
- [ADR 0134](0134-a-directory-editor.md), "`C-x C-f`'s `RET` on a directory keeps entering it
  (ADR 0087 unchanged)": as above.
- [ADR 0141](0141-the-directory-a-buffer-stands-in.md), "`RET` on a directory's row enters it;
  `RET` on the directory typed lists it": `RET` on a directory's name typed whole lists it too.
  "Typing a name selects the first match": what `RET` gives is the name typed whole when there
  is one, even where the first match is another row, as for `.`.

## Consequences

- `C-x C-f sub RET` lists `sub`, `C-x d sub RET` lists it, and dired's `j sub RET` moves to its
  row, each with one `RET`, as in Emacs.
- `C-x C-f . RET` lists the directory and `.. RET` the one above it, instead of going into the
  first dot file's directory.
- Going into a directory by name takes `/` or `TAB` after it, as it does in Emacs.
- The matcher already ranks an exact name first, so a name typed whole rarely differs from the
  selected row; the rule decides it where it does, and for `.` and `..`, which have no row.
- The code is `oso-core`'s `editor/files/submit.rs`, which `submit_path` moved into, as
  `editor/files.rs` was at its size limit; no public item changes.

## Alternatives considered

- **`RET` gives any directory row, as vertico's `RET` with `find-file` does.** Not chosen by the
  author: `C-n` … `RET` and a prefix going into a directory are kept, as ADR 0087 and ADR 0141 set.
- **Match a name typed whole ignoring case on a file system that does.** The prompt does not know
  which file systems ignore case, and the typed text is given as typed anyway, which such a file
  system finds.
- **Keep `RET` going into a directory and add a key to give it.** `M-RET` already gives what is
  typed; the author asked for Emacs's `RET`.
