# oso-dap

The debug adapter client (ADR 0371): the messages, which start nothing, wait for nothing and hold no
thread, and over them a session's threads.

- `limits`: every bound on what an adapter sends that is not the framing's or the JSON's, which are
  `oso-lsp`'s. The part that enforces one reads it from here, and tests it at the bound and past it.
- `message`: tells an adapter's messages apart, and builds the refusal of a request. **oso refuses
  every request of an adapter** and claims none: `runInTerminal` and `startDebugging` would let it
  start programs. A step that needs one changes the ADR first.
- `ask`: what oso may ask, one variant each, and nothing else can be sent. There is no `evaluate`, no
  `setVariable` and no `writeMemory`: a new variant that can run code in the program or change it
  needs the ADR's step for it.
- `answer`: reads answers and events. A part that cannot be read is left out or said to be unknown,
  never guessed; an answer that is no list where a list is due is an error.
- `session`: a session's thread, its pipe threads and the end. `course` decides what is asked
  when and what each message means: it is told the time and has no thread, so a new rule is tested
  there, without a process. `running` does what it says.
- **What is ended is proven to be the adapter's:** `ending` finds it from the adapter down through the
  system's own list, by number and start time. A number in an adapter's message is never signalled.
- A program's output never ends a session: the reader waits, and the outbox drops the oldest. No wait
  is put on a start or a step, as a program can make both long.
- The session is tested against `fake-debug-adapter` in the tip crate's `debug_adapter` tests. No test
  starts a real debugger.
- Everything an adapter sends is untrusted. Failures are values, never panics. Text for a row goes
  through `limits::shown`, which cuts it and writes out what no eye sees. A program's output is the
  one text left as it came: whoever keeps it cleans it.
- Nothing here logs. `Debug` output of an answer holds the program's values: never log it either.
- **An adapter that connects to oso** is waited for in `session/calling.rs`, the one place here that may listen. Who it is is
  `oso-platform`'s to check, by the system's word on the connection; never take one that it did not pass.
- Uses `oso-core`, `oso-platform`'s `process` and `control`, and `oso-lsp`'s `framing` and `json` only. Only the tip crate is to use it. No
  `unsafe`. Anything `pub` is in the API snapshot (`just public-api`).
