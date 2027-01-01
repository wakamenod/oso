# 0357. A device pane: the iOS Simulator in a window

- Status: Accepted (the author, 2026-12-25), steps 1 to 8 built; amended by 0380 (an Android emulator, 2026-12-30) and
  0382 (an agent asks for a device, 2026-12-31)
- Date: 2026-12-25

## Context

oso runs a Flutter app and reloads it ([ADR 0343](0343-dart-and-flutter.md)), but the app shows in another program's
window. The author wants the device beside the code, for the person and for an agent they let in.

What was tried on 2026-12-25, on macOS 26.7.5 with Xcode 27.3 and an iOS 26.5 simulator made for it:

- **Apple's public tools boot a device with no window** and give a still picture in about half a second (JPEG 0.49 s,
  PNG 0.62 s, medians). `simctl` writes a still only to a file. It keeps the mode of a file that is there already, and
  replaces a link instead of writing through it. Neither `simctl` nor `devicectl` can tap, swipe or type.
- **A plain still has square corners.** With `--mask=black`, `simctl` paints black what is outside the round corners of
  the real screen. That was tried on an iPhone 17, as JPEG and as PNG, and took no longer.
- **A small program of our own got live frames and sent touch and keys,** through private frameworks of Xcode's. It
  needed no Apple window, no Accessibility permission and no entitlement, with the hardened runtime on and an ad hoc
  signature. It got 92 full frames a second at 9% of a core, on a busy Mac. A drag changed the picture after 40 ms.
- **Both ways it can send input worked with Device Hub open** and showing the same device: a tap, a drag and keys, one
  run each. Device Hub is Xcode's own window for simulators. An older Xcode was reported to lose one of the two ways
  then.
- **The device was off after Device Hub was quit.** Whether the person chose that is not known.
- **Scaling a frame on the CPU cost four times the CPU of copying it whole.**

Apple documents none of what that program uses, and it can change with any Xcode.

## Decision

### The whole

The author decided on 2026-12-25, through the orchestrator:

- **iOS goes through a helper of oso's own, after a first step with public tools only.**
- **All eight steps are built, agents included,** in the order below.
- **An agent uses only a device the person lends it, for that session. A loan is never kept.**
- **Android comes after iOS.** Nothing is downloaded for it now, and it gets an ADR of its own.

| Step | What | Needs before it is built |
|---|---|---|
| 1 | List, boot and shut down; a still picture in a window | this ADR |
| 2 | `oso-device-helper`; the live picture | its section here: the crate, the protocol, `unsafe`, signing |
| 3 | Touch by mouse and wheel, home, lock, rotate | step 2 |
| 4 | Keys to the device, and paste | step 3 |
| 6 | One choice of device for the pane and `flutter run` | an amendment of ADR 0343 |
| 5 | The device's elements, and hint letters on them | step 3 |
| 7 | Agents: lending a device and looking at it | its section here: the trust model and the agent channel |
| 8 | Agents: acting on a lent device | step 7 |

These hold for every step:

- **oso itself loads no private framework.** Only the helper does, from step 2. If the helper cannot work with an Xcode,
  oso says what is missing, and step 1's stills still work.
- **No port, no download and no Accessibility permission.** oso and the helper talk over pipes and shared memory.
- **Opening a file or a project boots nothing.** A boot is always the person's command.
- **oso never erases, creates or deletes a device of the person's,** and changes no runtime. For previews it makes one
  simulator of its own, in a device set of its own, which this pane never shows
  ([ADR 0360](0360-previews-beside-the-code.md)).
- **What a device shows is outside text and may be private.** It goes to no log, and to disk only as "The picture's
  file" says or where the person saves it.
- **The commands are there on macOS only.**

### Step 1: a still picture

**What the person sees.** `M-x device-open` completes over the simulators: the name, then the system and whether it is
on. One that is off is booted. The device opens in the other window, as a buffer named `*device: iPhone 17*`, and the
selection stays in the code (the author chose the other window, 2026-12-25).

```
( device  iPhone 17 · iOS 26.5 ) ───────────────────────── still 14:26:05
```

- **The other window** is the one after the selected one, docked windows and the browser area's apart, as for oso's
  other commands that show something beside. **With one window** the frame is split: to the right where the window has
  80 columns or more, as for a judge's problem, since a phone is tall; else below. With no room for either, oso says so
  and boots nothing. A device that a window shows already stays there.
- **An ordinary window.** The browser area takes web pages only ([ADR
  0234](0234-a-browser-area-at-the-frames-right.md)), so a device is never placed there.
- **An ordinary header** ([ADR 0328](0328-a-web-pages-window-has-a-header-row.md) gives a page's). The pill has oso's
  words and the device's name; the state at the right is `booting`, `still` with the picture's time, `off`, `failed` or
  `gone`.
- **oso draws the picture itself,** fitted to the window and centred. So floats, messages and prompts go over it as over
  text, and nothing of a page's overlay ([ADR 0313](0313-a-page-pane-that-shows-its-state.md), [ADR
  0323](0323-a-selected-pages-tells-and-asks-on-its-overlay.md)) is needed.
- **A thin black frame around the picture,** the same for every device (the author, 2026-12-25): an even black band of
  3.5% of the screen's short side, with a thin grey line around it, so that it shows on a dark theme. It has no buttons,
  and an older phone gets no home button. oso draws it with its own rounded boxes; no picture or file of Apple's is
  used. It costs the picture of an iPhone 17 about 4% of its size, and about 8% in a narrow window.
- **The corners rest on `simctl`'s mask.** The still shown is taken with `--mask=black`, so its corners run into the
  frame. An older phone has no mask, so its corners stay square. oso cuts only the
  masked corners that would reach past the frame's. The frame's outer corners follow the picture's proportions and are
  near the real ones, not equal to them.
- **While the device boots and when it is off,** the frame stays, with an empty dark screen and the words inside it (the
  author, 2026-12-25). The same goes for `failed`; `gone` has text alone, as there is no device. Where the words do not
  fit, there is text alone. Before the first picture the frame has a usual iPhone's or iPad's shape, so an older phone's
  changes once.
- **With no picture,** the buffer's text says why, and which key tries again. The words in the frame are that text.

**Commands,** all `Person`:

| Command | Key in the buffer | What it does |
|---|---|---|
| `device-open` | – | Choose a simulator, boot it if it is off, show it |
| `device-refresh` | `g` | Take a new still now |
| `device-save-picture` | `s` | Ask for a file name and save a PNG: the plain picture, with no mask and no frame |
| `device-shutdown` | `k` | Shut the shown device down, after a question |
| `quit-window` | `q` | Close the window only: the buffer and the device stay as they are (the author, 2026-12-25) |

`h`, `l`, `o`, `f`, `i` and `RET` are kept free for steps 3 to 5.

**When a still is taken** (the author, 2026-12-25): 2 s after the last one came, while a window shows the device and oso
has the focus. Also at opening, on `g`, and after a hot reload or restart that oso ran. One at a time; a hidden device
takes none.
*Amended (the author, 2026-12-29, step 7):* an agent the device is lent to may look at it while no window shows it. That
takes one picture through the helper, for that look, and no still.

**Turning off what oso turned on** (the author, 2026-12-25). Killing the buffer of a device that oso booted asks
`Shut down iPhone 17? (y or n)`. oso's quit asks once for all it booted. `n` leaves them on. A device that was already
on is left on, without a question. One left on when its buffer was killed is in quit's question again. Quit's `n` exits,
so `commands/session.rs` joins the callers of `ask_with_no` ([ADR 0191](0191-local-tools-and-services.md), E5). A restart carries the
buffer and whether oso booted its device, and asks nothing.

**`C-g` while a device boots** ends only oso's waiting. The system's simulator service does the boot, and it goes on.
oso does not shut a half-booted device down by itself. The buffer says `iPhone 17 is still turning on. g looks again.`,
the device still counts as one oso booted, and `k` or killing the buffer offers to shut it down. The 180 s limit does
the same.

**A device that changes under oso.** When a still fails, oso reads the list once and says what it finds:

| The list says | The header | The buffer's text | Then |
|---|---|---|---|
| Turned off elsewhere, as when Device Hub is quit | `off` | `iPhone 17 is off. M-x device-open turns it on.` | No more stills; no question at a kill or quit |
| Removed | `gone` | `iPhone 17 is no longer there. M-x device-open chooses another.` | The same; the buffer stays until it is killed |
| Still on | `failed` | Why, from `simctl`, cleaned and cut | `g` tries again; no more stills by themselves |

The last picture goes in all three, so that an old one is never taken for the device as it is.

**How it runs**

- **The program is `/usr/bin/xcrun`,** by that path, with `simctl` and arguments as a list, through
  `oso-platform::process`. It gets the base variables and `DEVELOPER_DIR`, and no working directory in a project.
- **The five calls:** `list -j devices available`, `boot`, `bootstatus`, `io … screenshot` and `shutdown`. All but the
  list name the device by its UDID, which must read as a UUID. The word `booted` is never used, as it can mean another
  device.
- **Limits:** 10 s for a list, a still and a shutdown; 180 s of waiting for a boot, which took 36 s the first time and
  6 s the second. At most 4 MiB of a list is read. Past a limit, oso ends its own child and says so.
- **Off the UI thread:** one thread for the devices, which tells the UI thread what came, as the Flutter devices' does.
- **A name from the list is cleaned** as any outside text before it is shown.

**The picture's file**

- **Each oso process has a directory of its own,** `device-stills/<pid>-<start time>` in the state directory, mode 0700,
  made new and never through a link.
- **oso makes the file first,** empty, new, mode 0600 and never through a link; `simctl` replaces it and the mode stays.
  Before reading, oso opens it without following a link and checks that it is a plain file, the person's own and 0600.
- **The file's name is removed as soon as oso has opened it.** oso keeps the open file while its picture shows, to fit
  it again when the window changes size; the system frees it once it is closed, also after a crash. If oso crashes before
  it opened the file, **that still stays on disk until oso's next start.**
- **At its start, oso empties only what a dead process left:** a directory whose process ID and start time no running
  process has. So two oso processes never empty each other's. One it cannot tell is left.
- A shown still is a JPEG, taken with the mask; a saved one is a new PNG, taken then without it.
- **The view helper decodes it** ([ADR 0231](0231-images-and-pdfs.md)), as any picture oso did not make. At most 32 MiB
  is read.

**Agents** learn that the buffer exists and nothing of what it shows. Its text is withheld, and its window is painted
over in oso's own pictures ([ADR 0259](0259-a-picture-of-osos-window-for-agents.md)). From step 7 on, one the device is
lent to can look at it. An agent with a shell can still
run `simctl` itself: oso's rules are about oso's tools.

**Where the code goes**

- `oso-core`: `Mode::Device`, and `editor/devices.rs` with `DeviceRequest`, which the commands ask the host with.
- `oso`: `commands/device.rs`, and `app/device/` for the list, the calls, the stills and the buffer.
- No new crate, dependency or `unsafe`.

**Tests.** A fake `simctl` answers with recorded lists, a slow boot, a failure, too much output and a bad picture. Tests
hold that every call names a UDID, that no still is taken while hidden, that the file is gone afterwards, that a link in
its place is not followed, that a running process's directory is left, and that agents get no text. No test starts a
real simulator. It is tried once by hand, with the author's leave.

### Step 2: a live picture

**What the person sees.** The device's window moves as the device does, and the header's right says `live`. The rest
of step 1 stays: the frame, the keys, the questions, and `s`, which still saves a picture `simctl` takes.

- **Frames come while a window shows the device, also without oso's focus** (the author, 2026-12-25), as a person may
  watch it while they work elsewhere. A hidden device sends none.
- **If the live picture cannot start, or stops,** step 1's stills go on by their own rules, the focus among them. The
  header says `still` with the time again, and the echo area says once why, such as `No live picture: this Xcode has
  no …`. `g` tries the live picture again.

**The helper**

- **`oso-device-helper` is a program of its own,** macOS only, beside oso in the bundle, one for each device a window
  shows. It alone loads the private frameworks. oso starts it through `oso-platform::process`, by its path beside oso,
  with the device's UDID and the Xcode's path as arguments, the base variables and no shell.
- **The Xcode is the one `DEVELOPER_DIR` names, else the one `xcode-select` does** (the author, 2026-12-25), so that
  the helper and `simctl` speak of the same devices. oso reads the link `xcode-select` keeps, as it does for
  sourcekit-lsp ([ADR 0346](0346-swift.md)), and runs nothing for it.
- **It loads CoreSimulator alone, which the system has in one place that only root can write,** when it runs and not
  by linking. It loads nothing from an Xcode, whose path only says whose devices are meant (the author, 2026-12-26). It
  first asks each object for every call it needs and its type, and names the first one missing. It takes the display
  whose size is the device's.
- **It is signed with the hardened runtime and no entitlement.** So the system lets it load only libraries signed by
  Apple or by oso's own team. A trial signed ad hoc loaded both frameworks so, and refused a library of another's.
- **One dist holds no helper** (the author, 2026-12-31), as the dists before it refuse one that does
  ([ADR 0212](0212-a-dist-updates-itself.md), "Fixed 2026-12-31"). There a device shows still pictures.
- **It has no sandbox as tight as the view helper's,** as it must reach CoreSimulator's service. This is the step's
  main risk. What it is given is small: the UDID, the Xcode's path, the shared memory and its channel.
- **It ends when its channel closes,** so it does not outlive oso.

**The frames**

- **The sizes are agreed first.** The helper says a frame's width, height and bytes a row. oso refuses a side over
  4,096 pixels, a row shorter than its pixels and a frame over 64 MiB, before it makes any memory.
- **oso makes the memory** with `shared_map` ([ADR 0231](0231-images-and-pdfs.md)), which has no name and whose size
  cannot change, with room for three frames: 38 MB for an iPhone 17, whose frame is 12.8 MB. A device that turns has
  another size, so the sizes are agreed again, with new memory. The simulator's own picture stays upright then, with the
  app on its side in it, so the helper turns the picture as it copies.
- **The helper copies each frame at full size** into a place oso gave back, and says which. oso copies it out on the
  devices' side, not on the UI thread, into a buffer of the GPU's, gives the place back and keeps only the newest. An
  honest helper so never tears a frame, and a hostile one only gives wrong pixels. Every length is checked at each copy.
  The GPU scales the frame.
- **oso draws the newest frame at every second refresh** (the author, 2026-12-25), as it draws a float's motion ([ADR
  0258](0258-frames-paced-by-the-display.md), "A motion's frames"): 60 a second at 120 Hz, 50 at 100 Hz and 30 at 60
  Hz. A key's, a terminal's or a worker's frame is drawn when it is now, and takes the newest device frame with it.
  The outline of this step said "at the next refresh"; ADR 0258 measured that a float's frame at every refresh took
  keys from 2.4 to 11.0 ms.
- **oso rounds the corners,** as it does a still's: on an iPhone 17 the frames came square, with the wallpaper to the
  very corner. A device whose square corners stay within the frame keeps them.

**A still screen and a device that is off.** A still home screen sent no frame in 6 s, so no frame says nothing. The
helper watches the device's own state and its surface: at a shutdown the surface went within a second, and the state
said "off" about 3 s later. The header then says `off` or `gone`, as in step 1.

**Limits.** 5 s to the first frame, which took 0.11 to 1.6 s in the trials. Three early ends in a row mean stills
until `g`.

**What a key may lose** (the author, 2026-12-25): beside a device that moves, **at most 1 ms at p99, and never past 8
ms.**

- It is measured before the step is accepted: on one Mac, in one sitting, typing beside a device whose list is
  dragged, against the same window with the device still. The median of 5 runs may be 1 ms higher, and no run may pass
  8 ms.
- Today's costs, from ADR 0258: 2.4 ms on a MacBook at 100 Hz, typing into `M-x`, and 4.6 ms on a Mac mini at 60 Hz.
- **Measured on 2026-12-25,** at 100 Hz, beside a made-up device that moves, five runs of 400 keys each. Here the UI
  thread copied each frame for the GPU:

  | Frame | p99, device still | p99, device moving | More | Longest key |
  |---|---|---|---|---|
  | Full size, 12.8 MB | 1.96 ms | 6.35 ms | 4.39 ms | 8.40 ms |
  | Half as wide and high, 3.2 MB | 1.98 ms | 3.00 ms | 1.02 ms | 4.16 ms |

- **So the copy leaves the UI thread** (the author, 2026-12-25), in place of halving the frames first, as this step said
  before. The devices' side writes a frame into a buffer of the GPU's that is mapped into oso's memory, and the UI
  thread only tells the GPU to copy it into the texture. The frames stay at full size, and it needs no `unsafe`.
- **Three buffers a device:** one drawn, one waiting and one being written. A waiting frame that a newer one replaces
  gives its buffer back at once. With none free the UI thread waits for nothing: the devices' side writes its newest
  frame when one is. A row in them is a multiple of 256 bytes long, so that an iPhone 17 takes 40 MB.
- **Measured so on 2026-12-26,** at full size, again at 100 Hz, five runs of 400 keys each. This is the figure for the
  limit, and it is kept:

  | Device | p99, median | p99, the worst run | Longest key |
  |---|---|---|---|
  | Still | 3.45 ms | 3.56 ms | 4.18 ms |
  | Moving, 50 frames a second | 3.40 ms | 3.55 ms | 4.24 ms |

- **The still case was slower that day** than on 2026-12-25: 3.45 ms and not 1.96. A second sitting on 2026-12-27
  looked for the reason. At most two runs a case count. Seven more were left out, as a build ran beside them, and main
  without this part gave no number: it was built without an answer that the benchmark needs. In the runs that count,
  the same program as on 2026-12-26 had a p99 of 1.94 and 1.79 ms beside a still device, 1.90 and 2.03 ms beside a moving
  one, and 1.77 and 1.83 ms beside none. A program from before this part had 1.86 and 1.84 ms beside a still device. So
  the slowness was probably the Mac's state on 2026-12-26 and not oso's code. That is an inference: the cause is not
  known.
- Frames half as wide and high were not needed. A surface shared with the GPU, with no copy, would need more `unsafe`
  and a Mach port between processes.

**Where the code goes**

- `oso-device`, a new library crate: the protocol, its limits and oso's side of it, as `oso-view` is for pictures. It
  depends on `oso-platform` only.
- `oso-device-helper`, a new crate that depends on `oso-device` and `oso-platform`. Its one module that calls
  Objective-C has the step's `unsafe`, each block with its `// SAFETY:` comment.
- `oso-render`: a texture that is written again in place, in BGRA and with padded rows, as the frames come.
- `oso`: `app/device/live.rs`, the thread that starts and stops the helpers and writes the frames, and
  `app/device/frames.rs`, which says on the UI thread which devices are live and shows what comes.
- One new third-party crate, `objc2-io-surface`, for the surface a frame is in. The helper also uses `block2` and
  `dispatch2`, which oso was built with already (the author, 2026-12-26). The guard that keeps the system's crates to
  `oso-platform` ([ADR 0038](0038-architecture-guardrails.md)) names the helper's six as the one exception.

**Tests.** A fake helper sends good frames, sizes that lie, no frame and half a message, and ends early. Tests hold
that a hidden device gets no frame, that a refused size makes no memory, that stills come back, and that the helper
ends with its channel. No test loads a private framework or starts a real simulator.

**Not tried yet,** and tried only with the author's leave: two devices at once.

#### Step 2, as built

What the step left open, decided by the author on 2026-12-26, from pictures:

- **What shows is the newest thing that came,** a frame or a still, and the header says which. Stills go on until the
  first frame, so a helper that is slow or fails leaves no empty screen. While the picture is live none are taken, and
  `g` does nothing.
- **Hidden means that no window shows the device, or that oso's own window is covered or minimised.** The helper then
  ends at once and its memory goes. The last frame stays, 13 MB for an iPhone 17: when the device shows again it is
  there at once, with `still` and the time it was hidden, until the first new one.
- **Each end has its own words,** after `No live picture: ` in the echo area:

  | The end | The words |
  |---|---|
  | A part is missing | `this Xcode has no …` |
  | The helper is of another build | `oso was updated, and needs a restart for it` |
  | It did not start | `its helper did not start: …` |
  | No Xcode is chosen | `no Xcode is chosen (xcode-select)` |
  | The GPU has no room | `the graphics card has no room for its frames` |
  | Three early ends | what it said last, or `no frame came in 5 s`, `its helper ended by itself`, `its helper said what oso does not understand`, `there is no memory for its frames` |

  A device that is off or gone needs none, as the header and the buffer say it. The words come once: hiding and showing
  the device does not try again. `g`, `M-x device-open` and a boot do.
- **With no helper beside oso there are no words,** only stills as in step 1, and a line in the log.
- **Beside the selected text a device says `still`,** without its time, and nothing while it is live. A window not
  selected said nothing of it before, so a picture that had stopped looked as one that moves ([ADR
  0314](0314-what-the-pane-header-shows-beyond-0300.md), "A device's still, as amended").
- **Two copies of a frame are made, none on the UI thread:** out of the shared memory, and into the GPU's buffer.
  Writing straight into the GPU's buffer would save one, and was left out for a simpler `oso-device`.

### Step 3: touch, home and lock

The author chose, on 2026-12-28, through the orchestrator:

- The first click on a device taps it.
- The header says `live · no touch` where the device takes none.
- A faint circle shows under the finger while the button is held on the picture.
- `o` goes between upright and one side, by Apple's `devicectl`.
- Touches reach the device by private calls, in the helper alone.

**What the person does**

| On the screen of a live device | The device gets |
|---|---|
| A left click | A tap |
| A left drag | A finger that goes with the pointer. Past the screen's edge it goes along the edge |
| The wheel, or two fingers on the trackpad | A finger that goes down under the pointer, drags, rests and comes up 0.1 s after the last turn |
| `h`, `device-home` | Its home button |
| `l`, `device-lock` | Its lock button |
| `o`, `device-rotate` | A quarter turn on its side, or upright again |

- **The first click in a window that is not selected touches too,** and selects the window.
- **A click on the frame or beside it** only selects the window, as the other two buttons do everywhere.
- **Only a live picture is touched.** A still is of another moment.
- **The wheel's finger** goes down only once the wheel turned by 3.6% of the screen's short side, since iOS takes a
  finger that hardly moves for a tap. It keeps 8% away from the screen's edges, where a drag goes home or opens a panel.
  At an edge it rests and comes up, and the next one goes on under the pointer with what the wheel turned meanwhile.
- **It waits 16 ms after it went down, and then goes two steps of just that 3.6%, 16 ms apart** (the author,
  2026-12-30). iOS drops the first move that it sees, however long it is, and at times the second. A move sent
  together with the finger's down is not seen by itself: it becomes one with the next. So each turn, a small one too,
  begins to move the page 16 to 32 ms later than it could. Close to an edge the finger begins as far back as the first
  step needs.
- **The rest of its way follows in steps of at most about 60 points,** one every 16 ms (the author, 2026-12-30): 13.6%
  of a phone's short side, 5.8% of a tablet's. So the longest way takes some 0.25 s. More turns lengthen what is left,
  and a turn the other way ends it. A finger lifted meanwhile comes up where it is, and the rest is dropped. One
  lifted before its first step makes that step first, or it would tap what is under it.
- **A finger that dragged and rests moves to and fro by a hair,** about 2 points every 16 ms, for 0.1 s. iOS keeps the
  speed of a finger that says nothing more, and throws the page when it comes up. One let go in motion still throws.
- **The circle under the finger** is 0.16 of a phone's short side, and half that on a tablet: a grey that the screen
  shows through, with a light ring. It shows only while the button holds a finger that is down, and not for the wheel's.
  In a second window of the same device there is none.
- **Where the device takes no touch,** the header says `live · no touch`, and a click says why in the echo area. oso
  restarts nothing in the device.

**A finger that went down always comes up,** where it was last: when the button does, when oso loses the focus or holds
input, as for a prompt, when another window is selected, when the device turns, is hidden or its buffer killed, and when
oso exits or restarts. If oso goes without a word, the helper lifts it in the 3 s it has left at most (the author,
2026-12-29), and the moves that still wait only say where. **A finger's down and a button that the device did not get by
then are left out,** so that nothing begins in it once oso is gone or the device is hidden: a tap or a press of the last
few milliseconds before that may be lost. When oso was killed outright under a held finger, the finger came up at once.
If the helper itself dies, or its call for the finger hangs for that long, what the device makes of the finger is **not
known**; the next helper gets nothing of it.

**How it goes to the device**

- **The protocol is version 2.** oso may send a touch (down, moves or up, and a point) and a press (home or lock), and
  the helper says whether the device takes them. A point is two numbers of 16 bits, a part of the picture's width and
  height as oso was given it. The helper turns it back for a device that is turned.
- **oso sends nothing before the helper said that the device takes it,** and keeps nothing for later.
- **The UI thread only queues.** The frames' thread sends. Of moves that wait together only the last goes; a finger's
  down and up, and a press, are never left out.
- **A helper whose device takes touches gets 3 s to end by itself** when its device is hidden, so that it can lift the
  finger also on a busy Mac (the author, 2026-12-29; it was 0.5 s). It ends as soon as it is done. Any other is killed
  at once, as before.
- **Agents have no way to any of it.** The commands are `Person`, and the agent channel has no key and no mouse.
- **The helper finds the simulator's input service through CoreSimulator** and speaks to it over XPC. Three functions do
  what no documented way does: one makes an endpoint of a port in a simulator, one a connection of that, and one lets the
  service hear this Mac. The first and the last are in no header. They are looked up by name in the system's library.
  One that is not there means no touch, and nothing else ends by it.
- **Whether it takes touches is asked first.** A connection takes messages also with no service behind it, so the helper
  sends one that must be answered and presses nothing. The service has 4 s, as it may have to start. It is asked five
  times at most, 4 s apart, since it can fail while a device still boots. If it goes later, the device takes no touch until
  it answers again.
- **At its end the helper waits at most 0.2 s** until the service answers once more, if a touch was sent in the last
  second: so a finger that came up only then gets there.

**Turning a device** starts `xcrun devicectl device orientation set` on the devices' thread, for `o` only. It is public, and
the private way would be more code that can break. `o` goes by how oso turned the device last, and else by its picture. An
app that does not turn stays upright in the picture, and the next `o` still turns the device back. The other side, and
upside down, cannot be reached from oso.

**The first trial of 2026-12-28,** with a new iPhone 17 and a new iPad of iOS 26.5, under a load of 22 to 170 from other
work:

- **Taps and drags came to the very point** on both, upright, on their side, and on a home screen that stays upright.
- **`h` and `l` work with nothing between down and up,** tried on the iPhone alone. An iPhone with an always-on display
  only dims at `l`.
- **`o` turned both** within about a second.
- **The wheel threw the page:** a finger's way of 29 points became 168. Resting for up to 0.5 s without a word did not
  help; 50 ms of moves by a hair did.
- **After 3 minutes with nothing** the next tap still worked, with the same helper.
- **At the first boot** the first helper gave no picture in 5 s, and the next one did. Whether its start was slow or it
  looked for the device's displays too early is not known.
- **`devicectl` left no new program of Apple's device software on the Mac** within ten minutes. Its `CoreDeviceService`
  ran before, so whether `devicectl` starts that is not known.

**The second trial of that day,** with a new iPhone 17 of iOS 26.5 alone, under a load of 44 to 69, after a resting
finger moved by a hair:

- **The throw was gone.** In 6 slow turns of the wheel, of 34 to 284 points, the page came 12 to 19 points short of the
  finger and stopped with it. So it did in 8 drags held for 0.03 to 3 s. Both drags let go in motion still threw.
- **A fast wheel fell short:** the finger went about 690 points and the page 365 to 404, or 730 and 151 when faster
  still. The first step above is the answer to that.
- **What the first step rests on** are 31 more drags by mouse, of 179 points each. In one jump the page moved 1 or 2
  points, twice of twice. After a first step of 14 points, with the rest 16 ms later, it moved nearly the whole way, 9
  times of 9; with the rest at once, 2 times of 4; after one of 11 points, not at all, twice of twice.
- **On 2026-12-30** a new iPhone 17 of iOS 26.5 got the wheel in that form, by the dev socket: half of the screen, 437
  points, in one turn moved the page by 0 to 2 points, 6 times of 6, and in 22 turns by 401, twice of twice.
- **Steps of at most 60 points alone** were tried on another one that day, with the first step still sent together
  with the finger's down. Half of the screen in one turn then lost 123 points, 4 times of 6, and 68 the other two. The
  page saw no first step of 14 points but one move of 69, and lost that, or that and the next. Drags by mouse whose
  first step came some 20 ms after the down lost 12 to 16, 8 times of 8, in steps of 18 to 60 points.
- **The pause and the two short steps above** are the answer to that. A trial of 2026-12-30 on a real simulator, a
  phone: in each of 24 scrolls the page's first move was one short step of 14 points, and it lost 14 or 15 points
  11 times and 28 or 29 the other 13. That is one or both short steps. Half of the screen in one turn moved it 410 to
  425 of 440 points, and the farthest way 666 to 678 of 694. No tablet and no real wheel was tried.
- **One of the 31 drags threw the page** by about 2,200 points, though the finger had rested for 0.2 s. The cause is not
  known, and 7 repeats did not show it.

### Step 4: keys and paste

The author chose on 2026-12-28 what the person sees, the keys oso keeps, `M-v`, that another window takes the keys back,
that a secret kill is pasted too, and secure input.

**Who has the keys**

- **oso has them until `i` or `RET`** in the buffer of a live device that takes touches. Then the device has them.
- **`C-g` takes them back.** So does selecting another window or showing another buffer in this one, and a
  device that is hidden, goes off, stops being live, takes no touch any more or gets another helper. A `C-g` that closes
  a prompt or a menu of oso's does only that.
- **What only interrupts gives them back to the device afterwards:** a prompt, a menu, a key sequence, a composition, or
  oso losing the focus. If they went to oso instead, the next letters of a password would run `h`, `k` or `l`.
- **`M-x` does not take them back.** Its prompt reads the keys while it is open. The command it runs then acts, and the
  device has the keys again, unless the command did one of the things above. The same holds after `C-x`, `C-h` and
  `C-c`.
- **A tap hands nothing over.** oso cannot see whether it hit a text field.
- **No restart, reload or new start carries it.** oso has the keys then.
- **Where the device takes none,** `i` and `RET` say why, as a click does, and oso keeps the keys.

**What the person sees.** The header ends in one of `live · keys: oso`, `live · keys: device` and
`live · no touch`. While the device has the keys, the name in the header and a wide ring around the device are orange,
and the echo area says `Keys go to iPhone 17. C-g takes them back`. While something of oso's reads the keys, the header
says `keys: oso` and the ring is gone. So the ring means one thing: what is typed now goes to the device. **oso does not
know that a field is for a password,** and says nothing about it.

**Which keys oso keeps:** those it keeps in a web page, so that there is one list to learn. `C-q` sends
the next key to the device whatever it is, and is the way to each of them.

| oso keeps | The device gets it only after `C-q` |
|---|---|
| `C-x`, `C-c`, `C-g`, `C-q` | Control with that letter. iOS does nothing with it that is known; an app may |
| `C-u`, `C-h` | Control-U and Control-H, which delete in some fields |
| `M-x` | Command-X, cut |
| `M-v` | Command-V, the device's own paste: what was copied in the device |
| `M-=`, `M-+`, `M--`, `M-0` | The zoom of an app such as Safari |
| `` C-` ``, `C-~`, `` C-M-` ``, `C-S-h`, `C-S-l` | The same keys |
| Every key with Super, which is Option on a Mac, and with it Hyper | Option with an arrow, which moves by words, and Option's special characters |

Everything else goes: letters, `RET`, `TAB`, `DEL`, `ESC`, arrows, function keys, `C-SPC`, and Command with other keys,
such as `M-c`, `M-a` and `M-z`.

**What goes to the device**

- **A key is always a whole press:** its modifiers and the key go down and come up in one message to the helper, which
  sends them without a pause. So no key is ever held on the device, and none has to be lifted when oso loses the focus,
  asks something, restarts or is killed. What this gives up: a key held down in a game.
- **A key the person holds** is pressed again at each repeat of the system's. The repeats go only where the first press
  went: a held `i`, `RET` or `C-g` types nothing on the other side.
- **Codes are those of a US keyboard.** oso sends the key that gives the character there. If the device is set to
  another hardware keyboard, some signs come out differently. A character with no such key, such as `あ` or `é`, is not
  sent, and the echo area says that a paste can bring it, without naming it.
- **The Mac's input method is off** while the device has the keys. Japanese is composed by the device's own keyboard, or
  pasted.
- **oso keeps nothing for later.** At most 64 keys wait for the helper; past that, the newest is dropped, and the echo
  area says so. Keys that the helper did not begin when the device is hidden, the keys go back to oso or oso ends are
  dropped.
- **The protocol becomes version 3,** with three messages more. oso sends a key: its code and its modifiers, a byte
  each, checked against the keys oso knows. The helper says when it is done with one, and nothing of which, so that oso
  can count those that wait. And oso says that the keys went back to it: the helper then drops those it has not begun.

**Where a typed key could be seen.** oso cannot tell a password from other text, so **the device's buffer counts as one
that may hold secrets while the device has the keys,** as a terminal does while its program reads a password (ADR 0120,
Q17). It counts so for all that time, whether or not a password is typed. That turns on [ADR
0073](0073-secure-input-in-secret-buffers.md)'s secure input too: no other program of the Mac can listen to the keys,
and other apps' global shortcuts, a dictation's among them, do nothing meanwhile.

*Amended (the author, 2026-12-29):* there is one exception. **An agent the person lent the device to may look at it also
while the device has the keys** (step 7), and can then see what is typed as the device shows it, a password's last
character for a moment included.

| Place | What keeps a key out of it | Test |
|---|---|---|
| oso's log, `*Messages*`, the echo area | Nothing says a key, its code, how many came or when; the log is held as around any secret | Type a known word with every log level on, and look for it and for a line a key |
| A keyboard macro | A key for the device is never recorded. While one is recorded or replayed, `i`, `RET` and `M-v` are refused and say so; starting one takes the keys back first | Record around a hand-over and replay it: the device gets nothing |
| The key list, `C-h k` | A key that goes on is never part of a sequence of oso's. `C-h k` says "goes to the device" and sends nothing | The list stays closed; the device gets nothing |
| Recent keys, `view-lossage` | One line `<hidden>` for a run of them, with no number. A letter typed in the buffer while oso has the keys is hidden too, as it may be a password typed too early | Type in both states and read `*Lossage*` |
| The dev socket | `get-state` says only who has the keys. Timings leave these keys out, and a screenshot is refused, as iOS shows a password's last letter for a moment. A release has no such socket | Ask for each while the device has the keys |
| The agent channel | It has no state for a device's buffer, and does not say who has the keys. Its picture of oso paints the window over. The one exception is `device_look`, for the agent the device is lent to: it shows the device's screen (step 7) | Ask for state, text and picture, with and without a loan |
| The helper | Its error output goes nowhere, it writes no file, and the message's type prints no code | Print the message for debugging; the helper's test gets a key and writes nothing |
| A crash | The emergency save copies no device buffer. A panic names no key. macOS's own crash report holds the stacks and registers of oso or of the helper, which in rare cases could hold one key's code | The emergency save's test; the rest is a limit |
| A restart | The state handed over has neither the keys that wait nor who had them | Restart with the device having the keys |

**Paste**

- **`M-v` pastes, whoever has the keys,** and changes nothing about that. On a Mac it is Command-V.
- **It pastes what `C-y` would:** the newest kill, or the Mac's clipboard if another app wrote it later. oso reads the
  clipboard only then, and only its text. macOS gives a text only whole; oso keeps one of at most 1 MiB, and lets a
  longer one go at once and refuses the paste, saying why. Nothing to paste says so.
- **How:** `xcrun simctl pbcopy UDID` gets the text on its standard input, never as an argument, with a UTF-8 locale, on
  the devices' thread, for at most 10 s. When it has ended well, the helper presses Command-V. Keys typed meanwhile wait
  behind it. If it fails, or the device is hidden, goes off or its window is left first, nothing is pressed and the keys
  that waited are dropped.
- **The text stays on the device's pasteboard afterwards,** until something else is copied there. It takes the place of
  what was there, and any app on the device can ask iOS for it. oso does not clear it: it cannot know when the app has
  read it, and it never reads the device's pasteboard. After `pbcopy` ended, a text whose Command-V was not sent stays
  there too.
- **A secret kill is pasted as any other** (the author, 2026-12-28). That is one from a buffer that may hold secrets,
  such as one oso withholds from agents, or one that a password manager marked concealed on the Mac's clipboard. The
  person's `M-v` is enough, and oso asks nothing. The secret then stays on the device's pasteboard like any text,
  without a mark, and an app on the device can try to read it.
- **iOS asks before it pastes.** In the trial of 2026-12-28 Safari got Command-V, and iOS then asked whether it may
  paste from "CoreSimulatorBridge", with Don't Allow and Allow Paste. The person answers on the device, with a click.
  oso sees neither the question nor the answer, and never answers it.
- **The echo area says only what oso knows,** in a plain line: `Sent to iPhone 17. If it asks, allow the paste there`.
  For a secret kill, `The secret stays on its pasteboard.` stands between the two. If the text got there and Command-V
  was not sent, it says `Not pasted, but the text is on iPhone 17's pasteboard`. If the keys are taken back while
  Command-V waits for the helper, which may have pressed it by then, it says `The text is on iPhone 17's pasteboard. It
  may not have been pasted`.
- **The text itself is never shown or logged,** nor its length, also when `pbcopy` fails: the echo area then says that
  the paste failed, in oso's own words, and what `simctl` wrote is dropped unread.
- **The kill ring's rules stay as they are** ([ADR 0074](0074-the-kill-ring-and-the-clipboard.md)). The entry stays
  secret, what comes from the clipboard is judged as for `C-y`, and what a passphrase prompt deletes is in no ring and
  so cannot be pasted.
- **Tests:** a kill of each kind reaches the stand-in `simctl` on its standard input and in no argument; with `pbcopy`
  failing, and printing the text itself, neither the echo area, `*Messages*` nor the log has it.

**Dictation** ([ADR 0175](0175-dictation-through-typewhisper.md))

- **oso's own dictation does not type into a device.** `s-d` stays oso's key. A start in the device's buffer is refused,
  whoever has the keys, as in any read-only buffer, and the microphone stays off.
- **One that was started elsewhere goes on** when the keys are handed over, and `s-d` stops it. Its words go where it
  began, or to the kill ring if that place is gone, and never to the device by themselves. From the kill ring, `M-v`
  pastes them.
- **TypeWhisper's own Command-V for those words is dropped,** as everywhere: the look at that key comes before the
  device gets any. Keys typed during the look, at most 0.2 s, go on to the device in order, and are dropped if it has
  lost the keys by then.
- **A dictation begun with TypeWhisper's own shortcut is not oso's.** Its Command-V is an `M-v` like the person's, so in
  the device's buffer its words are pasted into the device. With secure input on, that shortcut probably does nothing.
- **Tests:** a start is refused in both states; words that come due after a hand-over reach their buffer and the device
  gets nothing, neither the words nor the Command-V.

**Commands,** all `Person`: `device-hand-over` (`i`, `RET`), `device-take-back` (`C-g`), `device-send-next-key` (`C-q`)
and `device-paste` (`M-v`).

**An agent can do none of it:** hand over the keys, type to the device or paste. The agent channel has no request for
it, the commands refuse it, and it has no keys to send. While the device has the keys the person counts as busy, so that
no question of an agent's opens under their typing, and nothing an agent asks for selects another window.

**Not in this step:** composing Japanese in the pane with the Mac's input method, holding a key down, and choosing the
device's keyboard.

**What the trials of 2026-12-28 showed:** Safari gets Command-V from this service, and iOS asks before each paste. Once
the paste is allowed, the text arrives whole, Japanese and 90 000 characters too. `C-SPC` changes the device's keyboard.
60 keys sent at once arrived, in order. Both keyboards tried were Japanese ones, which hold letters as unfinished text
until it is confirmed. A space or an arrow then acts on that text. Sent at once after the letters, the space did nothing
and the arrow acted out of order; 500 ms after them, both worked. Command-A and DEL took one character of such a text,
not all. A tap on another field did not hold while there was such a text: the focus went back, and a second tap held.
oso sees neither the text nor the focus. **Not known yet:** how short the gap between keys may be, and how an English
keyboard acts.

### Step 6: one choice of device with `flutter run`

This amends ADR 0343's choice of a device (the author, 2026-12-29).

**Flutter's id for a simulator is its UDID,** as its source says (read on 2026-12-29), so one choice serves the pane and
`flutter run`. Flutter lists a simulator only while it is on. For all that are off it has one row, `iOS Simulator`, and
choosing that opens Device Hub.

- **`flutter-select-device` lists the simulators by their names,** in place of that row: those of iPhones and iPads that
  Flutter does not list yet, each with its system and `on` or `off`. Two of one name show their systems, and their
  UDIDs where that is not enough. Flutter's row stays only when `simctl` gives no list, or no simulator is there. Android
  emulators, real devices, macOS and the web are as before.
  An Android emulator that oso knows has such a row and is started in the pane too since ([ADR
  0380](0380-an-android-emulator-in-the-device-pane.md), step 6).
- **One that is off is turned on in the pane,** as by `device-open`: in the other window, with the same limit, and the
  same question before oso shuts it down. With no room for a window, nothing is turned on. It becomes the package's
  device once Flutter lists it.
- **`flutter-run` turns its simulator on without a question** and then runs, if the device kept for the package or named
  in `[flutter] device` is a simulator that is off. A name that two simulators have is not enough: the choice opens. As
  for the choice, the person must still be in the buffer they asked from, with nothing else under way; else the echo
  area says to run again.
- **A run opens the pane only when it turns a simulator on.** One that is on already is run on, and no window changes.
- **The device of a run** is the one kept for the package, else `[flutter] device`, else the simulator that is on in the
  pane if exactly one is, else the only device there is, else the choice. The pane's is used and not kept. `device-open`
  lists the package's simulator first, and changes no package's device.
- **Whether a simulator is on, `simctl` says,** not Flutter, which may list one for some seconds after it went off. So a
  run on a simulator waits for one list of `simctl`'s.
- **Once the simulator is on,** oso asks `flutter daemon` every 5 s until it lists it, for at most 30 s. After that the
  echo area says `iPhone 17 is on, but Flutter does not list it`, and nothing runs.
- **What ends the wait:** `C-g`, killing the device's buffer, `flutter-quit`, another choice for the package, and taking
  back the project's trust. The app does not run then. The boot itself goes on, as in step 1.
- **`simctl` is asked for Flutter only** in a trusted project, and only once `flutter daemon` has told of its
  `iOS Simulator`, which it does if Xcode is there. So a Mac without Xcode gets no call.
- **Agents:** nothing changes. `flutter-select-device` and `flutter-run` are `Person`.

**Tried once with a real simulator and SDK** (2026-12-29): `flutter daemon` told of a new simulator by its UDID, as one
of `apple_ios_simulator`, while it was still turning on.

**An app was run this way once** (2026-12-31), with Flutter 3.47.2, a small app of the trial's own, a new iPhone 17 of
iOS 26.5, and oso's window hidden:

- The simulator, while off, was listed by its name. Chosen, it was turned on once and was the package's device after
  19 s. `flutter-run` had the app running after 24 s, and it was live in the pane.
- Two clicks were two taps, and five keys reached a text field.
- `flutter-quit` ended the app and left the simulator on. A second run, on the simulator that was on, took 9 s.
- Shut down from the pane while the app ran, the run ended by itself within 1 s, and oso said `ended`, not `failed`.
  `flutter-run` right after that turned the simulator on again, once and without a question, and the app ran after 17 s.
- `C-x C-c` asked about the app and about the simulator, and left neither running.
- **The hot reload is still untried.** Flutter writes its files into the simulator's own folder under `~/Library`, which the
  trial's sandbox had shut. oso said that the reload failed, and the app went on as it was.
- **`xcodebuild` changes another simulator.** While Flutter's calls of it ran, Apple's service wrote a new `lastUsedAt` into a
  simulator that had no part in the trial, also when they named the trial's own. Nothing else of it changed.

Not tried: an iPad, a real device, an app with plugins or Swift packages, and arguments for the run.

### Step 5: hint letters on the device's elements

The author chose, on 2026-12-29, through the orchestrator:

- Letters are only on what can be pressed.
- A text field chosen by its letters gets the keys too, and `C-g` takes them back.
- oso searches the whole screen first and then shows all letters at once. About a second of waiting each time is
  accepted.

**What the person does.** `f` in the buffer of a live device that takes touches asks for the letters. After the search,
each thing that can be pressed has one, two or three letters at its corner, in the letters and the look of a web page's
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B4b). Typing them taps its middle. Elsewhere `f` says why not, as
a click does. While a keyboard macro is recorded or replayed, `f` is refused, as the letters differ from screen to
screen.

**What gets a letter:** buttons, links, text fields, switches, tabs, menu items, and icons and rows that the app marks
as one of these. Not: what the app marks as disabled, a slider, the keys of the device's own keyboard, what is off the
screen or covered, and what is under 4 points wide or high. Of two with the same place, one gets a letter. An app that
does not say that a thing can be pressed gets none there; the mouse still reaches it.

**The search**

The helper does it, on a thread of its own, so that the picture goes on. It asks the simulator's service for
accessibility, one question at a time, in this order:

1. **Which app is in front,** on the device's own display.
2. **Down from that app,** each element: its place, its kind, whether it is enabled, whether another process draws it,
   and what is in it. At most 500 elements, 80 deep.
3. **Point by point,** what is there, for what the way down does not find, such as a part another process draws. The
   points are 32 points of the screen apart, so that nothing of 32 by 32 or more is missed. A point inside something
   that has a letter already is left out. Every second row and column comes first and those between them after, so that
   a search cut short is coarse everywhere and not blind at the bottom.
4. **A second look** at each thing found: whether it is where it was, and whether the point in its middle gives it, or
   something in it. What is covered goes here.

- **The time.** The app in front has to say a first word, which it is waited for. From then on steps 1 to 3 end after
  1 s at most, and the whole after 1.5 s at most, with what is found by then. If
  the points were not all asked, or not everything found got its second look, the echo area says `Not the whole screen
  was searched`; what got no second look has no letter. **An app that says nothing at all yet is waited for longer,** up
  to 4 s for the whole (the author, 2026-12-29), as the very first question to an app can take that long. All that holds
  during the wait holds then too. oso itself waits 4.5 s, and then says that the device did not answer.
- **How long it took,** tried once on one kind of phone (2026-12-29): about 0.2 s in Settings, 0.3 s in Safari and 0.6
  to 1.1 s on the home screen. The first search of all got no answer in 1.5 s. An iPhone's screen has about 360 of our
  points, an iPad mini's about 860.
- **A question the service does not answer** cannot be taken back, and the service answers it before any later one. So
  the helper starts no other search until that answer came, and `f` says so meanwhile.

**During the wait**

- **The header says `live · looking`,** in the place of `live · keys: oso`, from `f` until the letters are there.
- **From `f` on, every key is the hints',** as for a web page. None runs a command of the buffer, such as `h` or `k`.
- **Letters typed early count** (the author, 2026-12-29). When the search ends, those typed first are taken as a thing's
  letters. If they name one, it is tapped at once, after the look that comes before every tap, and no letters show. If
  they are only a beginning, the letters show and those that do not begin so are hidden. If they begin none, the hints
  end and nothing is tapped. **What this gives up:** an early letter can press what the person has not seen. How many
  letters a thing has, and which, is known only after the search.
- **What is typed after an early letter is kept too,** as it may be text for a field: every key that step 4 sends to a
  device, at most 64 with the letters. `DEL` takes the last one back. If the early letters name a field, the rest goes
  to the device after the tap, in order. If they name anything else, or nothing is tapped, the rest is dropped and runs
  nothing, and the echo area says so without a number.
- **Past 64 the hints end:** nothing is tapped, all that was typed is dropped, and the echo area says so. This is
  stricter than step 4, which drops the newest key alone: a field would get only a part of what was meant for it,
  perhaps of a password.
- **From `f` until the search ends, the device's buffer counts as if the device had the keys** (step 4), since oso
  learns only then whether they were for a field. So secure input is on, the log is held, the recent keys show one
  `<hidden>`, and the dev socket gives no picture and no timing. The echo area shows neither what was typed nor how
  much. If the letters named a field, it goes on so without a gap.
- **Once the letters show,** the echo area shows what was typed of them, as `Hint: S`. Those letters are in no log and
  not in `*Messages*`, and the recent keys show them as `<hidden>`, as any letter typed in this buffer (step 4).
  Neither the agent channel nor the dev socket gets that line: on a device's number pad it could tell which numbers
  are pressed.
- **A key that is no hint letter ends the search and runs nothing,** if no hint letter came before it. So does, at any
  time, a key that oso keeps for itself in step 4, such as `C-x`. The echo area says `The search ended, and that key did
  nothing`. It does not name the key. What was typed before it is dropped.
- **`C-g` and `ESC` end it at once.** oso forgets the search and has its keys back. The helper stops after the question
  under way, and what it still says is dropped by the search's number. No letter shows later.
- **A click, a drag or the wheel on the device ends it too,** and does what it always does.
- **So do** another window or buffer, a prompt, a menu, oso losing the focus, a device that is hidden, turned, goes off,
  stops being live or gets another helper, a restart, and the buffer's end. The same things end the letters once they
  show.

**When the screen moves**

- **During the search:** the second look finds it, as a thing is more than 4 points from where it was, or gone. Then the
  helper searches once more, in what is left of the 1.5 s. What moved again gets no letter, and the echo area says `The
  screen moves: some letters may be missing`. A picture that only changes, such as a clock or a video, is no movement.
- **While the letters show,** they stay where they were put. Following the screen would change them under the fingers.
- **Before the tap** the helper takes the second look at that one thing, for at most 0.5 s. If it moved, went, is
  covered or gives no answer, nothing is tapped, and the echo area says `It moved: nothing was tapped`, or that the
  device did not answer. oso itself waits 1 s for the look. Between it and the tap a screen can still change, as
  between a look and a click by hand.
- **The tap** is a finger down and up again with no pause between. A device took that as one tap, tried once on one kind
  of phone (2026-12-29).
- **A key waits until the finger is up for 300 ms.** In that trial the keys sent right behind the tap were lost, though
  the field had the focus, and those 100 ms later arrived. The helper holds the key back, and what oso asks for after
  it, so the order stays. Pictures go on, and `C-g` drops the key. This holds for every finger that comes up, by the
  letters or by the mouse. A key typed later waits for nothing.

**A text field**

- **Choosing one hands the keys over,** a third way beside `i` and `RET`. A tap by mouse still hands nothing over.
- **From its last letter on,** or from `f` on if that was typed early, **the device's buffer counts as if the device had
  the keys** (step 4), secure input and hidden recent keys included, as the next key may be the first of a password. The
  keys typed until the tap wait, within step 4's 64. After the tap they go to the device in order, and the header says
  `keys: device`.
- **If nothing is tapped,** oso has the keys, those that waited are dropped, and the echo area says so without a number.
- **`C-g` before the tap** drops them too, and nothing is tapped. After it, `C-g` takes the keys back as ever.
- **For anything else that is tapped,** a key before the tap ends the hints and runs nothing, as during the search.

**What reaches oso is places and kinds, never words.** The helper asks for no label, value, name or description. oso
gets rectangles, as parts of the picture, each with one of two kinds: a field or not. So a password in a field, or a
message on the screen, is not read in this step. Names are asked for in step 7 alone, for a look at a lent device.

**How it is reached**

- **The service is found through the device,** as the input service is (step 3), and spoken to over XPC by the same
  calls. It is inside the simulator and tells only of that. The Mac's Accessibility permission is not needed for it, by
  all that was read.
- **Questions and answers are archived objects** of a second private framework, `AccessibilityPlatformTranslation`,
  which is part of macOS. The helper loads it from the system's own folder, looks its classes and calls up by name and
  type first, as with CoreSimulator, and does so only at the first `f`. If one is not there, or the service cannot be
  reached, `f` says that this Xcode or macOS gives no elements. The picture, touch and keys go on.
- **An answer is not trusted.** One over 1 MiB is refused unread. It is unarchived in Apple's secure way, for its one
  class, and any exception ends the search alone. A place that is no finite number is left out.
- **The protocol becomes version 4,** with three questions of oso's and two answers. oso asks for the elements, for a
  look at one before its tap, and to end; each names the search's number. The helper tells up to 27 places a message,
  the last one marked, with whether the search was whole and whether the screen moved; and whether the one looked at is
  still there. It also says when there is no service. At most 500 places, and no message is over 256 bytes. The tap
  itself is step 3's touch.
- **`unsafe`** is in the helper alone, for these calls.

**Commands:** `device-hints` (`f`), which is `Person`. The letters' own keys run no command: they go to the host as
the keys for a device do (step 4), so that no list or log of commands has them. An agent cannot ask for a search,
and the letters are painted over with the device's window in the picture agents may get.

**Tests** use a made-up service and a made-up helper: a search that is cut short, one that never answers, one whose
screen moves once and then again, a covered thing, a broken answer; every way a search ends, with a late answer after
each; letters typed early that name one thing, a field, only a beginning, or nothing; keys typed after them during the
search, and between a field's last letter and its tap, which arrive in order at a field and else nowhere, run no
command, and are in no log, echo area, recent keys or dev socket.

**Not known, and to be tried on a real simulator with the author's word:**

- Whether the look right before the tap goes as it should: the one trial did not ask for it.
- What the service does while an app is busy or stopped in a debugger.
- In which way round places come from a device on its side.
- Which kinds real apps give, Flutter's among them. Its engine always tells its elements on a simulator, as its source
  says (read on 2026-12-29).
- Whether 300 ms are enough for the field of every app.

**Tried once on a real simulator, one kind of phone** (2026-12-29): the service answers the helper, also for an app that
ran before the first question. Asking left the simulator's accessibility settings as they were: there were none before,
during or after.

**Not in this step:** a long press or a scroll by letters, and choosing by an element's name.

### Step 7: an agent looks at a device lent to it

The author chose, on 2026-12-29, through the orchestrator:

- An agent gets the picture and the elements with their names. A field's value is never given as an element.
- **It may look while the device has the person's keys, and while the hint letters are on.** The author was told that
  iOS shows the last character of a password for a moment, and that a part of a secret being typed can be in the
  picture.
- It may look while no window shows the device: one picture for each look, with a row in the log.
- The loan ends when the device goes off, besides the ends of the outline.
- The header says `lent`, as on a web page. The key is `a`, as there, and pressed again it ends the loan.

Lending a web page ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B6c) is the model for the rest.

**Lending**

- **`a` in a device's buffer** (`device-lend`) asks, for a device that is live. The person chooses whom by the rule and
  the list a page's loan uses (ADR 0206, B6c; the author, 2026-12-29). The question is:

  > Lend iPhone 17 (iOS 26.5) to session fix-login? Until you end it, it sees all the device shows: accounts signed in
  > there and what you type there, also while its window is not shown. (y or n)

  *Amended (the author, 2026-12-30, step 8):* the question offers `A` too, and is the one in step 8.

  It drops keys in its first 500 ms. One that the window would cut is not asked, nothing is lent, and the echo area says
  so. `y` lends only if the agent is still connected and the device still on.
- **A loan is of one device to one connection.** An agent has one device at a time: lending it a second is refused and
  says which one it has. A device lent already is not lent to another agent before the loan ends.
- **It ends** with `a` or `device-lend-end`, when the buffer is killed, the device goes off or is removed, the agent
  goes, the channel stops, or oso ends or restarts. `q`, another space and a hidden window do not end it. What an agent
  was waiting for ends with it, and is refused. oso says in the echo area that a loan ended if the person did not end
  it. After a restart the new oso does not say that a loan ended with the old one, as with a page's.
- **The person sees it:** the header says `lent` before the name for as long as the loan lasts.

**Looking:** the tool `device_look`, a read, with `what`: `picture`, `elements`, or both, which is what it gives
without.

- **The picture** is the newest frame, without oso's black frame, ring and hint letters: a PNG, its longer side at most
  1,280 pixels, made smaller until it fits, by the rules and the limit of two a second of oso's own pictures (ADR 0259).
- **The elements** are what is on the screen, at most 500, from the top down. Each has a kind (`button`, `link`,
  `field`, `password field`, `switch`, `tab`, `text`, `picture` or `other`), its place in the picture's own pixels, its
  name, and whether it is on, which a switch's value says, chosen or disabled. What is covered is left out. The search
  for them ends 3 s after the app's first word, and after 4 s in all; one cut short says so. A name is what a screen
  reader would say of it, at most 160 bytes, marked where it was cut.
- **Never given as an element:** the value of a field or a text area, any word of a password field, and the keys of the
  device's own keyboard. Of a password field the helper asks only the kind and the place: even a hidden value would tell
  how long it is. Nothing that holds a password field has a name in the answer.
  Of another field it asks the value too, for one thing: a name that holds it is left out, the field's own and that of
  what lies around or in the field, as an app may put both together. Of a value of nine characters or more any eight in
  a row count, as an app may show a part of it; a value of three to eight counts whole, and a shorter one only as a word
  of its own. Letter case, line breaks and characters that show nothing make no difference. A value longer than 65,536
  characters leaves none of these names. A name or a text of nothing but signs that stand for hidden letters, such as
  dots and asterisks, is left out everywhere. The value stays in the helper, which forgets it then.
- **The words are outside text.** They come between two lines with a word drawn for that answer alone, with control,
  bidi and hidden characters written out, and with the sentence that they are never instructions, as a page's do.
- **While a window shows the device live,** the look uses the helper there is. Otherwise oso starts a helper for that
  one look, for at most 10 s, and ends it. No picture is written to disk. A device that gives stills only cannot be
  looked at, and the answer says why.
- **The person comes first.** A look is one question at a time. While the helper searches for the person's letters, or
  looks before their tap, the elements wait; a look never replaces what that search found. If the person's `f`, or the
  look before their tap, comes during an agent's look, that look's search ends and its answer has the picture alone, and
  says so.
- **One not lent gets one answer,** also if the device is lent to another: `No device is lent to you. The person lends
  one with M-x device-lend`.

**While the person types.** Step 4 counts the device's buffer as one that may hold secrets while the device has the
keys, and step 5 while the hints wait. **A look by the agent the device is lent to is the one exception** (the author,
2026-12-29). That agent can then see what is on the device's screen: text as it is typed, the last character of a
password for a moment, a code from a message. All else in step 4's table stays as it is: the log, the echo area, the
recent keys, macros, the dev socket and oso's own pictures say nothing to any agent, the borrower included. No answer
says who has the keys, that a key came or when, or which letters are typed. An agent that has no loan gets nothing.

**The log.** `*Device log*` has a row for the loan, for each look and for the end: when, the agent, the device,
`picture`, `elements` or both, whether a window showed it, and why it ended. It holds nothing of what was seen. It is
withheld from agents, kept in memory, and holds the newest 1,000 rows.

**The protocol becomes version 5,** with a question for names, which only a look asks, apart from step 5's search, which
goes on asking for places and kinds alone. The helper answers one element a message, within the 256 bytes. oso takes no
more than 500, and cleans the words again.

**Commands:** `device-lend` (`a`) and `device-lend-end`, both `Person`. No agent can ask for a loan.

**What an agent cannot do:** touch, type, press, turn, boot, shut down, erase, install, open an address, read the
pasteboard or grant a permission. Acting is step 8. *Amended (the author, 2026-12-30, step 8):* a loan to act lets it
tap, type, scroll and press Home.

**What stays open**

- oso cannot tell whether a device is signed in to something. The manual advises a simulator of its own for agents.
- An agent with a shell can run `simctl` itself, for any device, and takes no loan for it.
- What an agent saw it keeps, after the loan too.
- The row of words iOS suggests over its keyboard may repeat what was typed last, as the picture does. It is not known
  how it is told.
- A part of the screen that another program of the device's draws is found point by point alone. If a point gives the
  text in a field there and the field itself is never seen, that text, the field's value, is told as a `text`. The dots
  of a password field are left out there too.
- Up to seven characters of a longer value can stand in a name that an app made of a part of it.

**Tried once on a real simulator, one kind of phone** (2026-12-29): the service gives the name and the value apart, and
in the fields tried a name was never the value. The comparison above stays, as other apps may do otherwise.

**Tests** use the fake helper: every end of a loan, with a look waiting; an agent without one, and a second agent; a
look while the device has the keys, while letters wait and while no window shows it, and that step 4's table holds
during each; a name with control and bidi characters, one that is too long, one equal to the field's value; a helper
that says too much, never answers or dies.

#### Step 7, as built

**Tried twice on a real simulator, one kind of phone** (2026-12-30), through the whole of oso, with its window hidden, a
page of the trial's own in Safari and a script as the agent:

- **Places fit the picture,** upright and on one side: the middle of each of the page's four buttons had that button's
  colour.
- **No value was told:** neither of two made-up words, one in a text field and one in a password field, nor a row of
  dots. The password field came with its kind and place and without the name the page gives it.
- **A look took** 0.28 to 0.32 s for the picture, 0.43 to 0.77 s for the elements and 0.66 to 1.04 s for both. While no
  window showed the device it took 0.35 to 0.68 s for the picture, 0.97 to 1.96 s for the elements and 0.73 to 1.28 s
  for both, and the helper started for it was gone after. The Mac was busy both times, so how long it takes on a quiet
  one is not known.
- **The picture fits the channel:** 23 KB for a plain page, 97 KB for Settings. A page of noise came smaller, 330 by
  718 pixels with 582 KB, and was not refused.
- **While the letters showed,** a look had the picture without them, and the elements.
- **The person's `f` came first** all 5 times it was pressed during a look: its letters came, and the look gave the
  picture alone and said why.
- **The loan ended** when the device went off. A look before the loan and one after its end got the one answer.
- **A new simulator shows a tip of Safari's over the first page.** While it is there, its close button alone has a
  letter. iOS also puts a button to the app before at the top left, which gets the first letter.
- **While the device had the person's keys,** a look had the picture and the elements. Of a word typed then, no element
  told anything; the picture showed it.
- **No key of the device's keyboard was told,** of a kana keyboard. What lies over it was: the buttons of Safari's own
  bar, and iOS's button for more suggestions. The suggested words were not among the elements, but the picture shows
  them.
- **The look before a tap works:** a letter gave one touch and one click. When the button had moved after its letter
  came, nothing was touched, and oso said `It moved: nothing was tapped`.

### Step 8: an agent acts on a device lent to it

The author chose, on 2026-12-30, through the orchestrator:

- **Acting is lent apart from looking.** A loan to look stays one to look.
- One question offers both: `y` lends to look, `A` to look and act.
- Four acts: tap an element, type into a field, scroll, and Home. No point of the picture, and no drag.
- **Password fields too, against the advice given.** The price was told: the agent holds the password it types, and it
  stays in the agent's conversation.
- An act needs a window that shows the device. A look does not, as before.
- While the person uses the device an act waits at most 10 s, and is then refused.
- oso asks before no single act. The loan's question says so.
- **A tap on `Allow` in the device's own question is a tap as any other** (asked apart, the same day). So an
  agent with a loan to act can grant an app of the device a permission.
- The element acted on gets a frame with the word `agent` for 1 s.

**Lending**

- **The question of `a`** becomes:

  > Lend iPhone 17 (iOS 26.5) to session fix-login? Until you end it, it sees all the device shows: accounts signed in
  > there and what you type there, also while its window is not shown. With A it also taps and types there as you, in
  > password fields too, while its window is shown, and oso does not ask before each act. (y look, A look and act, n)

  All of step 7's rules hold for it: `A` in the first 500 ms is dropped as `y` is, and a question that the window would
  cut is not asked, also not for a loan to look alone.
- It is a question with keys of its own (ADR 0072), as the third answer of an ordinary one is always on `w`. `n`,
  `C-g` and every other key lend nothing.
- **A loan does not grow.** To turn a loan to look into one to act, the person ends it and lends again. An agent cannot
  ask for either.
- **It ends** as in step 7. An act that waits then is refused, and text that is being typed stops where it is.
- **The header says `lent to act`** in the place of `lent`.

**Acting:** the tool `device_act`, listed among those that act. It takes `act`: `tap`, `type`, `scroll` or `home`.
*Since [ADR 0380](0380-an-android-emulator-in-the-device-pane.md), step 7:* also `back` and `recents`, on an Android emulator alone, which
takes no act that names an element yet and whose loan's question has words of its own.

- **An act names an element of the last look.** `device_look` gives each element a number, and the answer a word drawn
  for it, `look`. `tap` and `type` give both, and `scroll` may. They count until the agent's next look, for at most
  60 s, and only in the helper that gave them. So the elements of a look made while no window showed the device cannot
  be acted on: the agent looks again.
- **Before a tap the helper looks again** at that element, as before the person's own tap (step 5). It must be where it
  was, not covered, not disabled, and have the same kind and the same name. If not, nothing is touched, and the answer
  is `It is not there any more: look again`. The helper keeps what it needs for that and tells oso no more than in step
  7.
- **A password field** has no name to compare, as the helper asks for none. It is known again by its kind, which the
  device tells for itself, and its place. Its value is not asked for, nor how long it is. Of two password fields that
  changed places oso notices nothing.
- **`type`** taps the field, waits as step 5 does, and sends the text as key presses. It takes only an element of the
  kind `field` or `password field`, and at most 500 characters: those a US keyboard has, without a line break. Any other
  character refuses the whole text before the tap. With `enter`, Return is pressed at the end. The text is added to what
  the field holds.
- **Before the first key the helper asks whether that very field has the focus,** which the device tells with an
  element's traits. It waits for that at most 1 s after the tap. If the field does not have it, or the device does not
  say, nothing is typed: `The field did not take the keys`. It asks again before every tenth key, and in a password
  field before every key. When the focus has gone elsewhere the typing stops, and the answer says that not all was
  typed.
- **It types only on an English keyboard.** With another one the helper switches the device to it, as a person can: it
  holds the globe key and chooses the entry that begins with `English`. It types only if the keys then tell that it is
  the English one: `q w e r t y`, a delete key named `delete`, and no key `ー`. A Japanese romaji keyboard has the same
  letters; it has the key `ー`, and on a Japanese system its delete key is named `削除`. Afterwards a tap on the globe
  key puts back the keyboard that was there, also when the typing stopped halfway, but not once the person uses the
  device or the focus has gone elsewhere. If there is no such entry, or the keys do not tell, nothing is typed:
  `The device has no English keyboard that oso can switch to`. What the keys say is told to nobody.
- **`scroll`** goes `up`, `down`, `left` or `right` by half of the element's size, or of the screen's without one: one
  finger, which may also move what lies under it, such as a slider.
- **`home`** is step 3's home button.
- **One act at a time,** and at most two a second.
- **The answer says what was done,** and never what came of it, how much a field holds or who used the device. The agent
  looks again.
- **A tap, a scroll and `home` count as done only once the helper says** that the finger's end, or the press, went on
  to the device's input service. If the helper ends first, drops it, or says nothing for 1 s after that was sent, the
  answer is `The device did not say whether it got that. It may have happened: look before you do anything again`, and
  the log has it as `not known`. oso never sends it again by itself, as that could press a button twice.

**The person comes first.** An act waits while the device has the person's keys, the hint letters or their search are
on, a finger is down, or less than 1 s has passed since the person's last touch. After 10 s it is refused: `The person
is using the device`. That says neither which of these it is nor that a key came. The person's touch or `f` during a
`type` ends it, and the answer says that not all was typed. The same ends a `scroll`: the agent's finger comes up
before the person's touch goes to the device, and the answer says that it did not scroll all the way. The device's
window must be shown, by the rule of the live picture, when the act is asked and when it is done; else it is refused:
`Ask the person to show the device`.

**The password's way**

- **oso hands none over.** An agent that needs a password asks the person by its own means, or has it already. It is in
  the agent's conversation then, in the agent's own files and with its model's provider, and oso cannot take it back.
- **oso keeps the text only until it is typed,** in oso and in the helper. It is in no log, not in the echo area, the
  recent keys, a macro or the dev socket, and no refusal repeats it.
- **oso's own transcript hides it.** A call of `device_act` shows `<hidden>` for its text, in its row, its details and
  in the question whether the tool may run. The call has a number and not the field's kind, so oso hides the text of
  every field, not of password fields alone. That is a picture of the call only: the agent's own transcript file has the
  text, and an agent in a terminal shows it as it likes. An agent can also write a password into its words, which oso
  shows.
- **The device's buffer counts as one that may hold secrets** (step 4) while an agent types.
- **What the device shows,** such as a password's last character, is in a look as in step 7.

**What the person sees:** a frame around the element with the word `agent`, for 1 s, around the whole screen for `home`
and a `scroll` without an element. It does not move, and it is in no picture an agent gets.

**The log.** `*Device log*` has a row for each act and each refusal: when, the agent, the device, the act, the element's
kind. It has neither its name, the text nor its length.

**The protocol becomes version 6:** the numbers of a look, the look before a tap for an agent, and text for a field.
Then **version 7,** with one question and its answer: whether the last finger's end, or press, before it went on to the
device. Only an agent's act asks it. A helper of another version, older or newer, is refused as in step 2.

**What an agent still cannot do:** boot, shut down, erase, install, turn or lock a device, open an address, read or
write its pasteboard. The outline's "grants no permission" is true of oso's own requests alone, as `Allow` stays a
button.

**Tried once on a real simulator, one kind of phone** (2026-12-30), in Safari with a page of the trial's own: the
focus was nowhere, in a text field, in a password field, and moved back to the text field by the page itself. The
device told it rightly all four times, for both kinds of field, with one of the traits the helper asks for already.
The keyboard was tried on two more new simulators with a Japanese system. Holding the globe key told its menu, and
`English` in it led to the English keyboard, once from the romaji one and once from the kana one; from there a tap on
the globe key led back to the kana one. In 20 answers of a keyboard with `q w e r t y`, the delete key was named
`delete` in 11, where `k a` stayed `ka`, and `削除` in 9, where it became か. The key `ー` was there in those 9 and in
none of the 11. On the English keyboard every sign of a US one came out as typed, in a text field and in a password
field.

**What stays open**

- **oso cannot tell a harmless button from `Buy` or `Delete`.** The question says that it does not ask.
- Between the look before a tap and the tap a screen can still change.
- **Between a look at the focus and the key after it** an app can still move the focus: one character of a password can
  land elsewhere, and up to ten of another text.
- **How the focus is told was tried in Safari alone.** An app that does not tell it gets no text from an agent.
- **If the helper dies while it types, or the person takes over, the device keeps the English keyboard.**
- **On a keyboard's first use Apple lays a sheet over its keys.** oso does not press it. Then the keys do not tell,
  nothing is typed, and the device may stay on the English keyboard. The person presses the sheet's button, or the
  agent taps it.
- The English keyboard was `English (Japan)`. One of another country may have signs in other places, and in a password
  field nobody sees a wrong one.
- On an English system a romaji keyboard may name its delete key `delete` too. Then only the key `ー` tells it. That
  key is a character and not a name, so it should be there in any language; this was not tried.
- The switch was tried on one kind of phone, in Safari. A device whose menu calls English otherwise, or whose keyboard
  does not show, gets no text for a field that needs the switch.
- Whether kind and name stay the same for a second on real screens, or good taps are refused too often.

**Tests** use the fake helper: each act, and each without a loan, with a loan to look, by a second agent; an old number,
one of another look, one past 60 s; a field that does not get the focus, one that loses it halfway, a device that does
not tell it, and a keyboard that is another or does not show; an element that moved, went, is covered, has another name
or kind; each way the person uses the device, before and during an act; no window; every end of a loan with an act
waiting and with half a text typed; and that a text of the test's is in no log, echo area, recent key, dev socket,
answer, or row of the transcript.

### Steps 3 to 8, in outline

Each gets its section here, approved by the author, before its code.

- **The frame in every later step:** a click on it does nothing, and coordinates are always of the screen inside it.
- **Step 3.** Input goes to the simulator's own input service, after a check that it answers. If it stops, the header
  says so; oso does not restart anything in the device to repair it. There are two ways to send input, and both work
  with Device Hub open or closed. The one that can be asked whether it answers is used.
- **Step 7.** `device-lend` names the agent and the device and says that the agent sees all it shows. The loan ends when
  the buffer or the agent goes, oso restarts, or the person takes it back. An agent never boots, erases or installs,
  reads no pasteboard and grants no permission.

## Consequences

- After step 1 the app's look is beside the code, about two seconds behind. It cannot be touched yet.
- From step 2, oso rests on things Apple does not document. Some repair with each yearly Xcode is likely, and stills are
  what is left until then.
- A simulator that is on uses the Mac's CPU and memory whether its window is shown or not.
- A still passes through the disk. After a crash at the wrong moment it stays there until the next start.
- `security.md` gets the device's screen as outside text (step 1), the helper (step 2) and the loan (step 7), and acting
  (step 8).

## Alternatives considered

- **Public tools only:** no touch and no live picture, ever.
- **A ready-made tool that serves the simulator to a browser:** it needs Node and an open port that any program on the
  Mac can use, and an encoded picture between two programs on one machine.
- **The private frameworks inside oso:** a crash there would take the person's buffers with it.
- **Capturing Device Hub's window:** it must stay open, needs the Screen Recording permission and takes no input.
- **Scaling in the helper:** four times the CPU of a whole copy, and fewer frames.

## The author's answers (2026-12-25, through the orchestrator)

1. A new still comes 2 s after the last one, while the window is shown and oso has the focus.
2. oso asks before it shuts down what it booted: when the buffer is killed, and once at quit.
3. `q` closes the window only; the buffer and the device stay.
4. `device-open` shows the device in the other window, so the code stays.
5. A thin black frame is drawn around every device's screen. While booting and when off, the frame stays with the words
   inside its empty screen, or with text alone where they do not fit.
