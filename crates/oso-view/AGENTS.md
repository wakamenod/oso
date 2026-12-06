# oso-view

The view helper's protocol (ADR 0231): what oso asks `oso-view-helper`, the process that
decodes pictures out of oso, what the helper answers, the limits both check, and the channel
they speak over. Both sides use this crate. It holds no decoder: `oso` links none, and a guard
test keeps it so (step 3c).

- `limits`: the ADR's bounds on sizes, frames, memory, time and files. Change them only with
  the ADR.
- `message`: requests and replies, length-prefixed and little-endian, at most
  `MAX_MESSAGE` bytes after the length. Any bytes read as an error or a message, never a
  panic: the proptests in `message/tests.rs` check it, and `fuzz_the_protocol` is the long run
  (`cargo test -p oso-view -- --ignored`). A pixels reply that would not fit the mapping does
  not decode.
- `channel` (Unix): the messages over a `ControlStream` pair. The helper inherits its end as
  descriptor 3 and takes it with `ControlStream::inherited` before it enters the sandbox. A
  request brings exactly one descriptor (the mapping with `Hello`, the file with the others),
  and a reply none.
- One request is in flight at a time. The pixels go in the shared mapping
  (`oso_platform::shared_map`), never over the channel.
- Depends on `oso-platform` only. No `unsafe` here.
