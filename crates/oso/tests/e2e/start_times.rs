//! Times the instances the flows start, and says the medians in the run's log after every
//! [`BATCH`] of them, so that a Mac on which every start gets slower shows before a run takes
//! longer than its job may (ADR 0049).
//!
//! Must not depend on: the app or the socket; it is given times and makes one line of them. It
//! fails no flow and waits for nothing.

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use oso_platform::process::start_time;

/// How many instances one line is about. A run of a few flows says nothing.
const BATCH: usize = 100;

/// How long one instance took, from just before it was spawned.
#[derive(Clone, Copy)]
pub struct Times {
    /// Until its socket answered.
    pub answers: Duration,
    /// Until its state showed the window's surface, in a flow that waits for it.
    pub window: Option<Duration>,
    /// From the end of its flow until it was gone, if it still ran then.
    pub quit: Option<Duration>,
}

/// Counts an instance whose flow is done with it. The last of a batch prints the line, straight
/// to stderr: `cargo test` would hide what `eprintln!` says in a flow that passes. Best effort:
/// a flow never fails over its times.
pub fn note(times: Times) {
    // Named after the start too: a later process with the same ID begins its own.
    let pid = std::process::id();
    let started = (start_time(pid).ok().flatten())
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |at| at.as_micros());
    let kept = std::env::temp_dir().join(format!("oso-e2e-{pid}-{started}-starts"));
    if let Ok(Some(line)) = add(&kept, times) {
        let _ = writeln!(std::io::stderr(), "{line}");
    }
}

/// Adds an instance to the file `kept`, and gives the line about its batch if it is the last of
/// one. The flows of a run share nothing but files, as a `static` is banned here too (ADR 0038).
/// The file's first line is how many instances came before, and each other line is one's times.
fn add(kept: &Path, times: Times) -> std::io::Result<Option<String>> {
    let mut text = match fs::read_to_string(kept) {
        Err(e) if e.kind() == ErrorKind::NotFound => "0\n".to_owned(),
        read => read?,
    };
    text.push_str(&times.to_line());
    let mut lines = text.lines();
    let before: usize = (lines.next())
        .and_then(|line| line.parse().ok())
        .ok_or(ErrorKind::InvalidData)?;
    let batch: Vec<Times> = lines.filter_map(Times::from_line).collect();
    if batch.len() < BATCH {
        write(kept, &text)?;
        return Ok(None);
    }
    let last = before + batch.len();
    write(kept, &format!("{last}\n"))?;
    Ok(Some(format!(
        "oso starts {}-{last}: median {} to answer, {} to a window, {} to quit",
        before + 1,
        median(batch.iter().map(|times| times.answers)),
        median(batch.iter().filter_map(|times| times.window)),
        median(batch.iter().filter_map(|times| times.quit)),
    )))
}

/// Writes the file `kept`, which only this user can read.
fn write(kept: &Path, text: &str) -> std::io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(kept)?
        .write_all(text.as_bytes())
}

impl Times {
    /// Its times in microseconds, `-` for one not taken.
    fn to_line(self) -> String {
        let field = |time: Option<Duration>| {
            time.map_or("-".to_owned(), |time| time.as_micros().to_string())
        };
        format!(
            "{} {} {}\n",
            field(Some(self.answers)),
            field(self.window),
            field(self.quit)
        )
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut fields =
            (line.split(' ')).map(|field| field.parse().ok().map(Duration::from_micros));
        Some(Self {
            answers: fields.next()??,
            window: fields.next()?,
            quit: fields.next()?,
        })
    }
}

/// The median in seconds, the upper of the middle two for an even number, or `?` for none.
fn median(times: impl Iterator<Item = Duration>) -> String {
    let mut times: Vec<Duration> = times.collect();
    times.sort_unstable();
    times.get(times.len() / 2).map_or_else(
        || "?".to_owned(),
        |time| format!("{:.2} s", time.as_secs_f64()),
    )
}

#[test]
fn each_batch_of_starts_gives_one_line_of_its_own_medians() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = crate::harness::Scratch::new("start-times");
    let kept = scratch.path().join("starts");
    let add = |times| add(&kept, times).expect("the scratch directory is there");
    let quick = Times {
        answers: Duration::from_millis(200),
        window: Some(Duration::from_millis(350)),
        quit: None,
    };
    // A few slow ones do not move a median.
    let slow = Times {
        answers: Duration::from_secs(9),
        window: None,
        quit: Some(Duration::from_millis(1500)),
    };
    for n in 1..BATCH {
        assert_eq!(add(if n % 10 == 0 { slow } else { quick }), None);
    }
    assert_eq!(
        add(quick).as_deref(),
        Some("oso starts 1-100: median 0.20 s to answer, 0.35 s to a window, 1.50 s to quit")
    );
    let mode = fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    // The next batch starts afresh, and a time no flow took is not made up.
    for _ in 1..BATCH {
        assert_eq!(add(slow), None);
    }
    assert_eq!(
        add(slow).as_deref(),
        Some("oso starts 101-200: median 9.00 s to answer, ? to a window, 1.50 s to quit")
    );
}
