# 0360. Previews beside the code: SwiftUI and Compose

- Status: Accepted (the author, 2026-12-25); amended the same day, after the trials: oso draws SwiftUI itself; amended after two real projects, and on what draws (the author, 2026-12-26); amended on packages, what is left and kept, and the quick picture (the author, 2026-12-27); amended on dark mode (the author, 2026-12-29)
- Date: 2026-12-25

## Context

SwiftUI's `#Preview("name")` and Compose's `@Preview(name = "…")` show one view with a label. The author wants to see
them inside oso, beside the code, as the code changes, with one look for both languages.

What was tried on 2026-12-25 on a small sample: oso's Swift grammar and the Kotlin grammar of [ADR
0359](0359-kotlin.md) read every form of preview written for it. Both vendors' renderers drew a small sample:

- **Xcode has a tool that draws a named preview** and gives other programs a PNG, once the person allows it in Xcode's
  settings. A Mac preview came 3.0 s after an edit. Xcode asked again at the second start of the same program.
- **That permission is wide.** It covers all of the tool set, such as building and changing files, in every project
  open in that Xcode. No limit to a folder was found for this way of using it.
- **Google's `android` program draws Compose previews** on the Mac with no emulator, 1.9 to 3.0 s after an edit.

## Decision

What is marked (A) was chosen by the author on 2026-12-25, through the orchestrator. The rest is proposed.

- **Pictures first, for both languages;** a live SwiftUI preview in the device pane comes later, in an ADR of its own
  (A).
- **SwiftUI is drawn by oso itself,** not through Xcode's tool (A, after the trial). Another program could probably
  pass as the one the person allowed, and so have Xcode build and change files for it.
- **Compose is drawn by Google's `android` program,** which the person installs (A). oso downloads nothing.
- **A new picture comes after each of the person's saves, while the window shows** (A; narrowed by the author,
  2026-12-26). "When one is drawn" below says it for both languages.
- **Agents do not see previews.** The names stay in a file's outline, which is the file's own text.
- **No desktop Compose for now.**

### Finding previews

The definitions queries ([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)) get a kind
`preview`: Swift's `#Preview` and types that are a `PreviewProvider`, and Kotlin's functions with `@Preview`. It runs
nothing, so it works in a restricted project too. A name that is computed is not known, and the row then has the line
alone.

**Kotlin.** The list has a row for each `@Preview`, by its own name (the author, 2026-12-26), and `RET` goes to it.
Step 4 first landed with one row for each function.

- **One with no name of its own,** or a computed one, has the function's.
- **The function stays one definition,** of the kind `preview`, by its own name and from its head. So `imenu`, the motions
  and an agent's outline are as before; the `@Preview`s are marks beside the definitions, which only the list reads.
- **In the function,** the cursor on a `@Preview` chooses that one. Elsewhere in it, its chosen one stays, else its first
  is chosen.
- **`@Preview` counts, and Google's four annotations that stand for several previews** (the author, 2026-12-28):
  `@PreviewLightDark`, `@PreviewDynamicColors`, `@PreviewScreenSizes` and `@PreviewFontScale`, all also as a qualified name.
  Each of their previews is a row, as `ProfileCard · Light`, with one picture at a time.
  - The names of their previews are a table in oso, from version 1.7.6 of Google's library. `android` names its pictures by
    them. A row whose name no picture has says so.
  - Two of one name with one picture between them are the same preview, and both rows show it.
- **An annotation of the project's own** that has such annotations on it stands for their previews (the author, 2026-12-28).
  Each is a row, as with Google's, and `RET` goes to the function's annotation.
  - oso reads the file itself first, and the project's other `.kt` files only if a function has an annotation that can be
    the project's. It reads them once, on a thread, and keeps what it found in memory. After a save it reads that file
    again, and after `g` all.
  - This is done in a restricted project too, as a search is: oso reads text, writes nothing and runs nothing.
  - A name means what Kotlin takes it for: what the file imports by that name, else the file's package's, else that of
    a package imported whole. So a project's own `PreviewLightDark` is its own. If two files define the same name in one
    package, it stands for nothing.
  - The limits: 20,000 `.kt` files, 200 of them parsed, 5 seconds, and 1,000 annotation classes with 5,000 annotations
    kept, half as many classes of one file; the window says so where one of these is met. A file over 1 MiB is not read.
    An annotation that is more than 8 deep, has more than 50 previews or takes too many steps stands for nothing.
- **An annotation from a library** is known by its pictures alone (the author, 2026-12-28), as oso reads no library. The
  function has one row by its name, `ProfileCard · @BrandPreviews`. Once the function is drawn, that row gives way to one
  for each picture that no `@Preview` in the project accounts for, as `ProfileCard · Small`, sorted by name.
  - So the names are not known before the first drawing, and never in a restricted project. The author knows that. If it
    turns out to be a nuisance, oso will look in Gradle's cache.
  - It counts as one if the project's files do not define it, it is not one of Google's four, and its name has `Preview`
    in it. Another name is missed. One that stands for no preview loses its row at the drawing, if the function has others.
  - An annotation of the project's own that has a library's on it has such a row too, beside those of its own previews.
  - Its rows come after the function's others. If a function has several, the first has the rows of all. Up to 50 are listed.
  - A picture that may be that of the function's own `@Preview`, as one of the same name, gets no row.
  - The names are of the function that was drawn, not of another of its name, as a class's method. Of two of one name that
    are in no class, `android` cannot be asked for one: they keep their row, and it says so.
  - The names last as long as the list. A drawing makes them anew.
- The cursor on a preview's annotations chooses it, in Swift too.

### The window

`M-x preview-open` shows the file's previews in the other window: the list, and the chosen one's picture. The
selection stays in the code. The chosen preview is the one the cursor is in, else the last one.

| Command | Key in the buffer | What it does |
|---|---|---|
| `preview-open` | – | Show this file's previews and draw one |
| `preview-next`, `preview-previous` | `n`, `p` | Another preview |
| `preview-visit` | `RET` | Go to it in the code |
| `preview-refresh` | `g` | Draw it again |
| `preview-dark` | `d` | Dark mode, or light mode again |
| `preview-iphone` | `i` | The iPhone's look, or the Mac's again |
| `preview-text-size` | `t` | The largest text on the iPhone, or the usual size again |
| `preview-landscape` | `l` | An iPad in landscape, or in portrait again |
| `preview-model` | `m` | Pick another iPhone, or an iPad |
| `preview-whole-screen` | `z` | The whole screen a small view stands on, or the view alone |
| `preview-save-picture` | `s` | Save the PNG |
| `quit-window` | `q` | Close the window |

All are `Person`.

- **The list is above the picture,** at every width (A, 2026-12-25).
- **While a new picture is drawn, the old one is fainter,** at 40% of its strength, and marked `old` (A). It gets
  fainter only once drawing has lasted 300 ms, so that a quick one does not blink.
- **After a failed build** the first error takes the picture's place. The old picture is not shown beside it as if it
  were new. A SwiftUI picture made from the edited file alone is the exception: see "After an edit".
- **A small view is cut to its own size** (the author, 2026-12-26). A key shows the whole screen, and the same key goes
  back. On the Mac that is the page of 800 × 600 points that a view is offered. The drawing program writes both pictures in
  one start. The key holds for the whole list. `android` draws a Compose preview at its own size, and nothing larger.
- **`d` shows the list's SwiftUI previews in dark mode,** one picture in the other's place, and `d` again the light ones (the
  author, 2026-12-29).
  - The same start of the drawing program writes the dark pictures too, after the light ones, so the key draws nothing
    (the author, 2026-12-29). On a small sample both dark ones took 0.16 s after the light ones.
  - A preview that sets its own look, as with `.preferredColorScheme(.light)`, keeps it: its two pictures are the same.
  - What comes after the first picture, the light view alone, has 2 s. If the preview crashes or hangs there, that picture
    stays, and oso says what there is no picture of.
- **For Compose `d` draws nothing and names the annotation to write,** `@PreviewLightDark` (the author, 2026-12-29).
  `android` has no option for the look: it draws what the code says, also for the text size and the device.
- **The chosen preview does not change while its row is missing for a moment,** as while a bracket is open. It gives way
  once the file is saved without it.

- **A picture older than the files says so,** where nothing draws it again by itself: it is at 40% too, and marked
  `old: the code changed · g draws it`.

The author chose the two marked (A) from drawings. The delay, the failed build and the missing row are the
orchestrator's and the worker's.

**Step 3 landed the list alone.** Until step 6, SwiftUI's previews were listed and not drawn. **The picture half came with step 5,** the first that draws: the picture, its old state, the error,
`preview-refresh` and `preview-save-picture`. Nothing could use them before. There is one list, of the file
`preview-open` was last run in.

### Drawing

**A SwiftUI preview is drawn on the Mac** (the author, 2026-12-26). It is drawn in a simulator only when the person asks for
the iPhone's look, or when the app does not build for the Mac. Both use the project's own build and give the compiler a
changed copy of the one file, so the file itself stays as it is:

- **On the Mac:** a process with no window draws the view and ends.
- **In a simulator:** the app's copy shows the view there, with no window on the Mac, writes the picture and ends.

Both drew all 29 previews of a real sample app on 2026-12-26. Two of them, a shop, show only that they wait for the App
Store. "SwiftUI's drawing" below says what each starts and writes.

**When one is drawn,** in both languages (the author, 2026-12-26):

- **Only the person's own act draws:** `preview-open`, a preview they choose that was not drawn since the last change,
  their own save, and `g`. A choice rests for 300 ms first, so that `n n n` draws one.
- **What an agent changes, or what changes on disk, draws nothing by itself.** Else code an agent wrote would run with
  no act of the person's. The picture is then old, and `g` draws it. oso sees this for the list's file, and for the
  project's other files as they are saved in oso.
- **A build takes the project as it is on disk,** so the person's next drawing runs what an agent wrote before it.
- **oso asks before a project's first drawing,** once for each project and run of oso. The answer is held in memory only.
  Without a `y`, only `preview-open` and `g` ask again.

**How:**

- **In a trusted project only,** checked at the command and before each start. Drawing builds and runs the project's
  code.
- **Opening a file draws nothing.** A hidden window draws nothing.
- One drawing at a time; a save meanwhile makes one more afterwards. The build that checks a picture ("After an edit")
  is part of its drawing: a save waits for it too (until step 6c landed, this ADR said that a save ends it). `C-g` ends
  it. After three failures in a row, none until `g`.
- Processes start through `oso-platform::process`, off the UI thread, with no shell. `android` always gets
  `--no-metrics`.
- **oso changes no file of the project.** The build tools write their usual build directories.
- The view helper decodes the picture ([ADR 0231](0231-images-and-pdfs.md)), with a size limit.
- What is missing is named with the command that repairs it. oso never runs that command.

### SwiftUI's drawing (steps 6 and 7)

Tried on 2026-12-25 on a sample app with images, a colour, a font, texts in two languages and a local package, and on
2026-12-26 on a real one with 29 previews. The author accepted this section on 2026-12-25 and its changes on 2026-12-26.

**How it works**

1. The compiler gets a changed copy of the saved file through a file overlay. In the copy each
   `#Preview` is a function in the same place and on the same lines, which gives the preview with a number. So errors
   keep the person's own lines, and a preview inside `#if os(iOS)` is only in the iOS build.
2. `xcodebuild` builds the app into a directory of oso's own, for Debug.
3. oso copies the built app and puts its **drawing program** in the place of the app's own. So the app's images, fonts
   and texts are found, and its start code does not run. The program loads the app's code, draws one preview, writes a
   PNG and ends.
4. For iOS the copy gets a bundle ID of its own and is started in a simulator.

**What was measured** on the small sample (low priority, on a busy machine)

| | Mac | iOS |
|---|---|---|
| First build | 14.1 s | 32.4 s |
| First build with the changed copy | 7.1 s | 4.9 s |
| **Edit to picture,** three times | **4.5, 1.9, 2.0 s** | not timed as one run |
| Build done to picture | about 0.25 s | about 1 s |
| Start of a new simulator | – | 21.9 s |

- **On the real app,** one preview took about 1.7 s and 150 to 300 MB on the Mac. In a simulator it took about 4 s, after
  38 s to start the simulator and install the app.
- **A compile error names the person's own file, line and column.** The same one can come up to three times. oso shows
  the first.
- **A crash in a preview** ends the drawing program alone. Its last lines are shown.

**After an edit** (the author, 2026-12-26)

1. oso calls the compiler for the edited file and then the linker, with the commands of the last whole build. The picture
   always shows at once, marked `being checked` (the author, 2026-12-27).
2. `xcodebuild` runs behind it. If its picture differs, it takes the first one's place. If it fails, the picture goes to
   40% of its strength and the error shows with its file and line.

A save while `xcodebuild` checks waits for its end, and then begins at 1. It does not stop it: after a stopped build the
quick way would be closed for the next one.

- **`C-g` while the picture is checked** ends `xcodebuild`, and the mark becomes `not checked · g draws it` (the author,
  2026-12-27).
- **`g` waits for `xcodebuild` alone** (the author, 2026-12-27): it is what a person presses when a picture looks wrong.
- **Pictures with the same bytes:** only the mark goes.

A file can compile alone while the whole app no longer builds, so the second build is never left out. The first drawing in
a project waits for `xcodebuild`, and so does one after another file changed.

**An error or a crash of the quick way is not shown:** oso waits for `xcodebuild`, whose answer counts (the author,
2026-12-27). Until then this ADR showed the edited file's own error at once. The quick way can be wrong: after an edit to
the stored fields of a type, other files still use the old layout, and in a trial that crashed the program. A wrong picture
can therefore stand there, marked, until `xcodebuild`'s comes.

**What the quick way needs, and shares with `xcodebuild`**

- **It is open only if** the last whole build in this run of oso went well and no other file of it changed since, by size and
  time. A new file, or a changed image or setting, is not seen: until `xcodebuild`'s picture comes, the marked one can be
  wrong for that reason too.
- **It can stay closed after a restart of oso** until Xcode links again: Xcode's log leaves out what had nothing to do, and
  oso takes the commands from there.
- **A quick compile that fails leaves `xcodebuild` to draw,** and nothing is said of it.
- **It writes to a folder of its own,** so that `xcodebuild` finds its files as it left them. **The one exception is the
  compiler's module caches:** they are `xcodebuild`'s, and the compiler may add to them.
- The question to the compiler, the compile and the links have 20 s together.
- **A package's framework** is loaded by the app from the build's folder, by its full path. So the drawing program loads the
  quick one first, and the app's then takes it by its name. It draws nothing if the build's own was loaded too, as that would
  be a picture of the old code. Tried on 2026-12-28 with a small command-line program, and in two apps drawn hidden: each
  first picture showed the edit, to the package's file in both. The loader's variable for it, `DYLD_FRAMEWORK_PATH`, is
  not used: oso passes none of those to a child ([ADR 0047](0047-process-spawning-and-restart-handoff.md)).

From an edit to its picture on the real app, six times each, in turn, the median and the range:

| File | `xcodebuild` | The compiler called directly |
|---|---|---|
| Of the app | 3.2 s (3.0 to 3.3) | 1.4 s (1.4 to 1.4) |
| Of a package | 8.5 s (6.7 to 15.3) | 2.0 s (1.5 to 2.4) |

In the changed copies the `#Preview` blocks are empty, so that the compiler does not expand their macros again.

**A save during a build**

Xcode compiles the changed copy, but knows the file by its own time. So a save after oso made the copy and before Xcode
looked at the file was never compiled: the next builds took the file for done, and the old picture stayed until the file
was saved once more. On a sample app this was so in 6 of 6 tries, and for saves up to at least 3 s into a build.

Now oso reads the files with previews again when a build ends, however it ended. If one is not as the build had it, the
next build gets a flag for the compiler with another number, `-DOSO_PREVIEWS_<number>`, and Xcode compiles all files
again. A note in the build folder holds the number. It is written before the build, so that an oso that ended during one
is no different, and without the note the next number is far above all before it.

- **A number that was left is never used again.** After a stopped build Xcode took a file for done under an option it had
  before, in 4 of 4 tries. So a build that did not end by itself always leaves its number: after a stop, lost trust, the time
  limit or a signal. One that failed with an exit code keeps it if no file changed, or each mended error would cost a
  whole build.
- **It costs a longer build after such a save:** 67 files and not 19, in 17 to 32 s and not 11 to 13 s. These are single
  runs on a busy machine. Most such saves need not have cost it, as Xcode looks early. But what `xcodebuild` prints does
  not say which files it has looked at, so oso judges at the end.
- **It costs no space to speak of:** under 1 MB for each number, over eight in a row. Another name for the
  overlay makes Xcode compile all as well, but it left 34 to 40 MB for good each time, mostly module caches.
- **The flag comes beside those of the project** and of its packages, which stay: tried with settings in the project and
  in a `Package.swift`.
- **A build folder is for one project, one scheme and one device,** the Mac or the iPhone, always for Debug. Whoever builds holds the folder's
  lock from before the number is read until after it is written, so two osos never have the same one.

**What is not known**

- **A project with packages from the network.** One with a package from a `file:` address was built.
- **What else macOS may save for a previewed app** through services of its own, such as window state, web data and recent
  documents.
- **Memory,** for the build and for the simulator.

**The picture**

- **Colours are sRGB, 8 bits.** On iOS the drawing gave Display P3 with 16 bits. The view helper reads a PNG's numbers
  and not its colour profile, so such a picture would look dull. The drawing program therefore converts it before it
  writes the file. Tried afterwards on the trial's pictures: two colours then had the same numbers as in the
  simulator's own screenshot.
- **It is drawn at the scale of the display that shows it.** On the Mac this needs a window object that says the scale
  and is never shown. `CARenderer` draws its layers into a texture. Two other ways lose things: `ImageRenderer` cannot
  draw a text field, and `cacheDisplay` loses sidebars, tab bars and the colours made by `colorMultiply`.
- **It is in the project's development language,** unless the preview sets a locale. So it is the same on every Mac.

**When the person is asked**

- **Before the first drawing in a project,** once for each run of oso: the question names the scheme and says that oso builds the project
  and runs its code, and that Xcode fetches packages the project names and does not have yet. The project must be
  trusted. Here a project is a folder with an Xcode project, the nearest one from the file up to the project's root.
- **With several schemes, oso asks which** in the same step, once for each run of oso (the author, 2026-12-27): the one that
  `swift-bind-xcode` was given comes first, and nothing is kept on disk. It asks so too where no scheme has a file, as
  Xcode makes schemes that have none. A scheme that gives no app with the preview is forgotten, and `g` asks for another.
- **A Swift package with no Xcode project is listed, not drawn yet,** and the window says why (the author, 2026-12-27).
- **Xcode may fetch the project's packages** (the author, 2026-12-27), into oso's build directory, in the versions of the
  project's `Package.resolved`. `-disableAutomaticPackageResolution` keeps a drawing from changing those. Without that file,
  or with one that no longer fits, the build fails, and oso says to build the project in Xcode once.
- **Before oso makes its simulator,** once: the question names the device and the iOS version, and says that it takes
  about 2 GB. oso downloads no runtime. If none fits, it says so. If the person did something else since the drawing
  began, no question opens, and `g` asks. If another iOS is the newest by the time of the `y`, oso asks again.

**What oso runs and writes**

- `/usr/bin/xcrun`, with `xcodebuild`, `swiftc`, `codesign` and `simctl`, with no shell and with the base variables and
  `DEVELOPER_DIR`. `codesign` signs the copy for this Mac alone (`-`), with no identity and no keychain,
  and with no entitlements: the preview of an app that is sandboxed itself draws outside its sandbox, with the person's
  rights (accepted by the author, 2026-12-27).
- **macOS keeps the settings of a previewed app** in the person's `~/Library/Preferences`, in one file named after the copy's
  ID, `<the app's ID>.oso-preview.plist`, although the copy has an empty home folder. oso does not delete it (accepted by
  the author, 2026-12-27). The settings of the real app are in another file.
- **The drawing program comes with oso as source** and is compiled once for each Xcode version. The last two are kept (the
  author, 2026-12-27). The iPhone has a program of its own, and its last two are kept too.
- **The compiler's sandbox for macros stays on.** The trial had to turn it off, as a sandbox was around its whole build.
  So oso puts none around the build: it is the build the person would start.
- **oso writes only in its own state directory,** `previews/`: one build directory for each project, the changed copy,
  the app's copy and the picture. `xcodebuild` also writes in the system's temp directory and in Xcode's caches, and an
  empty workspace into a project that has none, as Xcode does.
- A build directory not used for 14 days is deleted, and at most 10 are kept: the one unused for longest goes first, and one
  in use never does (the author, 2026-12-27). oso looks 30 s after its start, so as not to slow that down, and after a drawing. The sample's was 0.2 GB.

**How the processes end**

- `C-g`, a closed window, a project that is no longer trusted and oso's exit end a build and a drawing.
- **Ending the build's process group is not enough:** its build service, the compilers and `ibtoold` each lead a group of
  their own. So oso looks at the build's children and theirs four times a second, and knows each by its number and its
  start. It proves both again just before each signal, and never goes by a name, as the person's own Xcode runs the same.
- `xcodebuild` gets `SIGINT` first. 1 s later all that still runs gets `SIGTERM`, and 5 s after that `SIGKILL`. At oso's exit
  `SIGINT` and `SIGTERM` go out at once and nothing is waited for.
- **What a build that ended by itself left running is ended too,** all of it (the author, 2026-12-27): also a server that a
  build step started on purpose. The person's own builds in Xcode are not touched.
- One that lost its parent between two looks is not known, and stays.
- Limits: 10 minutes for a build and 10 s for a drawing.
- In the simulator the drawing is no child of oso. oso ends it with `simctl terminate`, by the device's UDID and the
  copy's bundle ID.

**The simulator**

- **One for each iPhone or iPad that the person picked, in a device set of oso's own** in its state directory. Every call for one
  names that set, so the person's simulators are never touched, and the device pane ([ADR 0357](0357-a-device-pane.md)) does
  not list them.
- **Without a pick it is the plain iPhone of the newest iOS that is installed,** as an iPhone 17 (the author, 2026-12-29).
  It stays that one until it is deleted, also if a newer iOS is installed. If its own iOS is gone, the
  next question is for a new one, which takes its place.
- **`i` shows the list's SwiftUI previews as on the iPhone,** and `i` again as on the Mac. An app that does not build for the
  Mac goes to the simulator by itself, after the one question (the author, 2026-12-29).
  - The Mac's and the iPhone's pictures are kept apart, so going back draws nothing if the code is the same.
  - For an app that does not build for the Mac, `i` says so and changes nothing. oso remembers it until it ends.
- **`m` lists the iPhones of the newest iOS that is installed,** by their number, the highest first and those with none
  last, and shows the previews on the one that is picked, also from the Mac's look. The row below the list names it, as `iPhone 17e`.
  - Each has a simulator of its own, made after the same question, and is kept until `preview-delete-simulator`, which deletes
    all. The list says `made` beside those that are there. One that oso already has of that model is used, also on an older
    iOS.
  - **Only one is on at a time.** Picking another turns the first off, once the person has agreed to the new one.
  - Each keeps its own pictures. The pick holds for the list that is shown; another list begins with the plain iPhone.
- **iPads are in that list too,** after the iPhones (the author, 2026-12-30), in the order that `simctl` gives, as their names
  have no number to sort by. One that differs from another in its memory alone, marked `(16GB)`, is left out.
  - **A list begins with an iPad in portrait, and `l` shows it in landscape** and in portrait again (the author, 2026-12-30).
    Each way has its own pictures. As `t` does, `l` holds for the list that is shown, so for every iPad picked in it. An iPhone
    stays in portrait, and `l` says so.
  - Landscape matters there, as a view with a list at its side may hide the list in portrait.
  - `simctl` has no command that turns a device. `devicectl`, which turns the device pane's, has no option for a device
    set, by its help. So the drawing program asks the system for the orientation, which turned the iPad (A16) in every trial
    on 2026-12-30.
  - If it does not get it within 1.5 s, which was not seen yet, it lays the view out in a window of the turned size. Both size
    classes of an iPad are regular either way, so that is the same layout, but the free room at the edges is the other
    orientation's. In a trial that did so on purpose the picture was the same to the pixel.
  - An app says in its `UIDeviceFamily` what it is for. One that is not for the iPad is not drawn on one, where it would
    show in a window as small as an iPhone's. One that is for the iPad alone names `m`.
- **`t` shows the iPhone's previews with the largest text size that iOS has,** and `t` again with the usual one.
  - Each preview is drawn once at each size, with its four pictures, and both are kept. The same start does not draw the
    large ones too, as every save would then wait for four pictures more.
  - oso sets the simulator's own setting with `simctl ui`, so the app sees what it would on an iPhone set that way. The
    simulator keeps it, so oso sets it before its first drawing after each start and whenever the other size is wanted. If
    that fails, nothing is drawn: a picture of the wrong size would not say so.
  - Tried once in a real simulator, on 2026-12-30: all texts grew but the one that sets its own size. After a restart the
    simulator still had the largest size, and oso set the usual one: the picture was the first one again, byte for byte.
  - A preview that sets its own size, as with `.dynamicTypeSize`, keeps it.
  - With the Mac's look `t` draws nothing and names `i`, as a text ignores the setting there. For Compose it names the
    annotation, `@PreviewFontScale`.
- **One oso at a time uses it** (the author, 2026-12-29). Every oso of a person shares the state directory, and so the
  simulator. The one that uses it holds a lock, from before the start until after the shutdown. Another says that it is
  in use, and starts, shuts down and deletes nothing. A crash lets go of the lock.
- **It starts at the first iOS drawing,** never at `preview-open` alone or for a Mac preview, and with no window. It turns
  on while the app is built, and the window says so if the build is done first.
- **It is shut down** 10 minutes after the last drawing, when the last preview window closes, and at oso's exit. After a
  crash, oso's next start shuts it down.
- `M-x preview-delete-simulator` (`Person`) deletes all of them, after a question, and shuts down the one that is on first.
- **Traces stay outside:** the runtime's "last used" time, which all device sets share, and a folder of the simulator's logs
  in `~/Library/Logs/CoreSimulator`, named by its UDID. oso does not delete them.

**The picture in the simulator** (step 7b)

- **`simctl` does not say how the program ended:** it gives 0 for a crash too, and not all that was written. So the program
  writes its errors to a file in oso's folder, and what counts is whether the picture is there.
- **A small view is measured and drawn without the safe area,** the room at the screen's top and bottom. In a first trial
  on 2026-12-29 that room, 96 points, stayed blank in each small picture; in a later one it was gone. The whole screen
  keeps it.
- **A picture is taken when the view is at rest,** on an iPhone and an iPad alike: five looks in a row, 0.1 s apart, found what the one before them did, with
  the app's animations off. A look that comes late counts for none, and the screen has to have shown six frames
  meanwhile, so that a busy Mac makes it wait longer.
  - Two equal looks were too few. In the first trial the glass of a tab bar was half light in the dark picture. In the one of
    2026-12-30, on a busy Mac, 4 of an iPad's pictures had ragged edges or a bar in the light look, and all of an iPhone's were
    right.
  - No public sign was found that says when the system has drawn its glass. The numbers are guesses, tried in a second trial on
    2026-12-30: 10 starts with an iPhone 17 and an iPad (A16), each with a light and a dark picture, which went on looking for
    3 s after each.
    - Of the iPad's 14 pictures 13 did not change any more. In one, the dark one of a list in landscape on a busy Mac, 16 bytes
      changed 1.4 s after it and changed back 0.2 s later.
    - None of the iPhone's 6 changed. By two equal looks one that counts would have, by too little to see, so the iPhone has the
      same rule.
    - In the iPad's dark list 30 of 188 views never got the dark look, however long it waited: 5 of the list's cells with what is
      in them. Nothing light was seen in the picture.
    - Two of the starts do not count, as the Mac was not calm: each simulator's first. An iPad in portrait on a calm Mac was
      so not answered there. It was right in a third trial on the same day.
  - **A known fault: at rest is not always right.** In landscape and in the light look, a list at the side of an iPad shows a
    grey strip, 48 pixels high, at its lower edge and too strong a shadow under it. It was so in all three trials, and waiting
    does not change it. In portrait it is right. In the dark look it could not be seen, as shadow and ground are both black.
    - The third trial, with an iPad (A16), made the view only after the iPad had turned, and once gave the window the size of
      landscape with no turn. The strip was there each time, the same to the pixel. So it comes with the size, not with the turn.
    - The cause is not known. It may lie in how the picture is taken, as none was compared with the simulator's own screen.
    - oso names the fault and does not mend it (the author, 2026-12-30).
  - One that is not at rest after 2 s is taken as it is, and the window says that it was still changing. A view that never rests, as
    one with a clock, is always so.
- What comes after the first picture has 7 s here, and a drawing 15 s in all.
- **After an edit the file is built alone first,** as on the Mac.

**Measured with this code on 2026-12-29,** once and with a small app, on a busy machine:

- 35 s to the first picture, with the simulator's making, its first start (about 22 s) and the first build in it.
- 5 s for another preview, of which 2.3 s are the program with its four pictures.
- 4.4 and 4.0 s from an edit to its quick picture, and 9.6 and 11.1 s until the whole build had shown that it was right.
- 14.5 s after the simulator was off. Its later start took about 6 s of it.
- 5.3 s for a program that hangs in dark mode. As with one that crashes there, its light pictures were kept.
- 2.0 GB of disk. The memory was not measured.

**Measured on 2026-12-30,** once and with the same small app, on a busy machine, with one simulator on at a time:

- 54 and 41 s to the first picture of an iPhone 17 and a 17e, each with its simulator's making.
- 19 s for the first iPhone's preview again after another device was on. 5 s for the other size of a preview's text.
- 2.4 and 4.0 GB of memory while an iPhone's simulator was on.

### Compose's drawing (step 5)

Tried on 2026-12-26 on a real sample project: 14 of its 15 previews were drawn. The 15th asks for a ViewModel that only
the running app can make.

**What oso starts:** one program, in the folder of the file's Gradle build, with no shell:

```
android --no-metrics preview render --daemon --format json --fqn FUNCTION --output FOLDER MODULE --
    -Dorg.gradle.daemon.registry.base=REGISTER -Dorg.gradle.daemon.idletimeout=600000 -Pandroid.builder.sdkDownload=false
```

- **The program** is `android` on `PATH`, never one in the project. Without it, oso says where it comes from.
- **The build** is the nearest folder above the file with a `settings.gradle`, and the module the nearest with a
  `build.gradle`, both in the trusted project. **The function** is named by its package and its file's class. Each part
  must be a plain name, so that none reads as an option. A preview in a class or an object is not drawn.
- **It fetches what is missing,** such as the project's libraries and its own renderer: 426 MB for the sample's first
  drawing. The question says so. **No part of the Android SDK is fetched:** with the last option the build names the part
  that is missing. Without the option the plugin asked `dl.google.com` 8 times; with it, not once.
- **One run draws all the `@Preview`s of the function.** `android` gives them in no order of the code. oso tells each by its
  name, or as the only one left. It guesses none: where two cannot be told apart, it says to give each its own name.
- **It has 10 minutes,** and 4 MiB of what it writes is read. `C-g`, a closed window, lost trust and oso's exit end its
  group. Stopped at three points of a build, all of it had gone within 3 s, and the next drawing was right.
- **The pictures** go to a folder of oso's in its state directory, a new one for each drawing. One goes with its last
  picture, and all go at oso's exit. Gradle, as it ends, writes an empty register there again, which the next oso's first
  drawing removes.

**What waits, and how it ends**

- **Each preview is judged by its own `issues` in the program's answer,** never by the exit code. One that fails makes the
  whole run fail and leaves a picture of 1 × 1 pixel, which oso does not show.
- **The picture's path comes from the answer,** as a preview's own name can be part of the file's name.
- **The programs that wait for the next drawing** (Gradle, Kotlin's compiler and the renderer) hold about 3.7 GB. oso ends
  them 5 minutes after the last preview is hidden (the author, 2026-12-26), and at its exit. The next drawing then takes
  about 27 s instead of 7.
- **They belong to a Gradle of oso's own,** and oso ends only what it can prove it started (the author, 2026-12-26).
- **Gradle** writes a log named by its process ID in REGISTER, a private folder of this oso alone. The process with that
  ID is that Gradle if it started before the log was made. Kotlin's compiler is its child and goes with its group.
- **The renderer** is one for all of the person's `android`s, and a file of `android`'s names it. It is oso's if it is in the
  process group of a drawing of oso's and started while that ran. `android preview release` would end one that is not, so
  oso does not use it. One of oso's that the person's own `android` also uses does end, and that starts another.
- **Else they end by themselves,** Gradle and the renderer after 10 idle minutes, also after a crash of oso.

### Steps

| # | What | Needs |
|---|---|---|
| 1 | This ADR | |
| 2 | The finder for Swift | |
| 3 | The window | 2 |
| 4 | The finder for Kotlin | step 3 of ADR 0359 |
| 5 | Compose pictures | 3 and 4; the rest of its section here |
| 6 | SwiftUI pictures, on the Mac | 3 |
| 7a | oso's own simulator: made, started, shut down and deleted | 6 |
| 7b | SwiftUI pictures in it, and `i` | 7a |
| 8a | Dark mode for SwiftUI on the Mac | 6 |
| 8b1 | Text size for SwiftUI, on the iPhone: on the Mac a text ignores its size setting | 7b |
| 8b2 | Another iPhone than the plain one | 8b1 |
| 8b3 | iPads, in portrait and landscape | 8b2 |

Step 5 and steps 6 and 7 do not wait for each other. Step 8 was one step, and was divided when it came before step 7 (the
author, 2026-12-29).

## Changes to accepted ADRs

- [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): a preview counts as a definition
  for `imenu`, `C-M-a`, `C-M-e` and `C-M-h`.
- [ADR 0350](0350-code-outlines-and-symbol-places-for-agents.md): the outline names previews.
- [ADR 0357](0357-a-device-pane.md): "oso never erases, creates or deletes a device" is about the person's devices.

## Consequences

- Compose rests on a vendor's tool, which can change with any release.
- For SwiftUI, oso holds no permission in Xcode, and Xcode need not be open. In return oso has to get a real
  project's build, images and fonts right by itself.
- A SwiftUI picture may differ from the one in Xcode.
- A picture is as late as the build: seconds, not at each key.
- If oso crashes, Compose's waiting programs go on for up to 10 idle minutes.

## Alternatives considered

- **SwiftUI through Xcode's own tool,** with a small helper program that holds the permission: the least work, and the
  same picture as Xcode's. The helper makes the gap smaller but does not close it. An agent kept in a sandbox could
  get work done outside it. Not taken (A).
- **A live preview at once,** in a small app of oso's own in the simulator: about twice the work, and it waits for the
  device pane.
- **Fetching the Compose renderer's files:** oso would download and keep up with them.
- **A plugin or a test target in the project:** it changes the person's project.
- **A language server for the names:** the grammars know them, also in a restricted project.
