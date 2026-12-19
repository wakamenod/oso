# 0265. Agents make spaces

- Status: Accepted, amended by 0275 and 0140 ("A calm pane, as amended", 2026-12-19); its context's `space-new` by 0136 ("A new space's repository, as amended", 2026-12-16)
- Date: 2026-12-11

## Context

The author asked that agents be able to make an issue space, as the person's `space-new` does.
Today only the person makes one: `space-new` is reach `Person`
([ADR 0085](0085-agent-channel-and-oso-mcp.md)), and [ADR 0136](0136-issue-spaces.md) says "No
tool makes, closes or reopens a space" ([ADR 0219](0219-agents-close-spaces.md) since let agents
close one). A space widens what agents reach: its repositories become its orchestrator's
`--add-dir`, its description is text its orchestrator is given, and making it starts a `claude`.
So this changes the trust model and the agent channel, a `REVIEW.md` gate.

### What `space-new` does today

- **It reads one text, a description** (at most 1 KiB, cleaned; refused from a buffer that may
  hold secrets, as its orchestrator is given it and agents read it; ADR 0159).
- **Its first repository** is the selected buffer's; with none, `space-add-repo`'s prompt reads
  a path. (Since 2026-12-16 a prompt always reads it, offering the selected buffer's first, and
  one oso does not trust is asked about before the space is made: ADR 0136, "A new space's
  repository, as amended". `space_new` is unchanged.) The worker checks it on a thread of its
  own as `space-add-repo` does: a main checkout whose `.git` the person or root owns, not a
  worktree, not the home directory or one above it.
  A repository oso does not trust joins restricted: no worktrees, workers or `--add-dir` until
  `trust-project`.
- **Names (ADR 0159, 0173):** a display name and a slug from the description, or from the
  person's `claude -p` when `[spaces] naming = "claude"`. The slug never changes: it is the
  space's directory under `[spaces] root`, its orchestrator's name and `SendMessage` address, and
  the name `move_to_space` takes. It is unlike every space's and session's name.
- **It enters the new space** with `*scratch*` alone, makes its directory, and starts its
  orchestrator there, as the person's act (`Origin::Person`): `--add-dir` for each trusted
  member, and oso's orchestrator text with the space's header, which gives the description as
  "a record agents in oso can edit too". At most 256 spaces are kept.

### The closest agent tools

| Tool | Who | Asks |
|---|---|---|
| `start_worktree_session`, `session_start` | any hosted session (repo of its space for an orchestrator) | unless allowed |
| `session_resume` | a space's orchestrator | unless allowed |
| `space_add_repo` | a space's orchestrator, own space | unless allowed *and* the repository is trusted and was known to oso before the call (ADR 0161) |
| `move_to_space` | an outside connection only | always (ADR 0151) |
| `space_close` | any hosted session, any open space | never (ADR 0219) |
| `restart` | any hosted session | unless `agents_restart_without_asking` (ADR 0230) |

"Unless allowed" is [ADR 0135](0135-agents-start-sessions-without-asking.md)'s rule: the
person's `config.toml` sets `[sessions] agents_start_without_asking = true` (read at oso's start
only, never from a file a group can change), the caller is a session the person started
(`Origin::Person` or `Answered`), the project is trusted, the caller has fewer than
`[sessions] agents_start_limit` (default 4) live sessions it started without asking, and the
person has not run `agent-starts-ask`. A session started without asking asks for its own
children, so the setting reaches one level. Every call that asks or changes counts toward 30 a
minute per session (ADR 0178).

## Decision

The author accepted this ADR on 2026-12-11, through the orchestrator session, choosing (a) for
each question below; Q4, not put to them, takes the recommendation (a).

### The tool (Q1)

- **`space_new { description, repo?, name? }`,** a `Change` session tool of
  `sessions::tools::TOOLS` and a channel method of the same name, `Asks::UnlessAllowed`,
  `starts: true`, for hosted sessions only (`outside: false`). `description` is taken as
  `space-new` reads it (at most 1 KiB, cleaned) and refused empty or with a control or invisible
  character. `repo` is an absolute path under `space_add_repo`'s rules (ADR 0161: a main
  checkout named as it is, no link, no `.` or `..`, not a worktree, not the home directory or
  above it); without it, the caller's own project root, which must be a main checkout. A space's
  orchestrator, which runs in no repository, names one. `name` is an optional display name,
  cleaned as `space-rename`'s and made unique as `space-new`'s is; the slug comes from it, else
  from the description, as ADR 0159's fallback makes one, and never from the agent as a slug.
- **Who (Q1 (a)):** any session oso hosts, through its bridge. No outside connection.
- **No naming run:** an agent's space takes ADR 0159's fallback names (from `name`, else the
  description), never `[spaces] naming = "claude"`'s run, so that an agent's text starts no
  `claude` beyond the orchestrator.

### Asking (Q2 (a), Q5 (a))

- **As `space_add_repo`:** no question only when ADR 0135's rule lets the caller go unasked
  (the setting, `agent-starts-ask`, a caller the person started, below `agents_start_limit`)
  *and* the repository is trusted now *and* was one oso knew when the call came, by device and
  inode. Otherwise the person is asked: `Agent: let session "oso-2" make space "Reports" over
  repository "/src/reports" and start its orchestrator there?`. `?` shows the whole description,
  the whole path, and what the space and its orchestrator get.
- **Any main checkout (Q5 (a)):** one oso does not trust always asks, and joins restricted, as
  for `space-new`; the question says so.
- **At the person's `y`** the repository is looked at again, and must be the same by real path,
  device and inode, as for `space_add_repo`. The person's `n` refuses the same call on that
  repository for 60 s.

### What the new space starts with (Q3 (a))

- **Made behind:** the person's frame and the space in front do not change; the new space is a
  row in `*Spaces*`, and its orchestrator starts behind (ADR 0144). The person enters it when
  they choose.
- **Its orchestrator** starts as `space-new`'s does, in the space's directory with `--add-dir`
  for a trusted repository, its parent the caller, its origin `Answered` after a `y` or
  `Unasked` without one. An `Unasked` orchestrator asks for each of its own starts (ADR 0135's
  one level).
- **The description is marked as the caller's words:** the space's record keeps `made_by`, the
  caller's name and session id; `*Spaces*` and `space_status` show it, and the orchestrator's
  header says that the space was made by that session and its description is that session's
  words, not the person's, to be weighed as a worker's message is.
- **The reply waits for the orchestrator's start** (or why it did not start) and gives, beside
  a start's fields (`session`, `directory`, `asked`, `mode`), `space` (the slug),
  `display_name`, `orchestrator` (its messaging name, as `session_list` gives it), `repository`
  with its `trusted`, and a `note` saying to hand over with `SendMessage` to that name. A space
  made whose orchestrator did not start stays, and the reply says why; the person starts it
  with `o`.

### Limits (Q4 (a))

- **Each caller makes at most 2 spaces in any hour** (a sliding window, kept by session in
  memory, as ADR 0178's), and **at most 4 open spaces made by agents** are kept; past either,
  the call is refused, saying how long to wait or to close a space first. Both are checked when
  the call comes and again when the space is made; a space counts once it is made. Nothing the
  person does is limited.
- **An unasked space's orchestrator counts toward the caller's `agents_start_limit`** while it
  runs, as any unasked start; past the limit, the call asks.
- **It counts toward ADR 0178's 30 a minute** once admitted.
- **Refused, each saying why:** 256 spaces kept already; the description empty or with a control
  or invisible character; a `repo` that is a worktree, holds a link, or is the home directory or
  above it; another agent's question open (unless it goes unasked); the person busy ("try
  again"); one look at a repository a caller at a time. Spaces off
  ([ADR 0194](0194-spaces-on-and-off.md)) does not refuse it, as agents' tools work then
  (ADR 0219).

### What the person sees

- The echo area and `*Messages*`: `Agent: session "oso-2" made space "Reports" over
  repository "/src/reports", without asking; its orchestrator starts` (no ", without asking"
  after a `y`). `*Agent*` logs `space_new: from oso-2`, then `made`.
- `*Spaces*`' row of the space says "made by oso-2".

### Code

- `sessions::tools`: the row (`space_new::TOOL`), and `space_new`'s rules as plain functions
  with tests: `makeable`, the question, the echo, the limits. `Guard` keeps each caller's
  spaces of the last hour. `resumable` moves to `sessions::tools::resume` to keep the module
  under its size.
- `channel::protocol::sessions`: `Call::SpaceNew`, `Hold::Person`. `oso mcp` describes it.
- `sessions::spaces`: `Stored::made_by` (`MadeBy`), read and written as `made_by` in the
  `spaces` file, which an older build leaves out on its next write; the restart's carry does
  not hold the spaces record, so its version is unchanged.
- The app: `app/sessions/tools/space_new.rs` (the call, `Plan::NewSpace`, the making), the look
  shared with `space_add_repo`, and `Then::MadeOrchestrator`, whose reply waits for the start.
- No library crate's public item changes.

## Use: a space around an existing conversation

The author wants a space over a fresh repository (`reports`, just `git init`ed)
around a conversation that runs outside oso. `space_new { repo }` then that conversation's
`move_to_space { space }` covers it, under three conditions:

1. **Trust.** A fresh repository is not trusted, so `space_new` asks and the repository joins
   restricted; `move_to_space` refuses an untrusted repository. The person runs `trust-project`
   on it first (or after `space_new`, before the move).
2. **The conversation's directory.** `move_to_space` takes the repository from the directory the
   conversation runs in (Claude Code's registry), and resumes it there. It works only if that
   directory is inside `reports`; if it runs elsewhere, the move adds that other
   repository to the space, or is refused when the directory is in no trusted repository.
3. **A first commit.** Worktrees, and so the orchestrator's workers, need a commit to branch
   from; a repository with none gets them only after one.

The moved conversation becomes a session of the space, never its orchestrator (ADR 0151).

## Changes to accepted ADRs

- [ADR 0136](0136-issue-spaces.md), "Session tools in a space", "No tool makes … a space": a
  hosted session makes a space with `space_new`, under this ADR's rules.
- [ADR 0121](0121-agent-sessions-and-spaces.md), the session tools' table: a new row,
  `space_new` | Change | a space over a repository's main checkout, asked as `space_add_repo`,
  made behind the person, its orchestrator started as the caller's start.
- [ADR 0178](0178-a-rate-limit-on-the-session-tools.md), "Which calls count": gains
  `space_new`.
- [ADR 0135](0135-agents-start-sessions-without-asking.md), "What it covers": gains `space_new`,
  whose unasked orchestrator counts toward the caller's `agents_start_limit`.
- [ADR 0159](0159-space-new-starts-the-orchestrator-and-display-names.md), "The flow of
  `C-c a O`": an agent's space is not entered, and takes the fallback names, never
  `[spaces] naming`'s run.

## Consequences

- An agent can set up a piece of work for the person, and hand it over, without the person
  typing `C-c a O`.
- Each space starts one `claude`, its orchestrator, and no naming run: the limits bound a loop's
  cost to 2 orchestrators an hour per caller and 4 open spaces.
- The spaces of the last hour are kept in memory: a restart forgets them, and the 4 open spaces
  still bound a loop across restarts. An older build's next write of the `spaces` file drops
  `made_by`, so such a space no longer counts toward the 4.
- A crafted description reaches a new orchestrator, marked as an agent's words. An `Unasked`
  orchestrator still asks for every worker, so it cannot fan out alone.

## Questions

The author chose (a) for each; Q4 was not put to them and takes (a).

1. **Who may call `space_new`.**
   (a) Any session oso hosts. *(recommended: the author's own use comes from orchestrators and
   ordinary sessions alike; the asking rule, not the caller's role, is the guard.)*
   (b) A space's orchestrator only.
   (c) Any hosted session, and an outside connection too, always asked (so the outside
   conversation could make the space and then move into it).
2. **Whether the person is asked.**
   (a) As `space_add_repo`: unless `agents_start_without_asking` allows it and the repository is
   trusted and was known to oso before the call. *(recommended)*
   (b) Always asked, whatever the configuration.
   (c) A new key, `[sessions] agents_make_spaces_without_asking`, off by default, with the same
   rules as (a).
3. **The new space and the handover.**
   (a) Made behind; the reply names the new orchestrator so the caller hands over with
   `SendMessage`; the description is marked as the caller's words in the record, `*Spaces*`,
   `space_status` and the orchestrator's header. *(recommended)*
   (b) As (a), plus a `brief` (64 KiB) typed as the orchestrator's first prompt, marked as the
   caller's.
   (c) As (a), but the new space is entered, as `space-new` does.
4. **Limits.**
   (a) 2 spaces an hour per caller, 4 open agent-made spaces, an unasked one counts toward
   `agents_start_limit`. *(recommended)*
   (b) 1 an hour per caller, 2 open.
   (c) No limit beyond ADR 0178's 30 a minute and the question.
5. **Repositories.**
   (a) Any main checkout; an untrusted one asks and joins restricted, as `space-new`.
   *(recommended: the fresh-repository use needs it.)*
   (b) Only a repository oso trusts; others are refused.

## Size

One pull request in two commits: the tool, its rules, the record's field and a new e2e flow
(`space_new.rs`); then `made_by` in `*Spaces*`, `space_status` and the orchestrator's header,
and the docs.

## Alternatives considered

- **A command an agent runs through `look`/`change`:** commands that make spaces are `Person`;
  making `space-new` `Change` would let any connected agent enter the person's frame into a new
  space.
- **Always ask, no limits:** simplest, but the author's orchestrators already run with
  `agents_start_without_asking`, and would ask for each space.
