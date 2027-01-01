# 0380. An Android emulator in the device pane

- Status: Accepted (the author, 2026-12-30). Steps 1 to 7 and 10 are built. Steps 8 and 9 are closed and not built (the author, 2027-01-01)
- Date: 2026-12-30

## Context

The device pane shows iOS simulators ([ADR 0357](0357-a-device-pane.md)). That ADR put Android after iOS, with an ADR of
its own and nothing downloaded for it. All eight steps for iOS are built.

Tried on 2026-12-30 on one Mac, with emulator 37.3.10 and Android 16, by scripts and not by oso:

- **The picture:** 59 frames a second at 1080 × 2400 while a list moved, through runs of macOS's own `curl`.
- **A touch:** 31 to 40 ms until the next whole picture had arrived. A plain socket was no faster.
- **It starts without a window, and with no `adb`.** Asked to shut down, it was gone in about a second. A signal once made it
  abort.

Read the same day, in Google's documentation and public sources:

- **The emulator has an interface of its own,** gRPC on a loopback port. It gives the screen as raw pixels whenever it
  changes, scaled and upright, and takes touches, keys, a text for the clipboard, a turn, a fold and a shutdown. Google's
  own IDE shows the emulator through it. Its file calls it experimental: it may change without notice.
- **It is guarded by a token,** new at each start, in a file in the person's cache directory. By its source, a port
  given with no token option is open to every address of the Mac, with no protection. With no port given, the interface
  was not there in the trial.
- **It does not tell what is on the screen.** Only `adb` does, Android's debugging tool, which can also install, read
  files and run a shell. Its listing waits until the screen was still for one second.
- **An emulator is a program, not a system service.** It lives as long as its process. It took up to 3.6 GB of
  memory in the trial, and a phone with Android 17 needs at least 4 GB.
- **A new engine for the emulator is in preview.** Whether it has the same interface is not said.
- Google's terms do not allow the SDK to be redistributed.

## Decision

The author chose, on 2026-12-30:

- It is built, in all its steps, one pull request each. *Taken back for steps 8 and 9 (the author, 2027-01-01),* see "Closed" below.
- The way in is the emulator's own interface, spoken to by `curl`.
- An emulator that oso did not start is shown if it can be reached. For the others oso says what to do.
- oso, and no longer Flutter, starts an emulator that is off, without a window.
- Before step 9 an agent gets the picture, Home, Back, Recents and scrolling.
- Back is on `b` and Recents on `t`.
- `adb` (step 8) is asked again, with the numbers of a trial, before anything of it is built.

The author chose, on 2026-12-31, from pictures of four frames: a phone's corners are almost square, and a tablet's are
those of ADR 0357.

The author chose, on 2026-12-31, after the trials of keys and paste:

- A copied secret is pasted as on a simulator: no question, and oso says that the secret stays on the device's clipboard.
- From 5,000 characters on oso says that a field may take less. Nothing is refused for that.
- On 2027-01-01, after another trial, for Android devices alone: a text of more than 100,000 bytes is refused, before anything is sent, and
  oso says why. That changes the line before for such texts.

The author chose, on 2027-01-01:

- Step 7 comes by itself: an agent sees the picture and moves about, and does not tap or type yet.
- The question of a loan promises only what an agent can do on an Android device by then.
- An agent may ask for an emulator with `device_ask`, as for a simulator. That is a small step of its own after step 7, and its
  question says that an emulator takes about 5 GB of memory.
- `adb` is tried once, against a trial's emulator alone, before steps 8 and 9 are decided. It was tried twice.
- After that: **steps 8 and 9 are closed.** There are no hint letters on an emulator, by `adb` or as a grid over the picture, and an agent
  gets no names, no tap and no typing there.
- An agent's ask may have the SDK's emulator list the devices' names before the person's yes, each time.

The author chose, on 2027-01-01, for foldables (step 10), from pictures of three frames:

- A foldable's frame is its shape alone: a phone's while it is closed, a tablet's while it is open. Nothing marks where it folds, and nothing
  is drawn over its picture. The header says `closed` and `half open`.
- `z` closes it if it is open or half open, and else opens it. `C-u z` sets it half open.
- Only devices of the Pixel Fold's kind fold. On any other foldable oso says why not. A trial had shown that Android does not follow
  a fold of those: an app kept the layout of the open screen, and the closed picture was the left half of it.
- As a Pixel Fold closes, Android shows its lock screen with "Swipe up to continue". That stays as it is: oso makes no touch of its own.

### The whole

- **oso shows an Android emulator through the emulator's own interface,** in the pane of ADR 0357. The person installed
  the emulator; oso ships nothing of Google's and downloads nothing.
- **All of ADR 0357 holds here too,** unless this ADR says otherwise: the frame, the header, who has the keys, secrets,
  loans, the log and what an agent never does.
- **Emulators only.** A real device needs `adb`, a program on the device and a video decoder, and an ADR of its own.
- **macOS first.**
- **oso runs no `adb`.**

### The port

This is the one exception to "No port" of ADR 0357. ADR 0010 stays as it is: oso has no network code.

- **The helper speaks to the emulator by runs of `/usr/bin/curl`,** as `loopback` does for other local services ([ADR
  0191](0191-local-tools-and-services.md)): one for the frames, one for the input, and short ones for the rest. The
  address is loopback, fixed in the code, with no proxy and no redirect. A touch through curl was as fast as through a
  plain socket.
- **oso opens no port,** and speaks to no address but loopback.
- **The token** is read by the helper from the emulator's file, right before it connects. It goes to curl in its
  configuration, through a pipe. It is in no argument, log line, message, error or restart state, and oso's own process
  never has it.
- **The file is used only if** it is a plain file and no link, the person's own, not writable by others and at most
  64 KiB, and the process it names runs, began before the file was written and is an emulator's.
- **The token goes only to the emulator itself.** Before each run of curl the helper asks `/usr/sbin/lsof` whether the
  emulator's own process listens on 127.0.0.1 at that port. If another program has the port there, the emulator listens
  on `[::1]` alone. Then, and when `lsof` gives no answer, nothing is called, and the pane says that oso cannot reach it.
- **What is left:** another program of the person's can read that file too, with or without oso. And if an emulator dies
  and another program takes its port in the moment between that look and curl's connection, it gets the token, which is
  of no use then, as each start makes a new one.

### Which emulators, and their life

- **The SDK** is `[device] android-sdk`, else `ANDROID_HOME`, else `ANDROID_SDK_ROOT`, else the usual place in the home
  directory. Never one that a project names.
- **`device-open` lists emulators and simulators together.** The ids come from `emulator -list-avds`, and only those of
  letters, digits, `_`, `.` and `-` count; name, version and size come from the device's own settings, read with limits.
- **oso starts one without a window,** on loopback and with the token, in a session of its own, so that it outlives oso.
  `-grpc` must be given, as the interface is not there without it, and **never without `-grpc-use-token`**. The emulator chooses its
  console's port itself, as `adb`, and so Flutter, finds only one on 5554 to 5584.
- **A boot** is waited for until the emulator says that it is done, for at most 180 s. `C-g` ends the waiting alone.
- **oso turns one off** through the interface, as closing its window would, and only after a question. It never ends its
  process: a signal made it abort in a trial.
- **One that oso did not start** can be shown only if it opened the interface with a token:

| Started by | Can oso show it? |
|---|---|
| oso | Yes |
| Android Studio, inside its own window | **Not known.** Its option for a token, alone, opened nothing in the trial |
| Android Studio, as a window of its own | No |
| Flutter, or `emulator -avd ID` by hand | No |

  The emulator refuses a second start of the same device. For one that cannot be reached oso says: `Pixel 9 runs already,
  but not so that oso can show it: close it, then open it here`. oso's quit does not ask about one that it did not start.
  `k` on one that it shows does, and says so.
- **oso makes, changes, wipes and deletes no emulator,** installs no system image and accepts no licence.
- Opening a file or a project starts, lists and connects to nothing.

### The picture, touch and keys

- **The helper is the one there is,** `oso-device-helper`, with a second kind of screen. For an emulator it loads no
  private framework. oso's side of a live picture, the memory and its limits stay.
- **The frames come in the interface's answer,** at the size the window shows. Named memory gave no more frames and can tear.
  No frame is written to disk.
- **There are no stills by themselves:** a still would come from the same place as the frames. If the picture ends, the
  header says `failed` with the reason, and `g` tries again. `s` saves one picture, taken for it.
- **A phone's corners are cut to a radius of 4% of its screen's short side,** inside ADR 0357's band. An emulator's picture
  goes to its very corners, and the radius that ADR 0357 has for such a phone, 15.4%, would cut what is there. A phone
  here is a screen over 1.7 times as long as it is wide. Any other has a tablet's corners, those that ADR 0357 gives an
  iPad.
- **Touch and the wheel** are ADR 0357's finger. It goes as far first as on a simulator, 0.036 of the short side: a list
  on a phone followed after 0.022, and Android sets that distance in lengths on the glass, so a tablet's is a smaller part. The interface's own wheel did nothing in a trial. A new helper first lifts a finger that was left down, at no place,
  as it cannot know where it was. If a helper is killed with the finger down and none follows, the emulator lifts it after 120 s.
  Before it comes up after the wheel it rests for 0.1 s, still: it does not stir as on a simulator, which changed nothing here in a trial. The
  smallest turn may move a list some pixels the wrong way. Why is not known.
- **Back and Recents** are new: `device-back` (`b`) and `device-recents` (`t`), both `Person`. A device without them says so.
- **`o` turns the device** through the interface, which sets the angle of the device's own sensor. The picture turns with it. The
  emulator sends a picture only as Android draws one, and a still screen that is turned back draws nothing: in a trial the pane kept the
  one from before. So oso asks for a picture afresh after each turn, and on `g`. That is enough, as all else that changes the picture is
  drawn, and as a stream begins with the device as it lies then. One turned by another program shows with its next drawing, or after `g`. An app
  turns only if auto-rotate is on in the device; otherwise it lies on its side, as on a real phone. Nothing tells oso which it is.
- **Keys** are ADR 0357's whole presses of a US keyboard, behind touches and buttons in the same call. The key with ` and ~ goes by
  the names of its signs, as its code did not arrive in a trial. Nothing follows a key sooner than 20 ms: of 60 presses
  sent at once 16 characters came, and with 1 ms between them all. The interface cannot be asked whether its queue is empty, and 20 ms
  leave room for a device that pauses. Keys sent faster than 50 a second wait in the helper; a key typed after a pause waits for nothing.
- **`M-v`** puts the text on the device's clipboard and presses Control-V, whoever has the keys. A short run of the helper reads the
  text on its standard input and hands it to curl on that one's. oso never reads that clipboard. In a trial Android showed nothing of
  a text that came so. It stays there until something else is copied, and by Android's own documentation the app in front can read it unasked.
- **Android keeps no very big text.** In a trial 100,000 characters came, and of 300,000 and of 1,000,000 none: the emulator answered as
  if all was well, and Control-V pasted what was on the device's clipboard before. That can be anything, a secret too. Where the
  limit is between them, and whether it counts characters or bytes, is not known, so oso's is at what came, in bytes.
- **If a paste fails half way,** the text is kept nowhere on the Mac: the run ends, and its memory with it. No file, argument or log
  has any of it, and what oso says is one of its own sentences. Whether the device has the text then is not known. Control-V is not pressed.
- **oso says** `Sent to Pixel 9`, as it cannot know whether a field took it.
- **`device-fold`** (`z`, `Person`) closes a foldable device, and opens one that is closed; with a prefix argument it stands half open.
  - **Which device folds** its own settings say: one hinge, and the angles of its postures. Closed is the smallest angle, open the largest,
    half open the middle. oso reads them at each fold. On any other device it says `Pixel 9 does not fold`.
  - **Whether Android follows** oso decides as the emulator does by Google's source: the name of the device's kind
    (`hw.device.name`) has `fold` in it, in small letters, and `advancedFeatures.ini` of its image has `SupportPixelFold = on`. oso
    reads that file at each fold, in the SDK it uses now, and nothing outside that SDK. If it is not there, or says something else,
    oso folds nothing and says that the emulator tells its Android of it only from a window of its own. For an emulator that was
    started from another SDK the answer may be wrong, if both have an image at the same place with different features.
  - **The helper** reads the hinge's angle and sets the first of the two, closed and then open, that the hinge is not near. So one that is
    half open closes, and one that was folded elsewhere closes and opens as one sees it.
  - **The picture** of a closed Pixel Fold is that of its outer screen, a whole screen of its own. Trials with the emulator 37.3.10 and an
    image of Android 16 with Google APIs showed that Android and an open app lay themselves out for it. Of the kind only the Pixel Fold
    itself was tried. oso asks for a picture afresh after a fold, as after a turn.
  - **The finger on the outer screen** goes as a share of the inner screen's pixels. The emulator's own protocol says otherwise, but a trial
    showed that it measures a place so. The helper knows the inner screen's size from a picture of the open device, or else from what
    the emulator lists of its hardware. If it knows it from neither, a closed device takes no touch until it is open. Any other
    foldable that was closed elsewhere shows a part of its one screen, and there the finger's place is in that part.
  - **The header's word** stands before the device's name, behind `lent`, where the cut of a long name does not reach it; a header
    with no room for both says `lent`. It is what oso's own fold came to. Nothing tells oso of another, so the word goes once the
    picture has another shape by itself. After a restart there is none until the next fold.
  - **Neither oso nor the emulator runs `adb` for it.** By Google's source Android learns of it from the hinge's sensor. Any other
    foldable's Android is told by `wm folded-area` and a closed lid, which only the emulator's program with a window sends at a
    fold. oso starts the one without.

### With `flutter run`

- **`flutter-select-device` lists the emulators by their names,** each with `on` or `off`. **oso starts one that is off, in
  the pane,** as it does a simulator, with the same wait for Flutter to list it. No emulator window opens. Who wants that
  window starts the emulator by hand.
- **The emulator's id is what is kept for the package.** Flutter calls it by that while it is off, and by its serial,
  `emulator-5554`, while it is on. oso gives Flutter the serial of the moment.
- **One that runs and cannot be shown** still takes `flutter run`, in its own window.
- **What Flutter still lists may be off.** One that oso saw on before and now finds off is off, and a run starts it. One that oso never
  saw on may be one that it cannot reach: Flutter's word counts then, and an app runs on it.
- **The SDK's emulator is asked for its list** once `flutter daemon` told of an Android emulator, which it does only for a project
  that the person trusts. One that oso does not know, as with no SDK that it finds, stays Flutter's to start.
- **With no device kept or named** an app runs on the one that is on in the pane, of either kind, if there is exactly one.
- *Not tried yet:* a real `flutter run` on an emulator which oso started. Trials showed that `adb` lists such a one, as
  `emulator-5554 device`, and by its source Flutter looks for devices there.

### Agents

- **Lending is ADR 0357's,** with its question and its two answers.
- **From step 7** an agent sees the picture, and with a loan to act it can press Home, Back and Recents and scroll.
- **The question** of an Android device, for the session `fix-login`:

  > Lend Pixel 9 (Android 16) to session fix-login? Until you end it, it sees all the device shows: accounts signed in there and
  > what you type there, also while its window is not shown. With A it also presses Home, Back and Recents and scrolls there as you,
  > while its window is shown, and oso does not ask before each act.

- **`device_act` has `back` and `recents`,** which a simulator refuses. An Android device refuses `tap`, `type` and a `scroll` that
  names an element, before anything is asked of it. **`device_look`** gives its picture and says that oso knows no elements there.
- **An act is done if its call took it** and went on for 0.1 s after. The emulator says no more than that, and not whether Android did
  it. Of a press whose call was lost the agent is told that it may have happened.
- **An agent with a shell and `adb` can do more without a loan:** look, tap, type and install, on every emulator that runs. oso's loan
  governs oso's own tools alone, and the guide says so.
- Recents shows small pictures of the apps used last, and Back can leave a form and lose what is in it. oso asks before neither.
- **A look has a picture of its own,** by a helper that starts for it, never touches the device and ends with it. So it is 1,280 pixels
  on its longer side also where the pane is small, and it shows how the device lies now. In a trial it took 0.4 s.
- **An agent can ask for an emulator** with `device_ask` ([ADR 0382](0382-an-agent-asks-for-a-device.md)).
- **An agent never** starts, shuts down, turns, folds or locks an emulator, installs, opens an address, reads or writes
  the clipboard, or gets a word to `adb`.

### Closed: hint letters, and an agent's names, taps and typing (steps 8 and 9)

The author closed both on 2027-01-01, after two trials of `adb`'s listing of the screen on a real emulator, and so took back the decision of
2026-12-30 to build every step. The reasons:

- **It is slow.** A listing took about 2 s each time: one second is Android's own wait for a still screen, and nearly another the start of its
  tool. The look again before a tap would take as long once more.
- **It gives nothing on a screen with something running on it,** a clock for one: an error after 11 s, each time.
- **`adb`'s server is shared with Flutter.** An `adb` of another version ends the one that runs, and with it what `flutter run` or a phone
  does there. A server takes orders from every program on the Mac, with no token.
- **An agent with a shell can run `adb` itself.** What oso would add is the loan, the frame and the log, and the way around them would stay.

A grid of letters over the picture, which needs no listing, was declined too: the mouse is enough.

**What would hold if this is opened again** is the next section, as it was decided before. Above all, the text of a password field is never
passed on.

### `adb` (not built)

- **One module has a closed list of calls,** and the listing of what is on the screen is the only one. No text of a
  person's, an agent's or a project's can be part of a call.
- **It names an emulator by its serial,** `emulator-` and a number, from the emulator's own file: never a real device, and
  never "the only one".
- **No command, setting or tool passes anything on to it.** The architecture test names the module and its one caller.
- **The listing's values of fields** stay in the helper, as with iOS. Of a password field only kind and place are kept.
- An agent with a shell can run `adb` itself, as it can run `simctl`.

### Steps

| # | What | Needs |
|---|---|---|
| 1 | This ADR, and the trials of the picture and of touch | |
| 2 | oso's code no longer takes every device for a simulator; nothing to see | |
| 3 | List, start, shut down, and the live picture | |
| 4 | Touch, the wheel, Home, Back, Recents, lock and turn | step 3 |
| 5 | Keys and paste | step 4; its trial |
| 6 | One choice of device with `flutter run` | step 3 |
| 7 | Lending: the picture, and acts without an element. After it, by itself: `device_ask` for an emulator | step 5 |
| 8 | *Closed, 2027-01-01:* hint letters | |
| 9 | *Closed, 2027-01-01:* agents: names, tap and type | |
| 10 | Foldables | step 4; pictures |

### Where the code goes

- `oso-device`: which device is meant, of either kind, and the protocol's next version.
- `oso-device-helper`: a module `emulator`, beside `simulator`, over the traits there are.
- `oso`: `app/device/emulator.rs` for the list and the start.
- No new crate, dependency or `unsafe`.

### Tests

A stand-in for the emulator and one for curl. Tests hold that no start has a port without a token; that the token is
nowhere but in curl's pipe; that a link, another's file, an old file and a wrong process are refused; that sizes that
lie and a stream cut short do no harm; that a finger is lifted at every end; that an emulator outlives oso's restart;
and that opening a project starts nothing. No test starts a real emulator.

## Changes to accepted ADRs

Each passage stays as written. What holds now follows it, each from the step that builds it.

- [ADR 0357](0357-a-device-pane.md), "**Android comes after iOS.** Nothing is downloaded for it now, and it gets an ADR of
  its own": this is that ADR. oso still downloads nothing.
- ADR 0357, "**No port, no download and no Accessibility permission.** oso and the helper talk over pipes and shared
  memory": holds, with one exception, from step 3. For an emulator the helper speaks to the emulator's own port, on loopback
  alone, through `curl`. oso and the helper still talk over pipes and shared memory, and oso opens no port.
- ADR 0357, step 8, the acts of `device_act`: on an Android device they are those named under "Agents" above, from step 7.
- ADR 0357, step 6, "Android emulators, real devices, macOS and the web are as before": no longer for emulators, from step 6.
- [ADR 0343](0343-dart-and-flutter.md), "An emulator chosen is started, and becomes the device once it is up", and "An emulator
  chosen is waited for for 3 minutes, asking again every 5 s, and then becomes the device": from step 6 oso starts it itself
  on macOS, in the pane and without a window, and not through `emulator.launch`. The waits are ADR 0357's. On other systems
  nothing changes.
- [ADR 0191](0191-local-tools-and-services.md), "**The transport moves out of `dictation::api` into a module of its own**,
  `loopback`, which dictation and enghi share": they still do. The device helper is a program of its own, with a transport
  of its own from step 3. It keeps `loopback`'s rules but for these: HTTP/2; bodies that are gRPC's bytes and not JSON; the
  configuration through a pipe other than standard input, which carries the bytes; and, for the frames and the input alone,
  no time limit and no size limit, as those two calls last as long as the picture.

## Consequences

- oso rests on an interface that Google calls experimental and may change, as it rests on a private one for iOS. A new
  engine may not have it.
- The person needs an SDK with the emulator, and a device made in it. oso says what is missing and does not fetch it.
- An emulator that is on takes some 4 GB of memory, also while no window shows it. On 2026-12-31 about 5.1 GB was
  measured over ten minutes.
- Android has no hint letters and no taps by agents: the listing proved too slow.
- `security.md` gets the port, the token and the emulator's start.

## Alternatives considered

- **A program pushed to the device over `adb`:** it also works on real devices. It needs `adb` from the first step, a
  program that oso ships, and a video decoder.
- **`adb` alone:** some 25 frames a second, and a process for each touch.
- **Capturing the emulator's window:** it must be open, needs the Screen Recording permission and takes no input.
- **A small client of oso's own for the port:** fewer processes, but the first network code in oso.
- **A gRPC library:** many crates, of the kinds ADR 0010 bans.
- **Letting Flutter start the emulator:** it opens its own window.
