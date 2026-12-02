# 0213. A listing's project

- Status: Accepted (the author, 2026-12-03)
- Date: 2026-12-02

## Context

The author opened a dired listing ([ADR 0134](0134-a-directory-editor.md)) of a git repository
and pressed `C-x g`. oso said "Not in a project". `M-x trust-project` said the same. A file of
the same repository is in its project
([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)), so the listing should
be too.

The cause: a buffer gets a project only from the host's detector, and the editor asks the
detector only about a buffer's file, or about a hosted session's directory
([ADR 0132](0132-a-session-mode-for-hosted-sessions.md)). A listing has neither, so it never
asks and is in no project. [ADR 0197](0197-switching-projects.md) states this ("The listing has no
file and so no project"). Commands that fall back to the directory a buffer stands in
([ADR 0141](0141-the-directory-a-buffer-stands-in.md)), as `C-x p f` does, still worked, but only
on the listed directory. Commands that need the buffer's project refused.

The path through a link, such as a home folder linked to cloud storage, is not the cause. The
detector resolves a session's directory to its real place before it walks up, and a listing's
directory takes the same route.

## Decision

- **A listing is in the project of the directory it lists,** found as a hosted session's
  directory is. The editor asks about the stand-in name `*session*` inside that directory. The
  detector resolves the directory to its real place, then walks up from it with ADR 0114's rules
  unchanged: no link followed, the home directory never a project, and a stop at another user's
  directory or another file system. A directory that does not resolve is in no project.
- **It asks when it is made**, including a listing carried over a restart. It asks again when it
  lists another directory (`RET` on a directory, `^`, a rename). From then until the answer
  comes, it is in no project, so that no command acts on the project it left. An answer for a
  directory it no longer lists is dropped, as a file's is.
- **It is asked again when the record of trusted projects changes** while it is in no project, as
  a file is.
- **Trust is unchanged.** A listing in an untrusted project gets the same restricted answers as
  the project's files: `C-x g` says the project is restricted, and the mode line shows
  `RESTRICTED`. Listing a directory still runs nothing and needs no trust (ADR 0134).
- **A new terminal or session started from a listing starts in the directory it lists**, as it
  did before the listing had a project (the author, 2026-12-03). One started from a file still
  starts at its project's root. The listing's project root is still kept out of the child's
  `PATH`, as for a file's terminal.
- No new public item: `Editor::add_listing` and `Editor::set_listing_text` ask for the project
  through the existing `take_project_requests`.

## Changes to accepted ADRs

- [ADR 0197](0197-switching-projects.md), `C-c p p`: "The listing has no file and so no project,
  but it stands in its directory (ADR 0141)". Now the listing a switch opens is in the project
  whose root it lists. `C-c p f` there still lists the root, and `C-c p p` there still puts that
  root last, now because the listing is in that project.

## Consequences

- In a listing anywhere inside a repository, these act on the repository's project as they do in
  its files: `git-status` and the other source control commands that start from the buffer's
  project (`C-x v l`, `remove-stale-lock`, `show-discarded`), `trust-project`,
  `untrust-project`, the review commands, worktree sessions, and the agent channel's notion of
  the selected window's project.
- `C-x p f`, `C-x p g` and `M-s r` in a listing of a subdirectory now cover the whole project,
  not only the listed directory, as the author chose. A new terminal or session started from
  such a listing still starts in the listed directory.
- The mode line of a listing shows the project's name, and `RESTRICTED` when it is not trusted.
- Each listing costs one request to the `oso-project` thread when it is made or moves, as a file
  does. Moving through directories in one listing asks once per directory. Only the newest
  request of a buffer is kept, and stale answers are dropped.

## Alternatives considered

- **Fall back to the listed directory in each command**, as `C-x p f` does. That needs a
  detection per command and would leave trust, the mode line and every later command to handle
  listings again. A buffer's project is already the one place that answers this.
- **Give listings no project and change only `git-status`.** `trust-project` and the other
  commands would still refuse, and the two places would disagree on the project.
