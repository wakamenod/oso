//! A dev install's check for the self-built CEF (ADR 0271, decisions 3, 4 and 7). The build to
//! fetch is the newest line compiled into oso that serves its API version, has not expired, is
//! not bad, and is newer than every CDN build of the list and than the build kept; a CDN build
//! of the same version wins. Only then is the keychain item read, and only if the person asked
//! for the check or this oso is signed with a Developer ID, whose access to the item asks
//! nothing. `cef-self.txt` gives the release asset, and must agree with the compiled line; the
//! tarball must be the compiled line's size and SHA-256. Nothing here replaces a build oso
//! holds: a failure only means no newer build is fetched.
//!
//! Must not depend on: `install`, `trial` or `whole`.

use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::SystemTime;

use oso_platform::keychain::Item;

use super::list::{Entry, Version};
use super::progress::Teller;
use super::repository::{self, Asset, Get, TOKEN_SERVICE};
use super::self_list::{self, INDEX_LIMIT, SelfLine};

/// How long fetching a self-built tarball may take, as for a CDN build.
const TARBALL_SECONDS: u32 = 900;

/// What a check may use of the private repository.
pub(super) struct Private<'a> {
    /// The self-built builds this oso was compiled with.
    pub(super) lines: &'a [SelfLine],
    /// Sends a request: curl, or a stand-in in the tests.
    pub(super) get: &'a dyn Get,
    /// Reads the keychain item: [`repository::token_item`], or a stand-in in the tests.
    pub(super) item: &'a dyn Fn() -> Result<Option<Item>, String>,
    /// Whether the item may be read: the person asked, or this oso is signed with a team, so
    /// that its read asks nothing at a time the person did not choose.
    pub(super) may_read: bool,
    /// Whether the person asked for this check.
    pub(super) asked: bool,
}

/// Where the build to fetch is: the item read, and the release asset's id.
pub(super) struct Located {
    item: Item,
    asset: String,
}

/// The self-built build of `lines` to fetch for API version `api` on day `today`: newer than
/// every build of `entries` that serves it and is not in `bad`, and than `kept`.
pub(super) fn candidate<'a>(
    lines: &'a [SelfLine],
    entries: &[Entry],
    api: u32,
    bad: &[String],
    kept: Option<&Version>,
    today: i64,
) -> Option<&'a SelfLine> {
    let is_bad = |version: &Version| bad.iter().any(|b| b == version.as_str());
    lines
        .iter()
        .filter(|l| l.serves(api) && !l.expired(today) && !is_bad(&l.version))
        .filter(|l| kept.is_none_or(|k| l.version > *k))
        .filter(|l| {
            entries
                .iter()
                .filter(|e| e.serves(api) && !is_bad(&e.version))
                .all(|e| l.version > e.version)
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

/// Reads the item, if it may, and finds `line`'s release asset through `cef-self.txt`, in
/// `work`. Gives the token's days left when GitHub says they are few, and, when nothing is to
/// be fetched, why, if that is to be said: always when the person asked; otherwise not for a
/// Mac with no item, which keeps Spotify's builds by choice.
pub(super) fn locate(
    private: &Private<'_>,
    work: &Path,
    line: &SelfLine,
    now: SystemTime,
) -> (Result<Located, Option<String>>, Option<i64>) {
    let not_fetched = |why: &str| {
        Some(format!(
            "CEF {}, built by oso's maintainers, was not fetched: {why}",
            line.version
        ))
    };
    if !private.may_read {
        let why = "this oso is not signed with a Developer ID, so its daily check does not read the keychain; browser-update-check fetches it";
        return (Err(not_fetched(why)), None);
    }
    let item = match (private.item)() {
        Ok(Some(item)) => item,
        Ok(None) => {
            let why = format!(
                "the keychain has no item {TOKEN_SERVICE}; packaging/macos/dist-install.sh token adds it"
            );
            let said = private.asked.then(|| not_fetched(&why)).flatten();
            return (Err(said), None);
        }
        Err(e) => {
            let why = format!("the keychain item {TOKEN_SERVICE} could not be read: {e}");
            return (Err(not_fetched(&why)), None);
        }
    };
    let token = match repository::access(&item.account, &item.secret) {
        Ok(token) => token,
        Err(e) => {
            let why = format!("the keychain item {TOKEN_SERVICE}: {e}");
            return (Err(not_fetched(&why)), None);
        }
    };
    let fetched = match repository::fetch_file(
        private.get,
        work,
        &item.account,
        token,
        "cef-self.txt",
        INDEX_LIMIT,
        now,
    ) {
        Ok(fetched) => fetched,
        Err(why) => return (Err(not_fetched(&why)), None),
    };
    let days = fetched.token_days;
    let asset = read_index(&fetched.path)
        .and_then(|published| self_list::find(&published, line).map(|p| p.asset.to_string()));
    match asset {
        Ok(asset) => (Ok(Located { item, asset }), days),
        Err(why) => (Err(not_fetched(&why)), days),
    }
}

/// Fetches the tarball of `line` from where `located` says into `tarball`, through `work`,
/// checked against the compiled line's size and SHA-256, `teller` hearing how far it is.
///
/// # Errors
///
/// Why it could not be fetched, or was refused, in words for the person.
pub(super) fn download(
    get: &dyn Get,
    work: &Path,
    located: &Located,
    line: &SelfLine,
    tarball: &Path,
    teller: &Teller<'_>,
) -> Result<(), String> {
    let token = repository::access(&located.item.account, &located.item.secret)?;
    repository::fetch_asset(
        get,
        work,
        &located.item.account,
        token,
        &Asset {
            id: &located.asset,
            size: line.size,
            sha256: &line.sha256,
            what: "the tarball",
            of: "the compiled line's",
            teller,
        },
        TARBALL_SECONDS,
        tarball,
    )
}

/// The index at `path`, read strictly.
fn read_index(path: &Path) -> Result<Vec<self_list::Published>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(INDEX_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("cef-self.txt could not be read: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| "cef-self.txt is not ASCII".to_owned())?;
    self_list::parse_index(&text)
}

#[cfg(test)]
#[path = "self_fetch_tests.rs"]
mod tests;
