//! Fetching a file with `/usr/bin/curl`, the only way the updater and the extensions reach the
//! network (ADR 0206, ADR 0010 as amended): started through `oso-platform::process` with fixed
//! arguments, `https` only and no redirects, bounded in size and time, into a file of a new empty
//! directory. Its own messages are not kept: its exit code says why it failed.
//!
//! Must not depend on: its callers, which give the address and the bounds.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use super::run::{Ended, Watch, run_with};

/// The one curl the updater starts: the system's, never one on `PATH`.
const CURL: &str = "/usr/bin/curl";

/// How long curl may take to connect.
const CONNECT_SECONDS: u32 = 20;

/// What fetches a file: curl, or a stand-in in the tests.
pub(crate) trait Fetch {
    /// Fetches `address` into `into`, a path in a new empty directory, at most `limit` bytes
    /// in at most `seconds`, telling `grew` now and then how many are there.
    ///
    /// # Errors
    ///
    /// Why it could not, in words for the person.
    fn fetch(
        &self,
        address: &str,
        limit: u64,
        seconds: u32,
        into: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String>;
}

/// `/usr/bin/curl`, killed a few seconds past its own time limit, or once its file is larger
/// than `limit`.
pub(crate) struct Curl;

impl Fetch for Curl {
    fn fetch(
        &self,
        address: &str,
        limit: u64,
        seconds: u32,
        into: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String> {
        let args = arguments(address, limit, seconds, into);
        let cwd = into.parent().ok_or("no directory to fetch into")?;
        let most = Duration::from_secs(u64::from(seconds) + 10);
        let watch = Watch {
            path: into,
            most: limit,
            grew,
            stop: &|| false,
        };
        match run_with(CURL, &args, cwd, &watch, most, None)? {
            Ended::Exited(0) => Ok(()),
            Ended::Exited(code) => Err(format!("{} (curl {code})", reason(code))),
            Ended::Signalled => Err("curl was ended by a signal".to_owned()),
            Ended::TooLong => Err(reason(28).to_owned()),
            Ended::TooLarge => Err(reason(63).to_owned()),
        }
    }
}

/// Fetches what `config` asks (a curl configuration: the address and the request's headers,
/// such as a dist's token, ADR 0212) into `into`, a path in a new empty directory, at most
/// `limit` bytes in at most `seconds`, with the answer's headers written to `headers`. The
/// configuration goes to curl's standard input, never its arguments or environment, and
/// curl's arguments are kept out of the log. A redirect is not followed: the caller reads it
/// from `headers`. `grew` is told now and then how many bytes are there, and `stop` asked
/// whether to end curl, which is then said to have ended by a signal.
///
/// # Errors
///
/// Why it could not, in words for the person.
pub(crate) fn fetch_configured(
    config: &[u8],
    limit: u64,
    seconds: u32,
    into: &Path,
    headers: &Path,
    grew: &dyn Fn(u64),
    stop: &dyn Fn() -> bool,
) -> Result<(), String> {
    let args = configured_arguments(limit, seconds, into, headers);
    let cwd = into.parent().ok_or("no directory to fetch into")?;
    let most = Duration::from_secs(u64::from(seconds) + 10);
    let watch = Watch {
        path: into,
        most: limit,
        grew,
        stop,
    };
    match run_with(CURL, &args, cwd, &watch, most, Some(config))? {
        Ended::Exited(0) => Ok(()),
        Ended::Exited(code) => Err(format!("{} (curl {code})", reason(code))),
        Ended::Signalled => Err("curl was ended by a signal".to_owned()),
        Ended::TooLong => Err(reason(28).to_owned()),
        Ended::TooLarge => Err(reason(63).to_owned()),
    }
}

/// curl's arguments for [`fetch_configured`]: no address and no header, which come on its
/// standard input.
fn configured_arguments(limit: u64, seconds: u32, into: &Path, headers: &Path) -> Vec<OsString> {
    let mut args = fixed(limit, seconds);
    args.push("--dump-header".into());
    args.push(headers.into());
    args.push("--output".into());
    args.push(into.into());
    args.push("--config".into());
    args.push("-".into());
    args
}

/// curl's arguments: `-q` first, so that no `.curlrc` is read; `https` only, also for a
/// redirect, which is not followed anyway; failing on an HTTP error; bounded in size and time.
pub(super) fn arguments(address: &str, limit: u64, seconds: u32, into: &Path) -> Vec<OsString> {
    let mut args = fixed(limit, seconds);
    args.push("--output".into());
    args.push(into.into());
    args.push("--url".into());
    args.push(address.into());
    args
}

/// The arguments every curl run starts with, bounded to `limit` bytes in `seconds`.
fn fixed(limit: u64, seconds: u32) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--tlsv1.2",
        "--fail",
        "--silent",
        "--connect-timeout",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(CONNECT_SECONDS.to_string().into());
    args.push("--max-time".into());
    args.push(seconds.to_string().into());
    args.push("--max-filesize".into());
    args.push(limit.to_string().into());
    args
}

/// What curl's exit `code` means, for the person.
fn reason(code: i32) -> &'static str {
    match code {
        6 | 7 => "the host could not be reached",
        22 => "the server answered with an error",
        28 => "it took too long",
        35 | 60 => "the secure connection failed",
        63 => "it was larger than expected",
        _ => "the download failed",
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{arguments, configured_arguments};

    #[test]
    fn a_configured_fetch_names_no_address_or_header_in_its_arguments() {
        let args = configured_arguments(
            1024,
            60,
            Path::new("/state/browser/fetch-x/dists.txt"),
            Path::new("/state/browser/fetch-x/headers"),
        );
        let args: Vec<&str> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args[0], "-q");
        assert_eq!(
            &args[args.len() - 6..],
            [
                "--dump-header",
                "/state/browser/fetch-x/headers",
                "--output",
                "/state/browser/fetch-x/dists.txt",
                "--config",
                "-",
            ]
        );
        assert!(
            !args
                .iter()
                .any(|a| a.contains("://") || a.contains("Authorization"))
        );
        assert!(args.contains(&"--proto-redir") && args.contains(&"--max-filesize"));
    }

    #[test]
    fn curls_arguments_are_fixed_and_end_with_the_address() {
        let args = arguments(
            "https://example.invalid/a",
            1024,
            60,
            Path::new("/state/browser/fetch-x/list"),
        );
        let args: Vec<&str> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--tlsv1.2",
                "--fail",
                "--silent",
                "--connect-timeout",
                "20",
                "--max-time",
                "60",
                "--max-filesize",
                "1024",
                "--output",
                "/state/browser/fetch-x/list",
                "--url",
                "https://example.invalid/a",
            ]
        );
    }
}
