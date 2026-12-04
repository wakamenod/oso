# 0226. A session finds its project at its start

- Status: Accepted
- Date: 2026-12-04

## Context

A hosted session's project (`Hosted::root`) is the root of the open project the UI found
where it starts: the selected buffer's project, when its root is the session's directory, or
one open in `*Sessions*`. A session started from a buffer of another project, or of none
(`C-c a c` from `*scratch*`, its directory the file's or the one oso started in), has no
project, even when its directory is a trusted project's root. A record kept before roots were
kept has none either, and keeps none on its resumes. Such a session's tools that need a project
refuse it ([ADR 0223](0223-a-session-in-no-project-is-told-why.md) says why), though it runs
in a project oso knows.

The author chose on 2026-12-04, through the coordinator, that a session finds its project at
its start and that its tools use it, as they use any session's.

## Decision

- **Where it is looked for:** when a start's order names no project, the start thread looks for
  the project whose root the session's directory is (`project::detect_root`), off the UI
  thread. The directory must be a project's root as the detector finds projects, spelled as
  the detector resolves it (a path through a link finds none), never the home directory; no
  directory above it is looked at. A start, a resume, a fork and an adoption do so alike. A
  space's own directory, which is no project, is never looked at (`App::space_at_directory`,
  as the UI decides when it orders the start: `Order::find_project`).
- **What it is:** the session's project, as one the UI found would be. Its record keeps it,
  `session_list` shows it, `*Spaces*` places the session under that repository, and its
  executables are not looked for in it. A resumed session whose record kept none takes it.
- **The start's own trust is unchanged:** it was judged before the project is looked for, so
  the baseline, a native session's gate and the trust kept for the session's tools
  (`hosting.trusts`) are as before. No trust is recorded for it.

## Changes to accepted ADRs

- [ADR 0121](0121-agent-sessions-and-spaces.md), step 3 ("The project root it runs in, if
  any"): a start that names none finds the one whose root its directory is, as above.

## Consequences

- **A session found so has the reach of one started from a buffer of that project.** Its
  tools act under an open buffer's trust of the project (`App::caller_root`), and the
  session's own terminal or transcript buffer counts as one, as for any session. So a session
  started with `C-c a c` from an unrelated buffer at a trusted project's root, which every tool
  needing a project refused before, may now:
  - start worktree sessions and sessions in the project (`start_worktree_session`,
    `session_start`), under its trust;
  - list and remove the project's worktrees by its own repository, as before by path
    ([ADR 0222](0222-worktree-remove-reaches-any-trusted-repository.md));
  - be resumed by an agent's `session_resume` without asking the person, where the project is
    trusted and the session runs in it (ADR 0153, judged as ADR 0135's Q4 judges a start);
  - on a later native resume, be admitted by its worktree's claim (ADR 0165, part 4a).
  Each is what a session started from a buffer of that project already gets, and each fails
  closed when the project is not trusted, or no longer.
- A session sits under its repository in `*Spaces*` however it was started.
- A former orchestrator, in its space's directory, still finds none.

## Alternatives considered

- **Keep the project for the record and `*Spaces*` only, never for the tools' trust:** the
  author chose the same reach as a session started from the project's buffer, which the person
  could have given it anyway.
- **Take the project holding the directory, not only the one whose root it is:** no start of
  the UI's gives a project but at its root, so this keeps that rule.
- **Find it on the UI thread:** it reads the disk.
