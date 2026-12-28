# 0358. A sound for what waits

- Status: Proposed; the points marked so are the author's, 2026-12-25; "A new wait sounds soon, as amended" (2026-12-28)
- Date: 2026-12-25

## Context

The author often misses that a session waits for them, and then it waits for hours. [ADR 0121](0121-agent-sessions-and-spaces.md)
tells it in the echo area, again and again until it is answered, and the header marks it. Both need oso in view. On macOS
nothing outside oso says it since the Dock's bounce was taken back: it was the same for every state, so it said nothing.

The author listened to tones and looked at a count on the Dock's icon and at banners, and chose a sound alone.

## Decision

1. **A sound for what waits, and nothing else** (the author): a session that needs input, or an agent's question. Done, failed and
   ready for review make none, and neither does a session oso does not host, as it cannot be answered here. No count on the
   Dock's icon and no banner (the author).
2. **It sounds until it is answered** (the author): 1 s after something begins to wait, then every 30 s with no limit, also while
   the person looks at it or writes the reply.
3. **One clock for all.** A new wait brings no sound forward, so a hundred make no more sounds than one. An agent's
   questions share it: no agent can make oso louder or faster than a single wait does.
4. **The sounds are oso's own, and one of six plays at random** (the author): short phrases of soft drops, about 2 s long and a
   little melodic. The first tone, two drops in 0.44 s, was heard as clean but too bare. The author picked the six of twelve by ear:
   `pairs`, `answer`, `calm`, `cradle`, `sigh` and `window`. The same one never plays twice in a row where two or more are chosen. All
   are equally loud, so that none stands out. oso computes them and keeps none on disk. No file is shipped or read, and no setting
   names one.
5. **Nobody there, no sound.** While the main display sleeps, or after 30 minutes with no input on the computer (the author),
   it stays silent, and looks again every 30 s.
6. **What it reads of the person's input is one number:** how many seconds ago the last input was, of any kind. Never which key,
   which device, where or in which app. oso posts, taps and listens to no event for it. The number is read only as a sound is due, is
   turned into a yes or a no on the thread that asked, and is not kept, logged or given to an agent.
7. **`notify-quiet`, `C-c a Q`, is the way out:** no sound for an hour, or as many minutes as the prefix argument says; again
   ends it. A new wait does not break it, and a restart does.
8. **During oso's own dictation it is silent.** A call in another app is not seen: that would take `unsafe` code or a new crate.
   The guide says so and names the key.
9. **Shipped off** (the author). `[sessions.notify]` takes `sound`, which is `"none"`, `"all"`, a name or a list of names, `volume` from 0 to 1 of the
   computer's own (0.2, the author), `repeat` in seconds, 30 at least or 0 for one sound only, and `most`, 0 for no limit. oso never changes the
   computer's volume.
10. **macOS only.** Elsewhere the settings are read and nothing plays; the window's urgency says it there.

## How

- `oso-platform`'s new module `sound` plays a WAV file's bytes through `NSSound`, and asks `CGDisplayIsAsleep` and
  `CGEventSourceSecondsSinceLastEventType`, the last of the hardware's own state. The bindings have safe functions for each, so
  oso has no `unsafe` for it. There is no new crate, only more features of three it has.
- `sessions/ringing.rs` is the clock, and `sessions/tone.rs` holds the phrases as tables of notes and picks the next from a random
  number it is given: both are pure. `app/sessions/watch/ringing.rs` carries them out.
- The system is asked on a thread of its own: two reads took from 0.1 to 8 ms on a busy Mac, and a frame has 8.
- The sound is made, played and dropped on a thread of its own: the first play in a process held its caller up for 301 ms
  when measured on 2026-12-25, and a frame has 8. The thread ends half a second after the sound's length, and never waits to be told that it
  ended. There is one at most: a sound due while it runs is skipped and counts as played. An exit or a restart does not wait for it.
- With nothing waiting, or no sound chosen, no timer runs and nothing is asked.
- `notify-quiet` and `notify-try`, which plays the next sound once, are `Person`: no agent makes a sound or silences one.
- A build with the `dev` feature plays nothing, counts what it would play, and does not ask the system, so no test makes a
  sound or depends on who is at the computer.

## Consequences

- What waits is heard from another app or across the room, and goes on until somebody answers or silences it.
- A rule wrong about a terminal's screen could ring for a wait that is none. The line in the echo area names the session, and
  `notify-quiet` stops the sound. Native sessions tell oso themselves.
- A Focus mode does not silence it; muting the computer does.

## A new wait sounds soon, as amended

Amended on 2026-12-28, the author's choice. With one clock for all, a question that came soon after another sound waited for the
next beat, up to `repeat` seconds, and could be answered or missed before it was heard. **Point 3 of 2026-12-25 is replaced:**

- What newly begins to wait sounds 1 s after it began, without waiting for `repeat`, but never sooner than 10 s after the last sound
  (the author).
- An agent's own question, one asked through oso's tools, brings a sound forward only if none of that kind did so in the last 30 s
  (the author). An agent can ask, take its question back and ask again, and could otherwise make oso sound every 10 s by itself.

What follows from it:

- One sound is for all that waits by then. Ten waits begun within a minute make six sounds or so, never more than one in 10 s.
- What waits on sounds again `repeat` seconds after the last sound, whatever that sound was for. `most` counts from the newest wait on, as
  before. With `repeat = 0` each new wait has one sound, and those that begin close together share it.
- A wait answered before its sound brings none forward for the others.
- What was held back (points 5, 7 and 8) is looked at again 30 s later, as before. A wait that is due only after that look is looked at as
  it is due, 10 s after the look at the earliest. So the system is asked at most once in 10 s, where point 5 had 30.

## Not chosen

- **One tone for every time:** the author asked for several, at random.
- **The system's own sounds by name:** people know them as other things, and a file of the system's is not oso's to ship.
- **A sound of the person's own from a file:** it would read and decode a file for no need so far.
- **Banners:** they would take a permission, and they show a session's name on a locked screen.
- **Knowing that the screen is locked:** there is no documented, safe way to ask. A locked display sleeps soon after.
