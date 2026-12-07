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
- `channel`: on Unix the messages over a `ControlStream` pair. The helper inherits its end as
  descriptor 3 and takes it with `ControlStream::inherited` before it enters the sandbox. A
  request brings exactly one descriptor (the mapping with `Hello`, the file with the others),
  and a reply none. On Windows (ADR 0251) they go over two pipes, the helper's standard input
  and output; oso duplicates the mapping's section or the file into the helper just before it
  sends, and the request's bytes are followed by the handle's value there, eight bytes. The
  helper takes it as the request's kind says, in the crate's one `unsafe` block.
- `client`: oso's side. A `Viewer` owns the `oso-view` thread, which starts the helper at the
  first request and answers each `Job` into its slot; on Windows `client/helper.rs` starts it
  with `spawn_sandboxed`, its job's memory limit at `Bounds::memory`. It kills the helper past
  `Bounds::time` or `Bounds::memory` (read each 50 ms through `Child::footprint`), checks
  every reply again, and copies pixels out before the next request. Exit 3 (no sandbox) is
  final, and three early deaths in a row mean a minute with no helper. Its tests use shell
  stand-ins at descriptor 3, so they run on Unix; the real helper's round trip is in
  `oso-view-helper`'s tests, on Windows too.
- One request is in flight at a time. The pixels go in the shared mapping
  (`oso_platform::shared_map`), never over the channel.
- Depends on `oso-platform` only. No `unsafe` here but the Windows channel's one block, which
  takes a handle oso duplicated into the helper for that request.
