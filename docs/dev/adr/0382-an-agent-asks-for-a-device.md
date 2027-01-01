# 0382. An agent asks for a device

- Status: Accepted (the author, 2026-12-31). All its steps are built, and it was tried once on a real simulator
- Date: 2026-12-31

## Context

An agent that builds an iOS app can look at a simulator and act on it only after the person ran `device-open`, chose a
device, pressed `a`, chose the agent and answered ([ADR 0357](0357-a-device-pane.md), steps 7 and 8). The agent cannot ask
for it. With a shell it can boot a simulator itself, but not show it in oso.

## Decision

The author chose, on 2026-12-31:

- **The form:** the agent asks, and one answer of the person's, `y` to look or `A` to look and act, turns the device on if
  it is off, shows it and lends it. `n` refuses. An agent never opens a device without that question.
- The device shows in the space of the agent's session, also when that space is not in front.
- The person turns it off, as any device that oso turned on.
- `C-g` ends the wait for a boot only if a window in front shows the device.
- `device_ask` and `device_look` run without a question of the agent's own program.
- `n` holds for that session the whole time, until the person lends it a device by hand.

The rest is this design's. ADR 0357 holds for all that is not said here.

### The tool

- **`device_ask`**, on macOS only, listed with the tools that act. It takes `device`, which may be left out: a name as Xcode
  lists it, `iPhone 17` or `iPhone 17 [iOS 26.5]`, or a UDID.
- **With none,** oso proposes a device that is not lent: the one that is on in the pane, else the one kept for the Flutter
  package of the session's directory. If there is neither, the answer is `Name a device`.
- **It answers once,** when the device is on or the ask has failed. The call is held while the person has not answered, and
  then for the boot, at most 180 s. The answer has the device's name, system and UDID, what it is lent for, whether oso
  turned it on and whether a window shows it.
- **Installing and starting the app stay with the agent's own shell,** for which the answer gives the UDID.

### The question

For a device that is off, from the session `fix-login`:

> fix-login asks for iPhone 17 (iOS 26.5), which is off. Turn it on, show it and lend it? Until you end the loan, it sees
> all the device shows: accounts signed in there and what you type there, also while its window is not shown. With A it also
> taps and types there as you, in password fields too, while its window is shown, and oso does not ask before each act.
> (y look, A look and act, d another device, n no)

- For one that is on it begins: `fix-login asks for iPhone 17 (iOS 26.5), which is on. Show it and lend it?`
- The names are cleaned. **No word of the agent's is in it,** as a reason it gives could mislead.
- **`d`** opens the list of `device-open`. Then the question comes again with the device chosen, or with the same one after
  `C-g`. So a yes is always to a device that the question names.
- **It waits as every question of an agent's does** ([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md)): it
  takes no key until the person goes to it with `C-c C-j`. One such question waits at a time, and another ask meanwhile is
  told to try later.
- **`C-g` puts it off,** and it goes on waiting. Only `n` refuses.
- If the window would cut the question, it is not asked, and the agent is told so.

### After the yes

oso looks again whether the agent is connected and the device is there and not lent. Then the loan begins, before the boot,
and the header says `lent` or `lent to act` from then on.

**A session's place** is its space, or, for a session in no space, the windows there are while spaces are off. With a space in
front, a session in no space is away, as one of another space is.

| Case | What happens |
|---|---|
| The session's place is in front | The device shows in the other window, by `device-open`'s rule, and the cursor stays |
| Its place is not in front | It shows beside the session there, and the session stays selected there. The echo area says where. The agent can look, and can act once the person goes there |
| A window shows the device already | It stays there |
| There is no room for a window | Nothing is turned on or lent, and both are told. It is no refusal |
| The device was on | It is shown and lent. oso does not count it as one that it turned on |
| The boot fails | The loan ends. The agent gets `It did not turn on`, without `simctl`'s words |
| 180 s pass, or the person ends the waiting with `C-g` | The loan ends, and the agent is told which it was. The device goes on turning on, as ADR 0357 has it |
| The agent leaves | Its question closes, or its loan ends |
| oso restarts | The question closes, or the loan ends. The buffer stays |

**The device stays on when the loan ends.** If oso turned it on, it asks before it shuts it down, when the buffer is killed
and once at quitting. The echo area says at the loan's end that the device is still on.

### What asks before each tool

The agent's own program may ask before it runs a tool, so one ask could take two answers, and each look one more. oso passes a
rule that lets these two run, on Claude Code and on opencode, in every session that it hosts. This is the check that remains:

- **`device_ask`: oso's own question, each time.** Only the person's key in the window answers it. No setting skips it, no
  answer to it is remembered for the next, and no orchestrator can answer it or ask for a worker. Before the yes oso only reads
  the list of devices.
- **`device_look`: the loan.** Without one the tool gives nothing. The loan is of one device to one connection, by an answer of
  the person's, to look or to act. oso looks at it as the look begins and again before the answer goes out. A look changes
  nothing, there are at most two a second, and each is a row in `*Device log*`.
- **`device_act` gets no such rule.** The agent's program asks before it as its mode says, and oso wants a loan to act.
- In plan mode Claude Code asks all the same, as it does for `session_report`. The person's own rules in their agent's program are
  not changed. How a rule of theirs that refuses goes together with oso's is measured before that step is accepted.

### After a refusal

- **A session that was refused gets no question again,** for no device, until the person lends it one by hand. The refusal is
  kept by session, as the session tools' are, and each connection proves whose it is. So a new connection, or a session that was
  stopped and resumed, is no new chance. Its asks are answered at once: `The person refused you a device. That is their
  decision; they can lend you one with M-x device-lend`.
- **A session has at most 5 questions an hour,** counted by session too. One that comes back after `d` is not counted.
  `device_ask` also counts among the 30 calls a minute of the session tools ([ADR 0178](0178-a-rate-limit-on-the-session-tools.md)).
- **Both are kept in memory only,** so a restart of oso forgets them, as it forgets the session tools' refusals.

### What an agent learns

- **It gets no list of devices.** Their names are the person's own words, and can name a client or a project.
- **`No free simulator has that name` is the one answer** for a name or a UDID that does not exist and for one that is lent to
  another agent, so the words do not tell the two apart.
- `Give the system or the UDID too` says that two free devices have that name.
- An agent that has a device already is told so before its name is looked at.
- **What is left:** a question that waits, or was refused, tells the agent that a free device has the name it gave. After an `n`
  it can try no further name, and before that at most 5 an hour. After a restart of oso a session that was refused can ask
  again. An agent can restart oso only with the person's yes, or where their configuration lets it
  ([ADR 0230](0230-agents-restart-oso-after-an-install.md)). An agent that may start sessions can have a new one ask, which is
  asked about by its own name. One with a shell can read the whole list with `simctl`, and boot a device.

### Who may ask, and what stays out

- **Each session that oso hosts,** its connection proven: an orchestrator, a worker, one in no space, on Claude Code or on
  opencode. An agent from outside oso cannot ask at first. The person can lend to it with `a`, as before.
- **An agent never** makes, erases, deletes or installs a device, shuts one down, or turns a loan to look into one to act.
- **Android's emulators are out at first.** oso does not start one yet ([ADR 0380](0380-an-android-emulator-in-the-device-pane.md)).
  *In since 2027-01-01,* see "Android's emulators" below.
- **The simulators of previews are out for good.** They are in a set of oso's own that the list does not read
  ([ADR 0360](0360-previews-beside-the-code.md)).
- `*Device log*` has a row for each ask, its answer, the boot and the end, with the session and the device.

### Steps

One pull request each:

1. This ADR.
2. In `oso-core`, a question of an agent's with keys of its own.
3. `device_ask` for a device that is on: the list, the question, the loan and the limits.
4. The boot after the yes, with its ends.
5. A session whose place is not in front: in another space, or in none while a space is in front.
6. The rules that let the two tools run unasked.

Tests use the fake `simctl`, the fake helper and hidden flows. After step 5 it is tried once on a real simulator made for it,
with the author's leave.

### Step 3, as built

- **Simulators alone,** also in the list that `d` opens. Since ADR 0380's step 3 oso's list has Android's emulators too, and
  they stay out as said above.
- **The question's label is withheld from agents,** as a draft's is ([ADR
  0248](0248-a-draft-in-a-terminal-sessions-input-box-asks-on-removal.md)). After `d` it names a device that the person chose, and
  every agent can read oso's `state` and `screen`. They say that an agent's question waits, and not what it asks.
- **The devices are listed again after the yes,** as the question may have waited for hours. One that went off or was lent
  meanwhile is not lent: `The device went off or was lent before the person answered: ask again`.
- **`C-g` in the list of `d`** brings the question back at once, about the same device. There `C-g` puts it off.
  A question that comes back so, or with the device chosen, takes no key for 500 ms and none before a frame showed it, so a key
  typed on does not answer it.
- **Until step 4** a simulator that is off is not asked about, and `d` lists only those that are on: `That simulator is off, and oso
  cannot turn it on for you yet`. The device kept for the Flutter package comes with that step too, as it is mostly one that is off.
- **Until step 5** a session whose space is not in front is refused before any question.
- An ask that is not answered yet, or that waits for a list, counts as an agent's question: another tool that asks is told to
  try again.

### Step 4, as built

- **`d` lists the simulators that are off too,** and the question says of each that it `is on`, `is turning on` or `is off. Turn it on,
  show it and lend it?`.
- **A yes to a device that the question called on does not turn it on.** If it went off meanwhile, nothing is lent and the agent
  asks again.
- **The agent is answered once the device is on.** `turned_on` is true only if oso turned it on.
- **The ends of a boot:** `It did not turn on`, with nothing of what `simctl` said; `It was not on after 180 s`; `The person stopped
  waiting for it`. The person reads the same in the echo area. If the loan ends otherwise meanwhile, as when its buffer is
  killed, the agent hears `The loan ended before the device was on`.
- **The kept simulator** is the one kept for the package of the directory the session runs in, by the rule of ADR 0343, so that
  worktrees share it. It is looked for only if the person trusts the session's project, for at most 5 s. A device kept that is
  no simulator, is gone or is lent is not proposed.
- **A question that would be cut** is told to the person too, in the echo area, as they can make room and the agent cannot. It takes
  at most half of the window it is about ([ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md)), so a small window that the device's was split off may be too low for it.
- **At the loan's end** the echo area adds, of a device that oso turned on and that is on: `It is still on: k in its window
  shuts it down`. That holds for a loan by hand too.

### Step 5, as built

- **The window** is chosen by `device-open`'s rule in the session's own place, from the window that shows the session, or else the
  one that a switch there would show first. The place is put in the frame for a visit, as for the channel's `open` ([ADR
  0292](0292-an-agents-open-and-run-go-to-its-sessions-space.md)), so the front, its cursor and what the person reads stay.
- **A device that a window in front shows already** stays there, also for a session elsewhere.
- **The echo area names the place** at the loan, `iPhone 17 is lent to session fix-login, in space NAME`, and at an end that comes while
  neither the place nor the device is in front: `The loan of iPhone 17 in space NAME ended: it did not turn on`. For a session in no
  space it says `in no space`.
- **The agent hears** `shown: false`, that `device_look` works, and that `device_act` works once the person goes there.
- **`C-g` with two boots,** one in front and one elsewhere, ends the wait and the loan of the one in front alone. With none in front it
  has no boot to end and does what it else does. A boot that waits behind another hears the stop at once.
- **Boots are still waited for one after another,** as before. If an agent's device boots elsewhere, one that the person opens
  counts as on only once that wait is over. It starts in the system's service all the same.

### Step 6, as built

- **On Claude Code** `--settings` allows `mcp__oso__device_ask` and `mcp__oso__device_look`, in a terminal and native, for each
  session that oso starts or resumes on macOS. **On opencode** the two are in oso's policies and in the plugin's list, as
  `session_report` is, and one test holds the two together. With `opencode_permissions = "own"` the person's own rules hold.
- **Measured on 2026-12-31,** with Claude Code 2.1.358 over its stream, with no account and a stand-in for the model:

| The rules | `device_ask` and `device_look` | `device_act` |
|---|---|---|
| None | each asks | asks |
| oso's | run unasked | asks |
| oso's, in plan mode | each asks | asks |
| oso's, in the mode that never asks | run | refused |
| oso's, and the person's that denies the two | refused: Claude is told that there is no such tool | asks |
| oso's, and the person's that asks for the two | each asks | asks |
| oso's, and the person's that denies all of oso's tools | refused | refused |

  The person's rules were tried in their own settings, and the first two also in the project's, with the same result. **So a rule of
  theirs always wins over oso's.** Not measured again: a session in a terminal and opencode, where `session_report` went by the same two
  ways (ADR 0352).

### Android's emulators

The author chose, on 2027-01-01, that an agent may ask for one too; the words of the question; and that each ask may have the SDK's emulator
list the devices' names before the person's yes, as `simctl` lists the simulators.

- **The question,** for one that is off:

  > fix-login asks for Pixel 9 (Android 16), which is off. Turn it on, show it and lend it? On, it takes about 5 GB of memory. Until you end
  > the loan, it sees all the device shows: accounts signed in there and what you type there, also while its window is not shown. With A it
  > also presses Home, Back and Recents and scrolls there as you, while its window is shown, and oso does not ask before each act. (y look, A
  > look and act, d another device, n no)

  For one that is on or turning on the sentence on memory is left out.
- **All rules above hold for both kinds,** and `d` lists both. The words to the agent say "device" in the place of "simulator": `No free
  device has that name`. A simulator and an emulator of one name are two devices of that name, also where the one's name is the other's ID.
- **With no name** oso proposes the one device that is on in the pane, of either kind, or the one kept for the Flutter package.
- **One kind whose list fails** does not keep the other from being asked about. If at the yes the list of the device's own kind fails, nothing
  is lent.
- **The answer** has `avd`, the device's own ID, where a simulator's has `udid`, and says how the agent finds the serial with the SDK's `adb`,
  which oso does not run.

### Tried once on a real simulator

On 2026-12-31, with the author's leave: one new iPhone 17 (iOS 26.5), made for it and deleted, oso hidden, and a script in the place of the
agent, whose session was in a space that was not in front.

- **As it should:** the question, with no boot before the yes. The device was on 19.9 s after the yes, though `C-g` was pressed in front
  meanwhile. What was in front stayed. An act was refused while the space was away. An app started by the UDID was seen. Once its
  space was in front the device was beside the session, live after 0.2 s. The words at the loan's end were right, and `k` shut it down.
- **The first look after the boot had a picture and an empty list of elements,** and the next one had 16. A look was usable 7.6 s after the
  device was on. An empty list now goes out as `no_elements`: `the device named nothing; if it only just turned on, look again in a
  moment`.
- **An act right after going to the space was refused with `Ask the person to show the device`,** though it was shown and live. By the code
  these words were also given while the device had not said yet whether it takes touches. An act now hears `The device is not ready yet; try
  again in a moment` for as long as a window shows the device, it is on, and its first frame or that word is still to come.
- **Not seen yet:** an act on a real device that an agent got by `device_ask`. The trials of ADR 0357, step 8, showed acts on one that was
  lent by hand.

## Changes to accepted ADRs

Each passage stays as written. What holds now follows it, each from the step that builds it.

- [ADR 0357](0357-a-device-pane.md), The whole, "A boot is always the person's command": or their yes to an agent's question.
  Opening a file or a project still boots nothing.
- ADR 0357, step 1, "**`C-g` while a device boots** ends only oso's waiting", and "The 180 s limit does the same": for a device an
  agent asked for, both also end the loan. And `C-g` ends the wait only for a device that a window in front shows (the author,
  2026-12-31). A boot elsewhere goes on to its end or to the 180 s, and the person ends it there. That holds for a boot that the
  person began too.
- ADR 0357, step 7, "**`a` in a device's buffer** (`device-lend`) asks, for a device that is live": a loan that an agent asked for
  begins at the yes, before the device is live.
- ADR 0357, step 7, "No agent can ask for a loan": an agent can, with `device_ask`. Only the person's answer makes one.
- ADR 0357, step 8, "The device's window must be shown, by the rule of the live picture", "else it is refused: `Ask the person to show the
  device`": one that a window shows and that is not ready yet has words of its own, as above.
- ADR 0357, step 7, "**What an agent cannot do:** touch, type, press, turn, boot, shut down, erase, install": it cannot boot
  without the person's yes. The rest holds.
- ADR 0357, step 7, "**One not lent gets one answer,**": the answer also names `device_ask`.
- ADR 0357, step 8, "`n`, `C-g` and every other key lend nothing": that holds for `a`'s question. In an agent's, `C-g` puts it off
  and `d` chooses another device.
- ADR 0357, step 8, "An agent cannot ask for either": it can ask for a first loan, and never for a larger one.
- ADR 0357, step 8, "**What an agent still cannot do:** boot", and in the outline of step 7, "An agent never boots, erases or
  installs": it never boots without the person's yes. The rest holds.
- [ADR 0352](0352-a-workers-report-checked-by-oso.md), section 8, "**`session_report`, and no other tool, runs unasked**":
  `device_ask` and `device_look` do too, in every session that oso hosts.

## Consequences

- The person gives one answer in place of up to five steps, and an agent can check its own work.
- An agent can put a question to the person that nobody waited for. The limits above hold that down.
- A device turned on for an agent takes 2 to 4 GB of memory until the person turns it off.
- An agent whose place is not in front can look and not act, so its work may stop until the person goes there.
- `security.md` says now what is decided, and which of its sentences go with which step. The person's guide changes with step 3.

## Alternatives considered

- **Showing the device beside what the person looks at,** also for another space: the agent could act at once, but the person's
  windows would change for work elsewhere.
- **oso shuts the device down when the agent leaves:** it frees the memory, but the app is gone before the person looks, and oso
  asks before each shutdown today.
- **Leaving the agent program's own questions as they are:** one ask could take two answers.
- **A refusal that holds for a minute,** as for the session tools: the agent could ask again at once.
- **A list of devices for agents:** it tells them the person's names for no need, as the person can choose with `d`.
- **An answer at the yes, before the boot:** the agent would ask again and again whether the device is on.
- **A tool that installs and starts the app:** oso would start a project's code on an agent's word.
