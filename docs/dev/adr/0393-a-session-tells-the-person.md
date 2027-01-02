# 0393. A session tells the person what they asked to be told

- Status: Accepted (the author, 2027-01-02); built: part (a) of step 1
- Date: 2027-01-02

## Context

The author says to an agent "tell me when the build has finished" and goes on with other work. The agent can wait, as what it left running in the
background starts its next turn. It cannot reach the person: the end of a turn is one line for 5 s, and only what waits for an answer makes a sound and has a
sign ([ADR 0121](0121-agent-sessions-and-spaces.md), [ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md), [ADR 0358](0358-a-sound-for-what-waits.md)).

"Tell me as this turn ends" would not do: the agent starts the build in the background and ends its turn at once, and an orchestrator's turns end all the time.

## Decision

- **A tool of oso's, `tell_person`,** with one line of text and an outcome, `done` or `failed`. It shows the words and changes nothing else.
- **It has a question's form in another colour** (the author): the sign in the selected window's header with the session's name and `C-c C-j`, a line in the
  echo area or a toast, and a block at the end of its conversation with a bar and a ground.
- **Blue** (the author), as a session that is done has in `*Spaces*`. A failure keeps the blue ground, and its mark and its word are red: a red ground is hard to tell from a
  question's amber for some eyes. Another mark (`✓`, `✗`) and another word (`tells you`, `failed`) say it without any colour.
- **It waits for no answer.** The sign does not blink, no key answers it, and what waits for an answer has the sign first; the notices are then the mark `✓ N` beside it.
- **`C-c C-j` goes to it after all that waits for an answer** (the author).
- **It stays until it was seen:** its block was in view for 2 s in front of somebody, who used oso within 30 s before it came, or since. A conversation left open on
  an empty desk shows it still when they are back.
- **Who may call it:** a session the person started, or wrote to. A worker that another session started tells that one. No other connection to the channel may.
- **At most 6 an hour for a session, and one a minute.** oso cannot know whether the person asked.
- **It runs with no question of Claude Code's,** as `session_report` does, by one rule that names it whole in the session's own settings. A question before it would be
  told as what waits for an answer.
- **It is not held back while the person types,** as other calls that change something are ([ADR 0085](0085-agent-channel-and-oso-mcp.md)): it takes no key and moves nothing, and they are told while they write.
- **Its words are an agent's:** one line of 120 cells, with nothing that hides or reorders, in quotes in the line, in neither the log nor `*Messages*`, and withheld from other agents.

### Steps

1. Native sessions on Claude Code: (a) the tool, the sign, the line and the block; (b) the sound; (c) what a session promised to tell, and that it no longer can.
2. Sessions in a terminal, and on opencode.
3. A key that asks the same of what runs without an agent.

## Part (a), as built

Built on 2027-01-02, with no sound yet.

- **The block stands after the session's rows,** where a request does, and not among them: a finished turn folds to one line
  ([ADR 0200](0200-a-native-sessions-finished-turns-fold-to-one-line.md)) and would hide it. Once seen it loses its ground and its bar, and it goes as the next turn starts that
  the person, another session or oso begins. The call stays in the transcript as any tool's.
- **A session has one notice at a time,** its newest. The sign counts sessions.
- **Going to one** puts the conversation at its end. `C-c C-j` in a conversation whose own notice is unseen shows it, takes it as seen, and goes to the next.
- **A turn's end is not told beside it:** while a session's notice is unseen, the line that it is done is left out.
- **In view as it comes,** the block says it, and no line does.
- **The faces** `Tell`, `TellTitle` and `TellFailed` have a ground of their own, `BgTell`, in each theme: the header's blue in oso's own, and in the others their done blue, 13 or 14% of it on
  their background.
- **Kept over `oso-restart`:** a notice nobody has seen, as an install and a restart are what follows "tell me when the build is ready". It comes back as its session does, with its sign and its block, and no line says it again.
  The count of the hour starts anew. The field guards nothing, so the state's version stays: an older oso loses the notices.
- **"The person wrote to it" is read from the conversation's rows.** A brief, oso's wake and another agent's message never count, live or read back. A worktree's brief whose starter is gone is drawn as
  the person's own, as the transcript does not say whose it is; here it does not count.

## When nothing would tell them

On 2027-01-02 the author asked for both of these: oso tells an end that nobody asked for, and a session shows what it promised to tell. The first is built here.

- **A session's process that ends by itself while background work of its ran** is told by oso, as a failure, with the same sign, line and block: `make-dist ended with work still running`. That is any end of
  the process that neither the person nor oso brought about, such as a crash or a kill from outside. What ran is what its stream listed last; one that never listed any has none.
- **Not known:** whether Claude Code lists "no work" just before it exits by itself. If it does, oso says nothing of such an end.
- **Not** where the person or oso ended it, or it goes on at once: a stop, a switch of its mode or to the terminal, an archive, an exit, a restart. Nor of an agent's worker that the person never wrote to.
- **All the words are oso's,** so nothing of an agent stands in it, and it counts to no limit.
- What the session itself told and nobody has seen stays in its place, as one session has one notice.

## Changes to accepted ADRs

- ADR 0315, where `C-c C-j` goes: to a notice, once nothing waits for an answer.
- ADR 0301, what a notice may say: what a session tells the person may be of a failure, as the end of a run may, since the header keeps it.
- ADR 0085, a call that changes something waits until the person stops typing: not this one.

## Not chosen

- **The notification tool that Claude Code brings.** It goes to the terminal or the phone, and oso shows nothing of it. It is in no session on another program, and what it says of
  having reached the person is not oso's to rely on. Taking its calls as this one's is left open.
- **A ground in red for a failure:** see above.
