//! `[enghi]`: where enghi, the person's local wiki and GTD server, listens, the curl oso calls
//! it through, how long a call may take, and the tidy of a capture (ADR 0191). Only the
//! person's own configuration says this; nothing is looked at on disk here.
//!
//! Must not depend on: `app` or the file system.
//!
//! - `url` takes only `http://127.0.0.1:PORT`, with an optional trailing `/`: any other host,
//!   `localhost` and `[::1]` included, any other scheme, a user part, a path or a query is
//!   refused with its line. Without it, enghi is not set up: its commands are hidden and oso
//!   calls nothing.

use std::path::PathBuf;
use std::time::Duration;

use toml::Spanned;
use toml::de::DeValue;

use super::dictation::{is_model_name, string_that};
use super::paths::program_path;
use super::problems::{Found, cut, quoted};
use super::settings::switch;
use super::{table, type_name, unknown, whole_in};
use crate::loopback::Port;

/// The longest path `curl` takes, in bytes.
const MAX_PATH: usize = 4096;
/// How long a call may take unless `timeout` says, in seconds: enghi.el's.
const TIMEOUT: u32 = 10;
/// What `timeout` takes, in seconds.
const TIMEOUTS: std::ops::RangeInclusive<u32> = 1..=60;
/// The model a capture is tidied with unless `tidy_model` says.
const TIDY_MODEL: &str = "haiku";
/// What `url` must start with: the one host oso calls.
const ORIGIN: &str = "http://127.0.0.1:";

/// `[enghi]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Enghi {
    /// `url`'s port: enghi is set up when it is given.
    pub port: Option<Port>,
    /// `curl`: the curl to run, by absolute path; the system's unless set.
    pub curl: Option<PathBuf>,
    /// `timeout`: how long a call may take, from 1 to 60 seconds.
    pub timeout: Option<u32>,
    /// `tidy`: whether `claude -p` tidies a capture; on unless it says `false`.
    pub tidy: Option<bool>,
    /// `tidy_model`: the model a capture is tidied with; `haiku` unless set.
    pub tidy_model: Option<String>,
}

impl Enghi {
    /// The port enghi listens on, if `url` gives it: whether enghi is set up.
    pub fn port(&self) -> Option<Port> {
        self.port
    }

    /// The curl run: `curl`, else the system's (`/usr/bin/curl`, or `curl.exe` in Windows's
    /// own directory).
    pub fn curl(&self) -> PathBuf {
        self.curl.clone().unwrap_or_else(system_curl)
    }

    /// How long a call may take.
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(u64::from(self.timeout.unwrap_or(TIMEOUT)))
    }

    /// Whether a capture is tidied.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "a capture's tidy reads it (ADR 0191, step 4, E2)")
    )]
    pub fn tidy(&self) -> bool {
        self.tidy.unwrap_or(true)
    }

    /// The model a capture is tidied with.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "a capture's tidy reads it (ADR 0191, step 4, E2)")
    )]
    pub fn tidy_model(&self) -> &str {
        self.tidy_model.as_deref().unwrap_or(TIDY_MODEL)
    }
}

/// The system's curl: `/usr/bin/curl`, or on Windows `curl.exe` in the system's directory.
fn system_curl() -> PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SYSTEMROOT").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(root).join("System32").join("curl.exe")
    }
    #[cfg(not(windows))]
    PathBuf::from("/usr/bin/curl")
}

/// `[enghi]`.
pub(super) fn enghi(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Enghi {
    const TABLE: &str = "[enghi]";
    let mut enghi = Enghi::default();
    let Some(entries) = table(value, TABLE, found) else {
        return enghi;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "url" => enghi.port = url(value, found),
            "curl" => enghi.curl = program_path(value, "[enghi] curl", "curl", MAX_PATH, found),
            "timeout" => {
                let takes = format!(
                    "[enghi] timeout takes a whole number of seconds from {} to {}",
                    TIMEOUTS.start(),
                    TIMEOUTS.end()
                );
                enghi.timeout = whole_in(value, found, TIMEOUTS, &takes);
            }
            "tidy" => enghi.tidy = switch(value, TABLE, "tidy", found),
            "tidy_model" => {
                let takes = "[enghi] tidy_model takes a model's name, such as \"haiku\"";
                enghi.tidy_model = string_that(value, found, takes, is_model_name);
            }
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    enghi
}

/// `[enghi] url`: `http://127.0.0.1:PORT`, an optional `/` after it, and nothing else.
fn url(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Port> {
    const TAKES: &str = "[enghi] url takes only http://127.0.0.1:PORT";
    let at = value.span().start;
    let DeValue::String(url) = value.get_ref() else {
        let kind = type_name(value.get_ref());
        found.at(at, format_args!("{TAKES}, not {kind}"));
        return None;
    };
    let port = port_of(url);
    if port.is_none() {
        found.at(at, format_args!("{TAKES}, not {}", quoted(cut(url))));
    }
    port
}

/// The port of `url`, if it is `http://127.0.0.1:PORT` with an optional `/`: the port's
/// digits with no sign or leading zero, from 1 to 65535.
fn port_of(url: &str) -> Option<Port> {
    let digits = url.strip_prefix(ORIGIN)?;
    let digits = digits.strip_suffix('/').unwrap_or(digits);
    let plain = (1..=5).contains(&digits.len())
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit());
    plain
        .then(|| digits.parse::<u16>().ok())
        .flatten()
        .and_then(Port::new)
}
