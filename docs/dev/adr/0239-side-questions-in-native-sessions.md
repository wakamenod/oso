# 0239. Side questions in native sessions (`/btw`)

- Status: Accepted (the author, 2026-12-06), "Cancel, time-outs and errors" amended: a control layer not up yet (2026-12-20)
- Date: 2026-12-06

## Context

Claude Code's terminal UI has `/btw`: a question asked beside the conversation while a turn
runs. The turn is not interrupted. A separate, tool-less call answers from the conversation's
context, and neither the question nor the answer enters the transcript. The author uses the same
feature in their Emacs package ECC (GPL-3.0-or-later), shown in a posframe. ECC's behaviour and
the wire protocol were read for this ADR, from its notes (`docs/btw.md`, `docs/verified.md` of
2026-09-09) and its code. Nothing of ECC's code, text or comments is copied here or will be.

oso already plans it. [ADR 0165](0165-native-claude-sessions-the-route.md) names
`side_question` as one of tier 2's control requests, in step 5, and its port table offers a
tier 1 fallback: a one-shot forked `claude -p`. Proposal 17 of
[native-sessions-ux.md](../native-sessions-ux.md) puts `/btw` in a top-edge float, "streaming",
out of the history, closed with `C-g`. Neither is built.

### The wire, as measured and read

`/btw` is not a slash command. The terminal UI catches the input line itself; `system/init` and
`initialize` never list it. On the stream-json channel it is a control request.

- **The request** (oso → CLI):
  `{"type":"control_request","request_id":ID,"request":{"subtype":"side_question","question":TEXT,"history":[{"question":Q,"response":A,"fallback_notice":N?}, …]}}`.
  `history` is optional. The CLI threads nothing between side questions over `-p`: it calls its
  answerer with history threading off, so earlier exchanges are context only if the client sends
  them back.
- **Progress** (CLI → oso), before the answer:
  `{"type":"system","subtype":"control_request_progress","request_id":ID,"status":"started","uuid":…,"session_id":…,"written_at":…}`.
  `status` is `started`, or `api_retry` with `attempt`, `max_retries`, `retry_delay_ms` and
  `error_status`.
- **The answer:** a `control_response` of subtype `success`, whose `response` holds `response`
  (the text, or `null`), `synthetic` (a boolean) and, when a refusal moved the call to another
  model, `refusal_fallback` (`original_model`, `fallback_model`, `content`). **The answer comes
  whole, in one line. Nothing streams**: the CLI's answerer passes on only API-retry messages
  while it runs. Proposal 17's "streaming" cannot be built on this wire.
- **`synthetic: true`** marks text the CLI wrote itself, not the model: an API error, as
  `(API error: …)`, or a model that tried to call a tool. When the model wrote tool calls as
  text, the CLI keeps the text and appends a note that nothing ran.
- **A cancel** is `{"type":"control_cancel_request","request_id":ID}`. A question still being
  answered then gets a `control_response` of subtype `error` that says "Side question cancelled".
- **Context.** The answer is made from the session's live messages. While a turn runs, the
  unfinished assistant message is left out, and each tool call still running is given a
  placeholder result that says it is still running in the main conversation. The model gets every
  tool denied ("Side questions cannot use tools"), one turn, no cache write and no transcript.

Measured on 2026-12-06 with CLI 2.1.337, `claude -p` stream-json in and out, `--model haiku`,
`--tools ""`, `--strict-mcp-config`, `--no-session-persistence`, `--disable-slash-commands`,
`--setting-sources ""`, in a scratch directory with a scratch `CLAUDE_CONFIG_DIR`. That config
is signed out, so no model was called and nothing was spent:

1. `side_question` is taken before any turn, between turns, and during one: each got one
   `started` progress line, then a `success` answer.
2. Signed out, the answer is `{"response":"(API error: Not logged in · Please run /login)","synthetic":true}`.
   So **an API failure is a success with `synthetic: true`, not an error answer.**
3. Two side questions sent at once were both taken and both answered. `-p` does not refuse a
   second one. The `side_question_busy` refusal the binary knows is for a server-hosted session.
4. A cancel for a question already answered got no reply at all.
5. A `question` that is not a string was not refused: it came back as a synthetic API error
   naming a JavaScript type error. oso must check its own input.
6. `system/init`'s `capabilities` has no entry for side questions: whether the CLI takes the
   request is known only from the answer.

Read from the 2.1.337 binary, not measured:

- The `-p` handler reads `question`, `history`, `by` and `can_read`, and passes on the first
  three. `can_read` is not used in this version; `by: "app"` only changes what the call is
  counted as. oso sends neither. An `image` field exists only on the bridge path, not on `-p`.
- The handler gives up after 660 s ("side_question timed out").
- A request id delivered twice joins the run already in flight.

From ECC's measurements of 2026-09-09 (CLI 2.1.266, haiku, signed in), which the 2.1.337 code
still matches: the answer knew a number set in an earlier turn; `history` carried a follow-up;
the answer arrived in the middle of a running turn, which went on undisturbed; the cancel answer
is as above; and a diff of `~/.claude/projects/…/ID.jsonl` before and after four side questions
showed none of them written.

Measured signed in on 2026-12-06, once, with the author's leave (Q9): CLI 2.1.337, the author's
own config directory, the same flags, a scratch working directory, a few tenths of a US cent.
The scrubbed lines are the fixture `fixtures/2.1.337/side_question.jsonl`.

1. A side question asked between turns answered from an earlier turn: `4271`, in 0.8 s.
2. A follow-up with that exchange in `history` built on it: "add 1" answered `4272`.
3. A side question asked 0.3 s into a turn answered before the turn's own reply came, and the
   turn went on to its `result`.
4. A cancel 0.4 s after asking was answered at once with `error`, "Side question cancelled".
5. **A side question survives a tier 2 `interrupt`:** asked during a turn, then the turn
   interrupted 0.6 s later; the turn ended `aborted_streaming`, and the side answer came 2 s
   after that, whole.
6. A question that needs a file came back as plain text from the model, saying it cannot read
   files from a side question, with `synthetic: false`.
7. **Its cost is the session's:** the next `result`'s `model_usage_since_last_result` and
   `total_cost_usd` include the side questions' tokens (313 output tokens against the turn's
   own 301, after three short answers). The answer itself carries no usage.

## Decision

### Asking

- **`/btw QUESTION` in a native session's composer, sent with `C-c C-c`, asks a side question**
  of that session instead of sending a message. The composer's text matches when, after leading
  blanks, it starts with `/btw` followed by a blank or the end, in any case, as the terminal
  matches it. The question is the rest, trimmed, and may span lines.
- **It is taken before the queue.** It works while a turn runs, while messages are queued, and
  while a request waits for the person. It is never written as a user message, never queued, and
  `C-u C-c C-c` does not interrupt for it. The composer's checks that come first still apply: a
  secret yank refuses it, and so does text over 64 KiB.
- **A bare `/btw`** opens the session's side questions, as `side-question` does (below). With
  nothing asked yet, the echo area says `/btw takes a question`. The composer keeps its text when
  nothing was asked and is cleared when a question was asked, as after a send.
- **Completion** of `/` in the composer lists `/btw` as oso's own command, annotated "side
  question: not sent to the conversation".
- **`side-question`** (`C-c a q`, Agents menu, Talk group, "side question…"; Q2):
  - in a native session's transcript or composer, it opens that session's side questions, or,
    with none, reads a question in the minibuffer;
  - elsewhere, it first reads which running native session, with completion, the last selected
    one first;
  - in a TUI-hosted session's terminal, it says that `/btw` is typed into the terminal there.
  - It is `Person`, as `claude-usage` is: it spends the person's plan on a model call, and the
    question is the person's.

### Where it shows

- **`*btw: NAME*`, one internal buffer per native session**, shown in ADR 0193's buffer float
  **centred, as `*usage*` is** (`FloatPlace::Centred`, ADR 0208): at most 100 columns and 75%
  wide, 30 rows and 60% high (Q1, the author's choice). As with any buffer float, it is the
  selected window while open, and any key that is not its own closes it and acts in the window
  beneath. So typing in the composer goes on at once.
- **Its text**, oldest first, is each exchange:
  - the question as `/btw QUESTION`, in `SessionHeading`;
  - a dim notice line when the answer came from a fallback model;
  - the answer drawn as a reply is in the transcript (ADR 0165, "The look: Markdown"): no
    Markdown marks and fences highlighted, through the same code, so model text is held to the
    same rules as a reply's;
  - a synthetic answer, or oso's note of an error, in `SessionQuiet`.
  The question being answered comes last, with `waiting · 4 s` updated each second, or
  `Retrying (2/10)` while the API retries.
- **When the answer comes and the float is closed, it does not reopen** (Q4), because reopening
  would take the person's keys. The session's footer shows `btw ✓` until the person opens the
  float, and the echo area says `Side question answered in NAME: C-c a q`. With the float open on
  that session, the answer is drawn in place and followed if the float's point was at the end.
- **Its keys** (mode `SideQuestion`), besides the float's `q`, `C-g` and scrolling:
  `a` asks another (minibuffer), `k` cancels the question being answered, `w` copies the last
  answer's raw Markdown, and `x` forgets the session's side questions.

### Follow-ups

- **oso keeps each session's exchanges and sends them back in `history`.** It sends the last 10
  exchanges that were answered by the model (not synthetic, not failed, not cancelled), within
  64 KiB in all, dropping the oldest first. A refusal fallback's notice goes back as
  `fallback_notice`. `x` forgets them, so the next question starts with no history.
- **One question at a time per session** (Q3). Asking while one is being answered says so in the
  echo area and leaves the composer's text in place. Different sessions each have their own.

### What is and isn't kept

- **Kept, in memory, for the life of the session in oso:** the last 100 exchanges, each answer
  cut to 256 KiB. They survive a process respawn, such as tier 1's interrupt or a mode switch: the
  conversation is the same one.
- **Not kept:** nothing on disk. The CLI writes nothing to its transcript, as ECC measured. oso
  writes nothing to the session's state, `session-search` (ADR 0145) does not see the exchanges,
  and an `oso-restart` drops them (Q6). Closing the session drops them.
- **The composer's prompt history** keeps `/btw QUESTION` as it keeps any text sent (Q5), so
  `M-p` brings a question back.
- **Agents never read them**: the buffer float withholds its buffer from the agent channel and
  the dev socket (ADR 0193), and nothing else exposes them.

### Cancel, time-outs and errors

- **`k` cancels**: oso writes `control_cancel_request`, marks the exchange "cancelled" at
  once, and ignores any answer that comes later. Closing the float cancels nothing: the answer
  still comes and is kept.
- **oso waits 120 s** (Q10), then cancels the same way and notes "Gave up after 120 s".
- **Each failure is noted on its exchange** and kept out of `history`:
  - an `error` answer: `Failed: REASON`, with the reason cut to 256 bytes and
    escaped as the control layer's errors are. An unknown subtype, from a CLI too old to know the
    request, reads as "This CLI does not answer side questions".
  - a `synthetic` answer: the CLI's own text, drawn dim. An API error, such as being signed out,
    comes this way.
  - `response: null` that is not synthetic: "No answer."
  - the process ends while a question waits (an exit, a restart, tier 1's interrupt respawn):
    "The session's process ended before it answered."
- **The control layer not up yet** (`initialize` not answered, its wait not over): asking says
  `Not asked: the session is starting. Ask again in a moment`, and the composer keeps the text.
- **No control layer** (tier 1, `initialize` refused or not answered in time): asking says
  `Side questions need the CLI's control protocol, which this session's CLI did not answer`.
  There is no tier 1 fallback (Q8).
- **No process** (a session stopped or not started): asking says to resume the session first.
- A tier 2 `interrupt` keeps the process, and a side question in flight survives it
  (measured): its exchange keeps waiting.

### Several sessions

- The exchanges, the question being answered, its time-out and the `btw ✓` mark belong to one
  native session. There is one buffer float at a time: opening a session's side questions
  replaces whatever float shows.
- An answer for a session the float does not show only marks that session and says so in the
  echo area. `*Spaces*` shows nothing new (improvement 4 adds it).

### Agents' tools

- **The side question has none.** The CLI denies every tool, `oso mcp`'s included.
- **Agents cannot ask.** `side-question` and the float's keys are `Person`. No session tool asks
  a side question; improvement 5 proposes one, which would need its own review of reach and cost.
- **Agents cannot read** the exchanges (above).

### Where it lives

- `sessions::native::wire::side`: the request's line with its `history`, and of an answer
  `response`, `synthetic` and `refusal_fallback`'s two model names and content, each held as the
  status line's texts are (a model's name whole or not at all, text cut to its limit).
  `control_request_progress` is read into an event of its own, so that it is never drawn as a
  note row. `wire::control` has the request's kind, `Request::SideQuestion`, and the cancel
  line, which any request could use.
- `sessions::native::side`: the rules, with no thread and no UI. That covers the exchanges, the
  question in flight with its deadline, the `history` built within its bounds, what each answer
  and failure comes to, and the `/btw` match.
- `app/sessions/hosting/native/side.rs`: the time-out in `natives_deadline` and `natives_due`,
  and in PR 2 the buffer, the float and the footer mark. `control_event` routes the progress and
  the answer, and a process's end ends the question in flight.
- `sessions::stream`: `Stream::side` writes the lines `side` makes, of a type only it makes.
- `commands::agent_sessions` and `bindings::agent_sessions`: `side-question` and the float's
  keys.
- The e2e tests' fake `claude -p` answers `side_question` as the recording did.

### The public API it expects

In `oso-core`, with no new module or trait:

- `Mode::SideQuestion`, the float buffer's mode, read-only like `Mode::Usage`;
- `NativeAction::{SideQuestionAsk, SideQuestionCancel, SideQuestionCopy, SideQuestionClear}`,
  the float's `a`, `k`, `w` and `x`;
- `SessionRequest::SideQuestion`, `side-question` from any buffer.

No new `Highlight`: the float uses `SessionHeading`, `SessionQuiet` and the warning face of
`*usage*`. Nothing changes in `oso-render`, the buffer float or `FloatPlace`.

### PR split

1. **The wire and the rules.** `Request::SideQuestion`, the cancel line, the progress event,
   the answer's fields, `sessions::native::side`, and the app's routing of the answer, the
   progress, the time-out and the process's end. Fixtures: the signed-out lines measured here,
   and the signed-in recording of an answer, a follow-up, a question during a turn, a cancel and
   an interrupt (Q9). Unit tests and the fuzz target for the new lines. No UI: as nothing asks
   yet, the rules that only the UI calls are marked as expected dead code until PR 2.
2. **The float and the keys.** The `/btw` match in `composer_send`, completion, `*btw: NAME*`,
   `Mode::SideQuestion`, the centred float, `side-question` on `C-c a q` from a native session's
   own buffers, the footer mark, the echo line and the public items above. Also the `ui.md`
   section and an e2e flow over the dev socket with a fake `claude -p` in `crates/oso/tests`
   (protected): ask, answer while open, answer while closed, a bare `/btw`, cancel, and a
   follow-up's `history`.
3. **The session picker.** `side-question` from any other buffer reads which running native
   session, with completion, the last selected first (split from part 2, 2026-12-06). It adds
   `SessionRequest::SideQuestionSession(String)`, the picker's answer, to the public items
   above.

## Improvements over ECC

Each was proposed for the author to pick. Cost is S days, M a week or so. The author's answer
(2026-12-06): 1 stays as decided above; 2 to 9 are not built now.

1. **The answer never takes the keys.** ECC redraws the posframe when the answer comes, if it
   was showing. oso does not reopen a closed float; it marks the footer `btw ✓` and says so in
   the echo area. Included in the decision above; drop it for ECC's way. Cost: S.
2. **`i` hands the exchange to the main conversation.** It puts "About your side answer: >
   ANSWER", with the question, into the composer as a draft, so a side finding becomes work
   without retyping. The terminal UI forks for this; a draft is simpler and keeps one
   conversation. Cost: S.
3. **Ask about the region.** `C-c a q` with an active region in a file buffer quotes
   `PATH:L1-L2` and the text (at most 8 KiB) under the question, and asks the session whose
   project holds the file, else asks which one. ECC asks from the prompt only. Cost: S.
4. **Unread answers in `*Spaces*`.** A session with an answer not yet seen shows `btw` on its
   row, and `RET` there opens the float. Useful with several sessions at once. Cost: S.
5. **An orchestrator asks its workers on the side.** A session tool `session_side_question`
   (`session`, `question`) lets a space's orchestrator ask one of its own workers, by the rules
   `session_answer` uses (ADR 0186), and returns the answer. It would replace "status?" messages
   that queue behind a worker's turn. Reach `Agent`, its own space only, the channel's 30 calls a
   minute, one in flight per worker. The answer is the worker's words, untrusted text for the
   orchestrator. Needs its own security review. Cost: M.
6. **Several questions at once.** `-p` answers concurrent side questions (measured). oso could
   let a second be asked while one waits, each with its own row, and `history` holding only the
   answered ones in the order they were asked. ECC refuses a second. Cost: S.
7. **Side questions survive `oso-restart`.** The exchanges go in the restart's handoff, so
   follow-ups keep their context. That puts the side text in the handoff file for the moment of
   the restart. Cost: S.
8. **A tier 1 and TUI fallback.** A one-shot `claude -p --resume ID --fork-session
   --no-session-persistence --tools ""` through `oso-platform::process` answers when the control
   layer is off, and gives TUI-hosted sessions the same float. It costs a process start of 1–2 s
   and sees only what the transcript has flushed. Cost: M.
9. **Edit and ask again.** `e` in the float puts the last question in the minibuffer for
   editing, then asks it. Cost: S.

## Questions for the author

The recommended answer is first in each. Answered on 2026-12-06 through the space's
orchestrator: the author chose Q1 (b), Q3 (a), Q6 (a), Q7 (a), Q8 (a) and Q9 (a); the
orchestrator took the recommendation, (a), for Q2, Q4, Q5 and Q10. The decision above follows
these answers.

- **Q1. Where it shows.** (a) A buffer float at the top, as proposal 17 says, keeping the
  composer in view. (b) Centred, as `*usage*` and ECC's posframe are. (c) A fourth dock slot
  above the composer (ADR 0170): no focus taken and nothing over code, but a new slot in
  `oso-core` and rows taken from the transcript.
- **Q2. The key.** (a) `C-c a q`, "side question…", in the Talk group. In a TUI session's
  terminal, session mode then makes `C-c C-q` run it, and it says to type `/btw` there. (b) No key:
  `/btw` in the composer only, and `M-x side-question`. (c) Another letter.
- **Q3. Questions in flight per session.** (a) One, as ECC has it. (b) Several (improvement 6).
- **Q4. An answer that comes while the float is closed.** (a) Mark and echo-area line; no reopen
  (improvement 1). (b) Reopen the float, as ECC's posframe redraws.
- **Q5. Prompt history.** (a) `/btw QUESTION` is kept like any text sent, so `M-p` brings it
  back. (b) Not kept, as the CLI keeps side questions out of its transcript.
- **Q6. Across `oso-restart`.** (a) Dropped, as the CLI keeps them nowhere. (b) Carried
  (improvement 7).
- **Q7. The agent tool.** (a) Not now; its own ADR if wanted (improvement 5). (b) In this ADR,
  as a fourth PR.
- **Q8. With no control layer.** (a) A message, no fallback. (b) The one-shot fork process
  (improvement 8).
- **Q9. A signed-in recording.** The probe here was signed out, so the model's side was taken
  from ECC's 2026-09-09 measurements and the 2.1.337 binary. (a) In PR 1, one recording with the
  author's own sign-in, after their OK: `--model haiku`, `--no-session-persistence`, a scratch
  working directory, no `/model` or `/config`, a few cents. It covers an answer, a follow-up, a
  question during a turn, a cancel and a tier 2 interrupt. (b) No recording; hand-written
  fixtures in the measured shape.
- **Q10. How long oso waits.** (a) 120 s, as ECC does, then cancel. (b) Until the CLI's own
  660 s.

## Changes to accepted ADRs

- **ADR 0165, the port table's "`/btw` side question" row:** tier 2's `side_question` is built
  as this ADR says. The tier 1 one-shot fork is not built unless Q8 is (b).
- **ADR 0165, step 5's `/btw`:** this ADR.
- **native-sessions-ux.md, proposal 17:** the float is centred, not at the top edge, and the
  answer is not streamed, as the wire sends it whole. The float shows the time waited instead. Section 1's point that ECC's pop-ups "leave no
  trace in the session" is met by the footer mark and the buffer kept per session.

## Consequences

- The author asks beside a running turn as in ECC and the terminal UI, without leaving the
  session window. A follow-up keeps its context through `history`.
- Each side question spends the person's plan on a model call. Its cost shows in the session's
  status line with the next turn's `result`, not on its own.
- The answer arrives whole: a long answer means a wait with only a clock to watch.
- One more control request whose shape oso follows by reading the CLI. An unknown subtype or
  a changed answer degrades to a noted failure on the exchange, not to a broken session.
- The text lives only in oso's memory. It is gone at restart unless improvement 7 is chosen.
- Once accepted: `ui.md` gets the section in PR 2, proposal 17 and section 5's `/btw` row in
  native-sessions-ux.md point here, and ADR 0165's status line names this ADR.

## Alternatives considered

- **A float at the top edge**, as proposal 17 had it, which keeps the composer in view. The
  author chose the centred place of `*usage*` and of ECC's posframe.
- **A dock slot above the composer** (ADR 0170). It takes no focus, but it needs a new slot in
  `oso-core` and takes rows from the transcript.
- **A buffer in a tiled window, ECC's default.** The author's ECC config uses the posframe, and
  proposal 17 chose a float.
- **The exchange as a row in the transcript.** ECC's notes weighed it. It would read as part of
  the conversation, which it is not, and would not survive a resumed session's redraw from the
  CLI's transcript, which holds none of it.
- **A forked process for every side question**, as ECC first designed. The control request
  shares the live conversation, including a turn in flight, with no process start. The fork
  stays only as improvement 8's fallback.
- **Streaming the answer**, as proposal 17 said. The wire has nothing to stream.
- **Sending `by: "app"` or `can_read`.** Neither changes the answer on `-p` today, and neither
  is documented.
