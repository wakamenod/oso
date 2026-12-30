//! The private repository of dists, read with the token in the person's keychain (ADR 0212,
//! ADR 0271): the one place the token is read, and the requests both a dist's check and a dev
//! install's check for the self-built CEF send. The token goes to `api.github.com` alone, in
//! curl's configuration on its standard input. A file is read through the contents API, with no
//! redirect. A release asset's address is the one redirect GitHub answers with, taken only to
//! `release-assets.githubusercontent.com`, and fetched without the token or any header of the
//! first request; what it brings must be the size and SHA-256 the caller expects.
//!
//! Must not depend on: `whole`, `install`, `trial` or `store`; what is fetched is the caller's
//! to check further and keep.

mod answer;

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_platform::keychain::{self, Item, KeychainError, Secret};
use oso_platform::signature;

use super::progress::Teller;
use crate::fetching::hex;

use answer::{ASSETS, is_token, request};
pub(super) use answer::{Answer, is_assets_address, is_repository, parse_headers};
pub(super) use answer::{day_of, days_since_epoch};

/// The keychain item's service: its account names the private repository, `OWNER/NAME`, and
/// its password is the token.
pub const TOKEN_SERVICE: &str = "io.github.wakamenod.oso.dists";

/// GitHub's API, the one host the token goes to.
const API: &str = "https://api.github.com";
/// How long fetching a file, or an asset's redirect, may take.
const SMALL_SECONDS: u32 = 60;
/// The most an asset's answer, a redirect, may hold.
const REDIRECT_LIMIT: u64 = 64 << 10;
/// The most of an answer's headers read.
const HEADERS_LIMIT: u64 = 64 << 10;
/// From how many days before the token expires oso says so.
const WARN_DAYS: i64 = 14;

/// Fetches a request: curl, or a stand-in in the tests.
pub(super) trait Get {
    /// Fetches what `config` (a curl configuration) asks into `into`, at most `limit` bytes in
    /// `seconds`, with the answer's headers in `headers`, telling `grew` now and then how many
    /// are there.
    ///
    /// # Errors
    ///
    /// Why not, in words for the person.
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        seconds: u32,
        into: &Path,
        headers: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String>;
}

/// `/usr/bin/curl`.
pub(super) struct Curl;

/// `/usr/bin/curl`, ended once this says so (a font's download, ADR 0377).
pub(super) struct CurlUntil<'a>(pub(super) &'a dyn Fn() -> bool);

impl Get for Curl {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        seconds: u32,
        into: &Path,
        headers: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String> {
        CurlUntil(&|| false).get(config, limit, seconds, into, headers, grew)
    }
}

impl Get for CurlUntil<'_> {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        seconds: u32,
        into: &Path,
        headers: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String> {
        crate::fetching::fetch_configured(
            config.expose(),
            limit,
            seconds,
            into,
            headers,
            grew,
            self.0,
        )
    }
}

/// The keychain item for [`TOKEN_SERVICE`], or `None` when there is none: the only read of the
/// person's keychain (`crates/oso/tests/architecture/keychain.rs`). The keychain may ask the
/// person first, so it waits for them, and never runs on the UI thread.
///
/// # Errors
///
/// Why it could not be read.
pub(super) fn token_item() -> Result<Option<Item>, KeychainError> {
    keychain::generic_password(TOKEN_SERVICE)
}

/// The repository the keychain item for [`TOKEN_SERVICE`] names, or `None` when there is no such
/// item: its account alone, never its password, so the keychain asks the person nothing
/// (ADR 0377). It still waits for the keychain, so never on the UI thread.
///
/// # Errors
///
/// Why it could not be read, or that the account is no repository.
pub(super) fn token_repository() -> Result<Option<String>, String> {
    match keychain::generic_password_account(TOKEN_SERVICE) {
        Ok(Some(account)) if is_repository(&account) => Ok(Some(account)),
        Ok(Some(_)) => Err("its account is not a repository, as OWNER/NAME".to_owned()),
        Ok(None) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The keychain item's account and password as a repository and a token, if they have the
/// forms GitHub gives them; why not, in words for the person, otherwise. Nothing of another form
/// ever reaches a request.
pub(super) fn access<'a>(repository: &'a str, token: &'a Secret) -> Result<&'a str, String> {
    if !is_repository(repository) {
        return Err("its account is not a repository, as OWNER/NAME".to_owned());
    }
    std::str::from_utf8(token.expose())
        .ok()
        .filter(|t| is_token(t))
        .ok_or_else(|| "its password is not a token".to_owned())
}

/// What fetching a file of the repository found: where it is, and how many days are left
/// before the token expires, once at most [`WARN_DAYS`].
pub(super) struct Fetched {
    pub(super) path: PathBuf,
    pub(super) token_days: Option<i64>,
}

/// Fetches `name`, a file on the default branch of `repository`, into `work/<name>`, at most
/// `limit` bytes, with the token, its headers beside it; `now` dates the token's expiry.
///
/// # Errors
///
/// Why not, in words for the person: a refused token and a missing file each said as such.
pub(super) fn fetch_file(
    get: &dyn Get,
    work: &Path,
    repository: &str,
    token: &str,
    name: &str,
    limit: u64,
    now: SystemTime,
) -> Result<Fetched, String> {
    let config = request(
        &format!("{API}/repos/{repository}/contents/{name}"),
        Some("application/vnd.github.raw"),
        Some(token),
    );
    let headers = work.join(format!("{name}.headers"));
    let into = work.join(name);
    let fetched = get.get(&config, limit, SMALL_SECONDS, &into, &headers, &|_| {});
    let answer = read_headers(&headers);
    if let Err(why) = fetched {
        return Err(match answer.status {
            Some(401 | 403) => {
                "GitHub refused the token: it may have expired, or lost access to the repository"
                    .to_owned()
            }
            Some(404) => format!(
                "GitHub has no {name} in the repository the keychain item names, or the token cannot read it"
            ),
            _ => why,
        });
    }
    let token_days = answer
        .expires
        .map(|day| day - days_since_epoch(now))
        .filter(|left| *left <= WARN_DAYS);
    Ok(Fetched {
        path: into,
        token_days,
    })
}

/// What a release asset must be: its id, and the size and SHA-256 the caller expects, said as
/// `what` (such as "the zip") and `of` (such as "the index's") when it is not.
pub(super) struct Asset<'a> {
    pub(super) id: &'a str,
    pub(super) size: u64,
    pub(super) sha256: &'a str,
    pub(super) what: &'a str,
    pub(super) of: &'a str,
    /// Hears how far it has come: its bytes, then that its SHA-256 is checked.
    pub(super) teller: &'a Teller<'a>,
}

/// Fetches `asset` of `repository` into `into`, within `seconds`, through its one redirect,
/// and checks its size and SHA-256. `work` is a private directory for the redirect's answer and
/// the headers.
///
/// # Errors
///
/// Why not, in words for the person.
pub(super) fn fetch_asset(
    get: &dyn Get,
    work: &Path,
    repository: &str,
    token: &str,
    asset: &Asset<'_>,
    seconds: u32,
    into: &Path,
) -> Result<(), String> {
    let redirect = work.join("redirect");
    let headers = work.join("asset-headers");
    let config = request(
        &format!("{API}/repos/{repository}/releases/assets/{}", asset.id),
        Some("application/octet-stream"),
        Some(token),
    );
    get.get(
        &config,
        REDIRECT_LIMIT,
        SMALL_SECONDS,
        &redirect,
        &headers,
        &|_| {},
    )?;
    let answer = read_headers(&headers);
    if answer.status != Some(302) {
        return Err("GitHub did not answer the asset with a redirect".to_owned());
    }
    let address = answer
        .location
        .as_deref()
        .filter(|a| is_assets_address(a))
        .ok_or_else(|| format!("GitHub redirected the asset somewhere other than {ASSETS}"))?;
    // The address is signed for this download and needs no token; none of the first request's
    // headers go with it.
    let headers = work.join("download-headers");
    get.get(
        &request(address, None, None),
        asset.size,
        seconds,
        into,
        &headers,
        &|bytes| asset.teller.received(bytes),
    )?;
    asset.teller.verifying(1);
    let size = fs::symlink_metadata(into).map_err(|e| e.to_string())?.len();
    if size != asset.size {
        return Err(format!(
            "{} holds {size} bytes, not {} {}",
            asset.what, asset.of, asset.size
        ));
    }
    let sum = signature::file_sha256(into)
        .map_err(|e| format!("{} could not be read: {e}", asset.what))?;
    if hex(&sum) != asset.sha256 {
        return Err(format!("{}'s SHA-256 is not {}", asset.what, asset.of));
    }
    Ok(())
}

/// The headers curl wrote to `path`, at most [`HEADERS_LIMIT`] bytes of them.
fn read_headers(path: &Path) -> Answer {
    let mut bytes = Vec::new();
    let read =
        fs::File::open(path).and_then(|file| file.take(HEADERS_LIMIT + 1).read_to_end(&mut bytes));
    if read.is_err() || bytes.len() as u64 > HEADERS_LIMIT {
        return Answer::default();
    }
    parse_headers(&String::from_utf8_lossy(&bytes))
}
