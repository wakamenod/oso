# oso-device

The device helper's protocol (ADR 0357, step 2): what oso and `oso-device-helper`, the program
that gets a simulator's live picture, say to each other, the limits both check, the channel they
speak over, and oso's side of it. Both sides use this crate. It loads no framework of Apple's.

- `limits`: the ADR's bounds on a frame's size, the places in the memory and the times. Change
  them only with the ADR. A `Layout` is a frame's size within them: there is no other way to
  make one, so whoever has one need not check again.
- `message`: what each side says, length-prefixed and little-endian, at most `MAX_MESSAGE` bytes
  after the length. The helper speaks first. Any bytes read as an error or a message, never a
  panic: the proptests in `message/tests.rs` check it, and `fuzz_the_protocol` is the long run
  (`cargo test -p oso-device -- --ignored`). Raise `PROTOCOL_VERSION` with any change to them.
- `channel`: the messages over a `ControlStream` pair. The helper inherits its end as descriptor
  3 and takes it with `ControlStream::inherited`. Only the memory brings a descriptor. Unix only.
- `client`: oso's side. A `Live` is one device's picture by its UDID, shared by all who ask for
  it, and knows nothing of a buffer or a window. Its thread, `oso-device-live`, starts the
  helper, makes the memory for the size the helper told, copies each frame out and keeps the
  newest. When the last `Live` of a device goes, its helper is killed. Three early ends in a row
  are the last until `Live::again`. `client/serve.rs` is one helper's turn.
- What a helper says in words (`Words`) is outside text: it is short and has no control
  character, and the app cleans it as it does any other before it shows it.
- The tests' helper is a thread at the other end of the channel. No test loads a private
  framework or starts a simulator.
- Depends on `oso-platform` only. No `unsafe` here.
