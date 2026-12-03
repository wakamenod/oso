# 0223. A session in no project is told why

- Status: Accepted
- Date: 2026-12-03

## Context

A hosted session whose record names no project (`Hosted::root` is `None`) is refused every
session tool that needs one with "your session's project is not trusted; the person trusts it
with trust-project", and naming a repository with "your session is in no repository to name".
Neither is true or helpful: there is no project to trust. It happens:

- **To every orchestrator,** which runs in its space's directory, no project. A current one acts
  through the space's repositories by name ([ADR 0136](0136-issue-spaces.md), step 4); a
  former one reaches none. A session is a former orchestrator when the person replaced it
  (`space-orchestrator-replace`), when its space is closed, when its space's directory is no
  longer one oso makes under `[spaces] root` (the setting changed), when its space was made
  before oso kept the directory's identity, when the space has no directory, or when it runs
  in the space's directory though the record names another orchestrator or none. Such a
  session, resumed, could not even list worktrees, and was told its project was untrusted.
- **To a session started where no open buffer of the project was found:** `C-c a c` from a
  buffer of another project or of none, so that its directory was the file's or the one oso
  started in, though that directory is a project's root. A record kept before roots were kept
  stays so on its resumes. Finding such a session's project would give its tools that
  project's trust, so it is a decision of its own.

The coordinator decided on 2026-12-03 to change the words, which changes nothing any session
may do. Whether a former orchestrator should
reach its space's repositories, or the person adopt it as the orchestrator with a command, is
left to the author.

## Decision

### The words

- **A call that needs the caller's project,** from a session in none, says so and why, then
  what it may still name, never trust:
  - a former orchestrator: "your session is no longer its space's orchestrator: *why*. So it
    reaches no repository of the space by name, and it runs in no project; worktree_list takes
    a path in any repository oso trusts as "repo", and worktree_remove a worktree's path in
    one";
  - any other: "your session runs in no project: oso found none whose root is *its
    directory*", with the same hint.
  The *why* is one of: "the person replaced it with a new orchestrator"; "its space is closed";
  "its space was made before oso kept its directory's identity"; "its space's directory is not
  one oso makes under [spaces] root now"; "it does not run in its space's directory"; "its
  space has no directory"; "its space's record names another session, or none, its
  orchestrator; only the person changes that". `Stored::not_orchestrated_from` gives those
  about the space and its directory, and `Stored::orchestrated_from` is now its `None`.
- A session with a project that is not trusted is told so as before.
- **`space_status`** gives `your_role`: `orchestrator`, `former orchestrator` or `worker`,
  and `former_because`, the *why* above, for a former one (`null` otherwise). `you_orchestrate`
  stays. Its description says so.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0136](0136-issue-spaces.md), step 4, `space_status`: it also gives the caller's part and
  why a former orchestrator is one; a former orchestrator's refusals say why.

## Consequences

- A former orchestrator learns what it is and why, and what it can still do, instead of
  asking the person to trust a project that does not exist.
- A former orchestrator still reaches no repository of its space by name: that stays the
  author's to decide.

## Alternatives considered

- **Keep the words:** they send the person to trust a project that does not exist.
- **Say only that the session runs in no project:** a former orchestrator then cannot tell
  which of the several causes holds, nor whether the person can mend it.
