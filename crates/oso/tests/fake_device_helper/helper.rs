//! oso's fake device helper, for tests only (ADR 0357, steps 2 to 8): it speaks the device
//! helper's protocol over its descriptor 3, with a made-up picture, and reaches no simulator. A
//! binary of dev builds only, so it never ships (`just release-safety`).
//!
//! Must not depend on: a framework of Apple's, or oso's side of the protocol's life.
//!
//! What it does is the word in the file `device-does` beside it, looked at again and again:
//!
//! - `red` and `blue`: an upright picture of that colour, one frame. `turned`: a green one that
//!   lies on its side.
//! - `moves`: a frame of another grey each time.
//! - `no-touch`: as `red`, of a device that takes no touches. All others take them.
//! - `touch-late`: as `red`, and it does not say whether it takes touches.
//! - `off`, `missing`: it says so, and waits for its end. `dies`: it ends at once. `dies-once`: the
//!   first helper does, and those after it are as with `red`.
//! - `never-done`: as `red`, and it says of no key that it is done with it.
//!
//! What a search of the screen finds is in the file `device-elements`, looked at again and again too
//! (step 5): the number of things, four in a row, and then what holds of them: `field N`, `cut`, `moves`.
//! Or `waits`, until it says otherwise, or `missing`, `silent` or `busy`. With no such file there is
//! nothing to press. `device-still` says of the look before a tap `gone`, `silent` or `waits`; with no such
//! file the thing is still there. `device-searched` gets a line for each search, look and leave.
//!
//! What an agent's look finds is in the file `device-names` (step 7), a thing a line: `button Sign in`,
//! `field Name` or `password`, one below the other. Or `waits`, or `stopped`, as for the person's own
//! search. With no such file there is nothing. `device-searched` gets `names` and `leave names`,
//! and `look name N` for the look before an agent's act (step 8), of which `device-name-still` says what
//! `device-still` does of the person's.
//!
//! A text of an agent's (step 8) is typed at once, each key a line in `device-touched`. The file
//! `device-typing` says otherwise: `no-focus`, `no-english`, `partly`, or `waits`, until oso stops it, which
//! `device-searched` gets as `stop typing`, or `stop typing person`. It has no keyboard to switch.
//!
//! It says that a finger's up or a press went on to the device. The file `device-handed` says otherwise (step
//! 8): `no`, `waits`, which never answers, `late`, which does after 0.3 s, or `dies`: it ends at an agent's or
//! the person's touch, and has not taken that.
//!
//! `device-log` beside it gets a line at each start, `started` with its process ID and arguments.
//! `device-touched` gets one for each touch, as `down 50 25`, its place in hundredths of the
//! screen, for each button, for each size asked for, as `fit 300 650`, and for each key, as `key 4 0xe1`: its code and what is held. Only made-up
//! keys come here. It lifts no finger of itself, as the real one does, so that a flow
//! sees what oso sends.

fn main() {
    #[cfg(target_os = "macos")]
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::io::Write;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::time::Duration;

    use oso_device::channel::Channel;
    use oso_device::limits::Layout;
    use oso_device::message::{
        Asked, Kind, Name, Named, NamesPart, NoElements, PART_PLACES, PROTOCOL_VERSION, Part,
        Place, Point, TextOver, Told, Typed, Words,
    };
    use oso_platform::control::ControlStream;
    use oso_platform::shared_map::SharedMapWriter;

    const PACE: Duration = Duration::from_millis(16);

    pub(super) fn main() {
        let beside = std::env::current_exe().expect("its own path");
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty() {
            // A flow starts it once before oso does.
            return;
        }
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(beside.with_file_name("device-log"));
        let line = format!("started {} {}\n", std::process::id(), args.join(" "));
        let _ = log.and_then(|mut log| log.write_all(line.as_bytes()));
        let starts = std::fs::read_to_string(beside.with_file_name("device-log"));
        let first = starts.is_ok_and(|starts| starts.lines().count() == 1);
        let touched = beside.with_file_name("device-touched");
        let _ = serve(&beside.with_file_name("device-does"), &touched, first);
    }

    type News = (Asked, Option<std::os::fd::OwnedFd>);

    fn pressed(key: Typed) -> String {
        let held: String = key.held().map(|code| format!(" {code:#x}")).collect();
        format!("key {}{held}\n", key.code())
    }

    /// Writes what the person did to the device into `touched`.
    fn note(asked: &Asked, touched: &Path) -> std::io::Result<()> {
        let part = |of: u16| (u32::from(of) * 100 + 32_767) / 65_535;
        let line = match asked {
            Asked::Touch { finger, at } => {
                let finger = format!("{finger:?}").to_lowercase();
                format!("{finger} {} {}\n", part(at.x), part(at.y))
            }
            Asked::Press(button) => format!("{button:?}\n").to_lowercase(),
            Asked::Key(key) => pressed(*key),
            Asked::Type { keys, .. } => keys.all().iter().copied().map(pressed).collect(),
            Asked::Forget => "forget\n".to_owned(),
            Asked::Fit { width, height } => format!("fit {width} {height}\n"),
            _ => return Ok(()),
        };
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(touched);
        log.and_then(|mut log| log.write_all(line.as_bytes()))
    }

    /// The search and the look not answered yet.
    #[derive(Default)]
    struct Searches {
        search: Option<u32>,
        look: Option<(u32, u16)>,
        /// An agent's.
        names: Option<u32>,
        /// The look before its act.
        name: Option<(u32, u16)>,
        /// The look a text of its is typed for.
        typing: Option<u32>,
        /// The same, once it was stopped.
        stopped: Option<u32>,
    }

    impl Searches {
        /// Writes `asked` as [`note`] does. Of a text its keys are, unless the file says that none is typed.
        fn notes(&mut self, asked: &Asked, does: &Path, touched: &Path) -> std::io::Result<()> {
            if let Asked::Type { look, last, .. } = *asked {
                let word = std::fs::read_to_string(does.with_file_name("device-typing"));
                if !matches!(word.unwrap_or_default().trim(), "no-focus" | "no-english") {
                    note(asked, touched)?;
                }
                self.typing = last.then_some(look).or(self.typing);
                return Ok(());
            }
            note(asked, touched)
        }

        /// Notes `asked` if it is of a search, and whether it was.
        fn takes(&mut self, asked: &Asked, does: &Path) -> std::io::Result<bool> {
            let line = match *asked {
                Asked::Elements { search } => {
                    self.search = Some(search);
                    "search".to_owned()
                }
                Asked::Still { search, at } => {
                    self.look = Some((search, at));
                    format!("look {at}")
                }
                Asked::Leave { .. } => "leave".to_owned(),
                Asked::Names { look } => {
                    self.names = Some(look);
                    "names".to_owned()
                }
                Asked::NameStill { look, at } => {
                    self.name = Some((look, at));
                    format!("look name {at}")
                }
                Asked::LeaveNames { .. } => {
                    self.names = None;
                    "leave names".to_owned()
                }
                Asked::StopTyping { look, person } => {
                    if self.typing == Some(look) {
                        (self.typing, self.stopped) = (None, Some(look));
                    }
                    let person = if person { " person" } else { "" };
                    format!("stop typing{person}")
                }
                _ => return Ok(false),
            };
            let log = std::fs::File::options()
                .create(true)
                .append(true)
                .open(does.with_file_name("device-searched"));
            log.and_then(|mut log| writeln!(log, "{line}"))?;
            Ok(true)
        }

        /// Answers what the files say an answer to.
        fn answer(&mut self, channel: &Channel, does: &Path) -> std::io::Result<()> {
            let word =
                |name| std::fs::read_to_string(does.with_file_name(name)).unwrap_or_default();
            // What a file says of the look before a tap; nothing while it waits.
            let still = |name| match word(name).trim() {
                "waits" => None,
                "gone" => Some(Some(false)),
                "silent" => Some(None),
                _ => Some(Some(true)),
            };
            let over = match word("device-typing").trim() {
                "waits" => None,
                "no-focus" => Some(TextOver::NoFocus),
                "no-english" => Some(TextOver::NoEnglish),
                "partly" => Some(TextOver::Partly),
                _ => Some(TextOver::All),
            };
            if let Some(look) = self.stopped.take() {
                let how = TextOver::Partly;
                channel.tell(&Told::TextOver { look, how })?;
            }
            if let Some(how) = over
                && let Some(look) = self.typing.take()
            {
                channel.tell(&Told::TextOver { look, how })?;
            }
            if let Some((look, at)) = self.name
                && let Some(there) = still("device-name-still")
            {
                self.name = None;
                channel.tell(&Told::NameStill { look, at, there })?;
            }
            if let Some((search, at)) = self.look {
                let Some(there) = still("device-still") else {
                    return Ok(());
                };
                self.look = None;
                channel.tell(&Told::Still { search, at, there })?;
            }
            if let Some(look) = self.names {
                let found = word("device-names");
                if found.trim() != "waits" {
                    self.names = None;
                    for part in names(found.trim()) {
                        channel.tell(&Told::Names { look, part })?;
                    }
                }
            }
            let Some(search) = self.search else {
                return Ok(());
            };
            let found = word("device-elements");
            if found.trim() == "waits" {
                return Ok(());
            }
            self.search = None;
            for part in parts(found.trim()) {
                channel.tell(&Told::Elements { search, part })?;
            }
            Ok(())
        }
    }

    /// What a look tells whose file says `found`.
    fn names(found: &str) -> Vec<NamesPart> {
        if found == "stopped" {
            return vec![NamesPart::Stopped];
        }
        let named = |(n, line): (u16, &str)| {
            let (kind, name) = line.split_once(' ').unwrap_or((line, ""));
            let kind = match kind {
                "button" => Kind::Button,
                "field" => Kind::Field,
                "password" => Kind::PasswordField,
                _ => Kind::Text,
            };
            let part = |of: u16| of * 655;
            let from = Point {
                x: part(10),
                y: part(10 + n * 10),
            };
            let to = Point {
                x: part(90),
                y: part(15 + n * 10),
            };
            Some(NamesPart::One(Named {
                place: Place::new(from, to, kind.is_field())?,
                kind,
                name: Name::new(name),
                on: None,
                chosen: false,
                disabled: false,
            }))
        };
        let last = NamesPart::Last {
            whole: true,
            moved: false,
        };
        ((0..).zip(found.lines()).filter_map(named))
            .chain([last])
            .collect()
    }

    /// What a search tells whose file says `found`.
    fn parts(found: &str) -> Vec<Part> {
        let none = match found {
            "missing" => Some(NoElements::Missing),
            "silent" => Some(NoElements::Silent),
            "busy" => Some(NoElements::Busy),
            _ => None,
        };
        if let Some(why) = none {
            return vec![Part::None(why)];
        }
        let words: Vec<&str> = found.split_whitespace().collect();
        let number = |at: usize| words.get(at).and_then(|word| word.parse::<u16>().ok());
        let field = (words.iter().position(|word| *word == "field")).and_then(|at| number(at + 1));
        let places: Vec<Place> = (0..number(0).unwrap_or(0))
            .filter_map(|n| {
                // In hundredths of the screen: the middle of the first is at 11, 7.
                let part = |of: u16| of * 655;
                let (left, top) = (5 + n % 4 * 25, 5 + n / 4 * 10);
                let from = Point {
                    x: part(left),
                    y: part(top),
                };
                let to = Point {
                    x: part(left + 12),
                    y: part(top + 4),
                };
                Place::new(from, to, Some(n) == field)
            })
            .collect();
        let mut chunks: Vec<Vec<Place>> =
            places.chunks(PART_PLACES).map(<[Place]>::to_vec).collect();
        let last = chunks.pop().unwrap_or_default();
        let last = Part::Last {
            places: last,
            whole: !words.contains(&"cut"),
            moved: words.contains(&"moves"),
        };
        chunks.into_iter().map(Part::More).chain([last]).collect()
    }

    fn serve(does: &Path, touched: &Path, first: bool) -> std::io::Result<()> {
        let channel = Channel::new(ControlStream::inherited()?)?;
        let reader = Channel::new(channel.stream().try_clone()?)?;
        channel.tell(&Told::Hello {
            version: PROTOCOL_VERSION,
        })?;
        let news = news_of(reader);
        let mut shown: Option<(Layout, [u8; 4])> = None;
        let mut memory: Option<(Layout, SharedMapWriter)> = None;
        let mut free = [true; 3];
        let mut grey = 0;
        let mut hands = None;
        let mut searches = Searches::default();
        let mut silence = Silence::default();
        loop {
            searches.answer(&channel, does)?;
            let word = std::fs::read_to_string(does).unwrap_or_default();
            let word = silence.says(word.trim()).to_owned();
            let takes = word.trim() != "no-touch";
            if word.trim() != "touch-late" && hands.replace(takes) != Some(takes) {
                channel.tell(&Told::Hands(takes))?;
            }
            let (layout, colour) = match word.trim() {
                "dies-once" if first => return Ok(()),
                "off" => return last(&channel, &Told::Off, &news),
                "missing" => {
                    return last(&channel, &Told::Missing(Words::new("SimScreen")), &news);
                }
                other => match picture(other, &mut grey) {
                    Some(picture) => picture,
                    None => return Ok(()),
                },
            };
            let layout = layout.ok_or_else(|| std::io::Error::other("a size"))?;
            if memory.as_ref().is_none_or(|(of, _)| *of != layout) {
                channel.tell(&Told::Size(layout))?;
                let map = loop {
                    match news.recv().map_err(std::io::Error::other)? {
                        (Asked::Memory { len }, Some(fd)) => {
                            break SharedMapWriter::open(fd, len as usize)?;
                        }
                        // A place of the memory before, or a touch.
                        (asked, _) => {
                            silence.hears(&asked);
                            note(&asked, touched)?;
                        }
                    }
                };
                memory = Some((layout, map));
                (free, shown) = ([true; 3], None);
            }
            if let (Some((_, map)), Some(place)) = (&mut memory, (0..3).find(|at| free[*at]))
                && shown != Some((layout, colour))
            {
                let start = place * layout.frame_len();
                for pixel in map.bytes_mut()[start..start + layout.frame_len()].chunks_exact_mut(4)
                {
                    pixel.copy_from_slice(&colour);
                }
                free[place] = false;
                shown = Some((layout, colour));
                channel.tell(&Told::Frame {
                    place: u8::try_from(place).map_err(std::io::Error::other)?,
                })?;
            }
            match news.recv_timeout(PACE) {
                Ok((Asked::Free { place }, _)) => free[usize::from(place)] = true,
                Ok((asked, _)) if searches.takes(&asked, does)? => {}
                Ok((Asked::Handed { number }, _)) => hands_on(&channel, number, does)?,
                Ok((Asked::Touch { .. }, _)) if handed(does) == "dies" => return Ok(()),
                Ok((asked, _)) => {
                    silence.hears(&asked);
                    searches.notes(&asked, does, touched)?;
                    if matches!(asked, Asked::Key(_)) && word.trim() != "never-done" {
                        channel.tell(&Told::Typed)?;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    /// The size and the colour of the picture that this word is for. Each of one that `moves` is another.
    fn picture(word: &str, grey: &mut u8) -> Option<(Option<Layout>, [u8; 4])> {
        Some(match word {
            "red" | "no-touch" | "touch-late" | "dies-once" | "never-done" => {
                (Layout::new(300, 650, 1216), [0, 0, 255, 255])
            }
            "blue" => (Layout::new(300, 650, 1216), [255, 0, 0, 255]),
            "turned" => (Layout::new(650, 300, 2624), [0, 255, 0, 255]),
            // A foldable's, open.
            "open" => (Layout::new(600, 650, 2432), [0, 255, 0, 255]),
            "moves" => {
                *grey = (*grey + 1) % 200;
                (Layout::new(300, 650, 1216), [*grey, *grey, *grey, 255])
            }
            _ => return None,
        })
    }

    /// What the device does, as an emulator tells it: one that draws nothing as it is turned sends nothing.
    /// After `silent` a word counts only once a size was asked for, be it the same.
    #[derive(Default)]
    struct Silence {
        does: String,
        waits: Option<String>,
    }

    impl Silence {
        fn says(&mut self, word: &str) -> &str {
            if word.is_empty() {
                // The flow is just writing the file.
                return &self.does;
            }
            match word.strip_prefix("silent ") {
                // A helper that only comes now sees it as it is.
                Some(new) if self.does.is_empty() => self.does = new.to_owned(),
                Some(new) if new != self.does => self.waits = Some(new.to_owned()),
                Some(_) => {}
                None => (self.does, self.waits) = (word.to_owned(), None),
            }
            &self.does
        }

        fn hears(&mut self, asked: &Asked) {
            if matches!(asked, Asked::Fit { .. })
                && let Some(new) = self.waits.take()
            {
                self.does = new;
            }
        }
    }

    /// Answers whether the last touch went on, as the file says.
    fn hands_on(channel: &Channel, number: u32, does: &Path) -> std::io::Result<()> {
        let word = handed(does);
        match word.as_str() {
            "waits" => return Ok(()),
            "late" => std::thread::sleep(Duration::from_millis(300)),
            _ => {}
        }
        let on = word != "no";
        channel.tell(&Told::Handed { number, on })
    }

    /// What the file says of a touch that went on.
    fn handed(does: &Path) -> String {
        let word = std::fs::read_to_string(does.with_file_name("device-handed"));
        word.unwrap_or_default().trim().to_owned()
    }

    /// Says `told`, and waits until oso ends the channel.
    fn last(channel: &Channel, told: &Told, news: &Receiver<News>) -> std::io::Result<()> {
        channel.tell(told)?;
        while news.recv().is_ok() {}
        Ok(())
    }

    /// What oso asks, read on a thread, until the channel ends.
    fn news_of(reader: Channel) -> Receiver<News> {
        let (say, news) = channel();
        std::thread::spawn(move || {
            while let Ok(asked) = reader.asked() {
                if say.send(asked).is_err() {
                    return;
                }
            }
        });
        news
    }
}
