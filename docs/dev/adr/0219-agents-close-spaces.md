# 0219. Agents close spaces

- Status: Accepted, amended by 0248, 0253 and 0275
- Date: 2026-12-03

## Context

Only the person closes an issue space: `space-close` and `A` on a space's row in `*Spaces*` are
`Person` ([ADR 0136](0136-issue-spaces.md), Q9; [ADR 0194](0194-spaces-on-and-off.md);
"A chosen space is closed, as amended", 2026-11-24), and ADR 0136 says "No tool makes, closes or
reopens a space". A space's orchestrator that finished its issue cannot end its own space; the
person has to.

Closing is reversible. `space-close` refuses while a session of the space works or needs input,
stops the idle ones, marks the space archived and keeps its worktrees, branches, directory and
the sessions' conversations; `space-reopen` opens it again.

The author chose, through the orchestrator session on 2026-12-03:

- Any agent session oso hosts may close any open space, by its name, with no question.
- It does what `space-close` does, with the same refusals, and says which session closed which
  space.
- A session closing its own space is not kept back by its own running turn: the close waits
  for that turn to end.
- (Q1 (b)) As no one is asked, a session that runs is held to `session_archive`'s rule for a
  stop ([ADR 0179](0179-agents-archive-sessions.md)): idle on screen *and* by Claude Code's
  registry, so that a background shell, such as a build, keeps the space open. The person's
  `space-close` stays as it is.
- (Q2 (a)) What is said goes to the echo area, `*Messages*` and `*Agent*`; the closed space's
  row shows nothing more.
- No `space_reopen` tool.

## Decision

- **`space_close { space }`,** a `Change` tool of `sessions::tools::TOOLS`, `Asks::No`, not
  destructive, for hosted sessions only (`outside: false`), starting no session
  (`starts: false`). Its channel method has the same name. `space` is the name the person sees
  or the slug, as `space_status` gives them (`display_name`, `space`), at most 100 bytes, found
  as `space-close` finds its answer (`Spaces::open_named`). An unknown name is refused, and so is
  one two open spaces are called. Its reply is held as any request's (`Hold::Usual`): it waits
  at most for one look at the registry.
- **Who:** any session oso hosts, through its bridge, as every session tool but the reading ones
  and `move_to_space`; no outside connection. Any open space, its own or another's.
- **What keeps the space open,** each refused with the session named and nothing changed: a
  session of the space that runs and is not settled on screen (idle, done or ready for review),
  one whose terminal's input box holds text (the person's draft, which a stop would lose), one
  being started, one oso hung up that has not ended, one whose process oso does not know, and
  one whose own registry entry (`<pid>.json`, read on `oso-session-idle` by
  `registry_look::spawn_looks`) is missing, cannot be matched to its process, or says anything
  but `idle` (`sessions::tools::registry_idle`): `shell` is refused with "a background shell of
  that session still runs". Every rule is looked at again on the UI thread once the registry is
  read: the same space, open, the same caller on the same connection, the same sessions with the
  same processes. A look that takes over 5 s is answered that the space stays open. One look a
  caller at a time.
- **The close** is `space-close`'s: the space is archived, its idle sessions stopped as `k`
  stops them, quietly (`App::stop_quietly`), and nothing more starts in it. Its worktrees,
  branches, directory and conversations stay. It goes only while the person is free
  (`App::agent_waits`: no prompt, no typing just now), else the call is refused as any other
  that changes is.
- **The caller's own space** (the caller is one of its sessions, as `space-close` counts them):
  the caller's running turn does not keep it open. The other sessions are checked as above and
  the call answered at once, `closed: false`, `closes: "after this turn"`, with a note. The close
  then waits, in memory, one a space. Once oso has seen the caller's screen not settled since
  the call (working or asking, as it is while it calls the tool) and then settled with nothing
  in its input box, and the person is free, every session of the space, the caller too, is checked again by the
  same rules, registry included, and the space closes, the caller stopped with the others. It
  waits on, looking again each second, while the caller's registry entry does not yet say idle,
  or a look at it does not answer, for up to 30 s from its screen's turn end. It is dropped,
  saying why in the echo area:
  - when another session of the space keeps it open then;
  - when the caller's registry does not say idle, or does not answer, within those 30 s, as a
    background shell of its own keeps it running;
  - when the caller's turn has not ended within 10 minutes of the call: the reply tells the
    agent to end its turn now, so a later end may be of a turn the person started;
  - when the caller stops, is hung up or goes before the space closed, or leaves the space;
  - when the person turns the agent channel off, which takes back every agent's reach;
  - silently, when the space is closed meanwhile by the person or another agent.
  A turn that starts before oso saw the end of the one that called does not drop it: the close
  waits for the next end oso sees. oso's restart drops it: it is never written, and the reply's
  note says so. Another `space_close` of a space whose close waits is refused, naming the
  caller it waits for. A connection that goes leaves the waiting close in place: it waits for
  the session, not the connection.
- **Rate:** a call is admitted (`App::admit_tool`) before the space is even looked up, so
  every answer, a refusal too, counts toward the 30 a minute of
  [ADR 0178](0178-a-rate-limit-on-the-session-tools.md), unlike an archive's: a refusal names a
  session of the space and how it stands, which `session_list` and `space_status` do not show an
  orchestrator for another space. Only a call refused while the person is busy costs nothing.
- **Spaces off** ([ADR 0194](0194-spaces-on-and-off.md)): the tool works, as agents' tools do.
- **What is said:** the echo area and `*Messages*`: `Agent: session "orch" closed space "Fix
  login"; space-reopen opens it again`; for its own space first `Agent: session "orch" closes
  space "Fix login" once its turn ends`, then `… closed space "Fix login" after its turn; …`, or
  `Agent: session "orch"'s close of space "Fix login" was dropped: WHY`. `*Agent*` logs
  `space_close: from orch`, then `closed`, `kept open`, `waits for the caller's turn`,
  `closed after the caller's turn` or `dropped`. The reply: `space`, `display_name`, `closed`,
  and `stopped` (the names stopped) or `closes` and `note`; `display_name` with no invisible
  character, as `space_status` gives it.
- **New items,** all in the binary crate: `Call::SpaceClose`, `MAX_SPACE_LABEL`;
  `sessions::tools::close` (`Standing`, `keeps_open`, `registry_keeps_open`, `closed_said`,
  `close_waits_said`, `close_dropped_said`, `WAITS_NOTE`); `registry_look::spawn_looks`;
  `UserEvent::SpaceCloseLooked`; in the app, `app/sessions/tools/close.rs` (`Closes`) and
  `close/waiting.rs` (the close that waits for its caller's turn),
  `app/sessions/spaces/closing.rs` with `App::archive_space`, the archive and stops
  `space-close` and the tool share. No library crate's public item.

## Changes to accepted ADRs

- [ADR 0136](0136-issue-spaces.md), "Session tools in a space", "No tool makes, closes or
  reopens a space …": a hosted session closes an open space with `space_close`, under this ADR's
  rules. No tool makes or reopens a space.
- ADR 0136, "A space (Q2, Q9)", "Lifetime (Q9): a space is open until `space-close`": or an
  agent's `space_close`.
- [ADR 0121](0121-agent-sessions-and-spaces.md), the session tools' table: a new row,
  `space_close` | Change | an open space by name, as `space-close`, each running session idle on
  screen and by the registry; the caller's own space once its turn ends.
- [ADR 0178](0178-a-rate-limit-on-the-session-tools.md), Decision, "Which calls count": the
  list gains `space_close`.

## Consequences

- An orchestrator ends its space when its issue is done, and the person sees which session did.
  The person brings it back with `space-reopen`, then resumes its sessions.
- Any hosted session, a worker or another space's orchestrator, can close any open space whose
  sessions are all idle, and learn from its refusals, 30 a minute, the names and states of
  another space's sessions. A prompt injection can end a space the person is not using; what it
  costs is the stopped idle sessions, which `space-reopen` and `session-resume` bring back. A
  space in front closes under the person's eyes, so it waits while they type.
- A background shell (a build, a test run) keeps a space open, which the person's `space-close`
  does not check. An agent's close is stricter than the person's, as an agent's archive is.
- A session the person looks at, with nothing in its input box, is stopped with the others:
  unlike `session_archive`'s stop, which asks for a session in the selected window, a close asks
  no one, and a space whose orchestrator the person watches could otherwise never close. A
  draft in the input box keeps the space open, and typing holds the close back.
- A close of the caller's own space is answered before it happens, and its outcome is only said
  in the echo area: the caller, stopped by then, does not learn it.
- The registry half is advisory against an agent of the same user, as for `session_archive`.

## Alternatives considered

- **The person's rule only (Q1 (a)):** a worker's background build would be killed with no one
  asked.
- **"Closed by" on the closed space's row (Q2 (b)):** a record field for a line the echo area
  and `*Messages*` already give.
- **Ask the person:** closing is undone by `space-reopen`, so the author chose no question.
- **Drop a waiting close when another turn starts:** oso cannot tell a turn it missed the end of
  from the one that called, so it waits for the next end it sees instead.
- **A turn's end as a settled state newer than the call:** a state that goes from done to idle
  as the person looks at it is newer too, and would close the space before the turn ends.
- **Keep a waiting close across a restart:** a record field for a moment that rarely spans a
  restart; the note tells the agent to call again.
