# 0197. Switching projects

- Status: Accepted (the author, 2026-11-29), amended by 0213 and 0330
- Date: 2026-11-29

## Context

The author uses projectile in Emacs with its keys on `C-c p`, and asked for two of them first:
`C-c p p` to switch to another project and `C-c p f` to find a file in the current one. In their
setup, projectile looks for projects under one directory of groups of repositories, and knows
the rest from visiting them. After a switch it runs projectile's default, a find-file in the new
project; the author's own setting meant dired, but its name was misspelled.

What is fixed already:

- [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md): a project is a
  directory holding `.git`, `.jj` or `.hg`, found by metadata alone, following no link,
  stopping at the home directory, at another user's directory and where the file system
  changes. A git worktree claims its main repository. `C-x p f` (`project-find-file`) lists a
  project's files on a worker, streamed into the float as they are found, walked again each time.
  Nothing of it runs a program, in restricted mode too.
- [ADR 0148](0148-recent-files.md): the editor keeps the 100 files visited last.
- [ADR 0121](0121-agent-sessions-and-spaces.md) and [ADR 0136](0136-issue-spaces.md): spaces
  hold repositories, and `space-new` completes over the repositories oso knows.
- [ADR 0134](0134-a-directory-editor.md): dired opens a directory's listing.
- [ADR 0108](0108-the-user-configuration-file.md): one configuration file, `config.toml`.

`C-c p` was bound to nothing. Emacs leaves `C-c` and a letter to the person; oso has taken such
keys at the author's wish before (`C-c a`, `C-c t`), and the person unbinds one in
`config.toml`'s `[keys.global]`. In a terminal the global `C-c` keys do not apply after `C-c`
([ADR 0143](0143-agent-keys-on-c-c-a-and-an-agents-menu.md)), so there `C-c p` goes to the
program, as before.

## Decision

The author chose the first option of each question below on 2026-11-29, through the
coordinator, but the second on Q4 and Q5, and approved the new public items.

### `C-c p p`: `project-switch-project`

- **A new command, `Person`,** reading a project in the centred float labelled
  `Switch to project:`, and opening its root in dired (Q4 (b)). Nothing else changes: oso's
  current project is the buffer's, so no state of a current project is kept. The listing has no
  file and so no project, but it stands in its directory (ADR 0141): `C-c p f` there lists the
  root, and `C-c p p` there puts that root last.
- **The list (Q1 (a)), with no file of its own:**
  1. the roots oso knows, as `space-new` lists them: the open spaces' repositories, the
     sessions' roots and the projects of open buffers;
  2. the projects of the recent files, the most recent first;
  3. the projects found under the directories `[projects] search-path` names, the shallower
     first, then by path.

  Each root shows once. The current buffer's project goes last, so `RET` at once goes to the
  project before, as `C-x b RET` goes to the buffer before.
- **A git worktree is not listed (Q3 (a)),** only its main repository: the root whose `.git`
  file claims a main repository is left out. A submodule is listed.
- **A row (Q6 (a))** is the root's path from the home directory as `~/`, annotated `open` while a
  buffer's project is that root. A root whose path is not UTF-8 or holds a control or invisible
  character is left out, as the row's text is the answer, read back as the root's path. Only a
  listed row is taken.
- **The list streams (P1 (a)).** The float opens with the rows the last scan found, and asks the
  host for a scan. A thread of its own, `oso-scan`, checks each root oso knows and finds each
  recent file's project, sends those at once, then looks under the directories, sending what it
  finds at most every 50 ms. A row found again takes its new annotation. The count shows `…`
  until the scan ends, and `+` if it stopped at a limit. Closing the float or a newer one stops
  the scan at its next directory.
- **The scan runs nothing and follows no link below a directory named.** Each root is checked as
  ADR 0114's detection checks one, from its real place. Below a directory of `search-path` it
  enters only a directory that is not a link, is this user's or root's, is on the same file
  system and whose name does not start with `.`. A project is listed and not entered, and only
  if its real place is the path walked, so a directory swapped for a link since it was listed is
  not; a directory is looked at again just before it is listed. The directory named may itself
  be a link, as the person wrote it.
- **The directories are looked at level by level, all of `search-path`'s together,** so that a
  large tree under one cannot keep the shallow projects of the others out. Only a directory
  holding a marker is checked as a root; an entry that is no directory costs no look of its own.
- **Limits:** 4096 directories looked at, 65,536 entries read and 1000 roots found in a scan;
  past any, the scan stops and the count says `+`.

### `[projects]` (Q2 (a))

```toml
[projects]
search-path = ["~/src"]   # directories to look for projects under; none unless set
search-depth = 2          # how many levels below each: 1 to 4, 2 unless set
```

- `search-path` takes at most 16 absolute paths or paths starting with `~/`, with no `..`, each
  of at most 1024 bytes, and neither the home directory itself nor the root of the file system,
  which hold far more than projects. A bad one is said and left out; the rest are kept. A list
  of more than 16 is refused whole.
- With `search-depth = 2`, `~/src/work/app` is found under `~/src`.

### Keys (Q5 (b))

- `C-c p p` runs `project-switch-project` and `C-c p f` runs `project-find-file`, as `C-x p f`
  does. Nothing else is bound: no `C-x p p`, and a terminal's keys stay as they are.

### Public items

In `oso-core`: `ArgSpec::Project { list, history }`; `ProjectScanRequest { generation, live }`;
`Editor::open_project_list(list, prompt, history)`, `Editor::take_project_scan` and
`Editor::projects_scanned(generation, rows, end)`.

### The agent channel

`project-switch-project` is `Person`: it reads a prompt. The channel never sees the list, as it
sees no prompt's rows.

## Questions

Put to the author through the coordinator, the recommended option first.

1. **Where the list comes from:** (a) no file of oso's: what oso knows, the recent files'
   projects and a scan of `search-path`; (b) (a) and a state file of projects visited and
   switched to, as projectile's bookmarks, at most 500; (c) no scan.
2. **The scan's setting:** (a) `[projects] search-path` and `search-depth`, 2 by default;
   (b) a depth for each directory, as projectile's `(dir . depth)`; (c) no setting, `~/Projects`
   always.
3. **Worktrees:** (a) left out, the main repository listed; (b) listed.
4. **After the switch:** (a) find a file in the project at once, projectile's default; (b) open
   its root in dired; (c) (a), and dired with `C-u`.
5. **Keys:** (a) `C-c p p`, `C-c p f` and project.el's `C-x p p`, a terminal's keys unchanged;
   (b) `C-c p p` and `C-c p f` only; (c) (a), and `C-c p p` and `C-c p f` in a terminal's
   keymap too, as `C-c a` is.
6. **A row:** (a) the `~/` path, `open` while a buffer is in it, the current project last;
   (b) the name first, the path as its annotation; (c) (a) and `restricted` while untrusted.
7. **Public items:** (a) `ArgSpec::Project { list, history }`, and the list's own entry points
   in the editor; (b) a field on `ArgSpec::ProjectFile`.

P1. **How the list fills:** (a) it opens with what the last scan found and grows as a new scan
finds more, as `C-x p f`'s list does; (b) the host scans ahead and the list opens with what it
holds then, a repository cloned since showing at the next opening.

## Consequences

- A project is a key away from any buffer but a terminal, whose `C-c` keys stay its program's;
  `M-x project-switch-project` works there.
- The list is built afresh each time: a repository cloned under `search-path` shows the first
  time, and one removed goes once a scan ends without it. A project neither in a space, a session,
  an open buffer, the 100 recent files nor `search-path` is not listed; a state file can come
  later (Q1 (b)).
- Looking for projects touches only metadata, `.git` files of at most 1 KiB and directory
  listings, on its own thread. A slow or hung file system stalls that thread only, and the
  scans after it wait, the count showing `…`.
- `oso-core` gains the list's entry points above, and the tip crate the module `project::scan`
  under `project`, and `app/project_lists.rs`. No layer changes.

## Changes to accepted ADRs

None. `C-c p f` is a second key for ADR 0114's `project-find-file`.

## Alternatives considered

- **Running `git ls-files` or `ghq list`:** runs a program, in a repository that may not be
  trusted (ADR 0114, Q1), and lists only what one tool knows.
- **A current project kept by the editor, as projectile's:** oso's project is the buffer's, and
  the dired listing the switch opens stands in the new root.
- **Opening a file at once after the switch (Q4 (a)):** what the author's Emacs does today; the
  author chose dired, which their setting meant.
