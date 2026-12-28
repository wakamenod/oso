# oso-device-helper

The device helper (ADR 0357, steps 2 and 3): the program that gets a simulator's live picture and hands
it to oso over `oso-device`'s protocol, and gives the simulator the person's touches. macOS only; oso starts one for each device a window shows.

- `simulator`: a simulator's screen through CoreSimulator, a private framework of Apple's. All of
  the crate's `unsafe` is here, and no other file in oso loads or calls such a framework. A private
  call is made only after its object was asked for it and its type (`simulator/calls.rs`).
  `simulator/hands.rs` is what is said to its input service, over the calls of `simulator/xpc.rs`.
- `serve`: its life, over a `Screen` that gives the pictures: the hello, the size, the memory,
  the places, the frames and the end. No `unsafe`, and no framework.
- `turn`: a turned device's picture, set right as it is copied.
- The feature `helper` makes the program and brings in what it calls Apple with. It is off by
  default, so a build of the whole workspace makes no helper and changes nothing in oso.
- The library is there for `tests/client.rs`, a test without the harness. Started by cargo
  it is oso, with the real client; started by that client it is the helper, with a made-up
  screen. No test loads a private framework or starts a simulator. The tests of
  `hands` speak XPC to a stand-in for the input service in their own process.
- Depends on `oso-device` and `oso-platform` only.
