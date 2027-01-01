# oso-device-helper

The device helper (ADR 0357, steps 2 and 3; ADR 0380, step 3): the program that gets a device's live picture and hands
it to oso over `oso-device`'s protocol, and gives a device the person's touches. macOS only; oso starts one for each simulator a window shows.

- `simulator`: a simulator's screen through CoreSimulator, a private framework of Apple's. All of
  the crate's `unsafe` is here, and no other file in oso loads or calls such a framework. A private
  call is made only after its object was asked for it and its type (`simulator/calls.rs`).
  `simulator/hands.rs` is what is said to its input service, over the calls of `simulator/xpc.rs`.
- `emulator`: an Android emulator's screen, to `show` with the person's touches or only to `watch`, and the short runs `list`, `up`, `still`, `off`, `turn`, `fold` and `paste` (`emulator/short.rs`). No `unsafe`, no
  framework and no feature, so it is built and tested on any Unix. `emulator/found.rs` says which
  emulators can be trusted, `emulator/curl.rs` alone starts processes, and
  `emulator/wire.rs` holds the bytes. Those are curl, three at a time at most, and before each `lsof`: only what it says
  of the emulator's own process (`found/reached.rs`) gives out the token. An emulator's token goes to curl through a pipe, and never into an
  argument, a variable, a log or a message.
- `emulator/hands.rs`: the finger, the buttons and the keys on their way there, through one curl that stays open. A finger that went down
  is lifted at each end of that, and first of all in each new one. It also says whether a press went on, for an agent's act.
- `serve`: its life, over a `Screen` that gives the pictures: the hello, the size, the memory,
  the places, the frames and the end. No `unsafe`, and no framework.
- `turn`: a turned device's picture, set right as it is copied.
- The feature `helper` makes the program and brings in what it calls Apple with. It is off by
  default, so a build of the whole workspace makes no helper and changes nothing in oso.
- The library is there for `tests/client.rs`, a test without the harness. Started by cargo
  it is oso, with the real client; started by that client it is the helper, with a made-up
  screen. No test loads a private framework or starts a simulator. The tests of
  `hands` speak XPC to a stand-in for the input service in their own process.
- `tests/emulator.rs` runs macOS's own curl and `lsof` against a stand-in for an emulator, on the loopback alone, and
  shows that curl ends with the helper. No
  test starts an emulator or needs an SDK.
- Depends on `oso-device` and `oso-platform` only.
