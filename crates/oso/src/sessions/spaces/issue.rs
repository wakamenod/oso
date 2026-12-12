//! A space's issue (ADR 0275, section 8): what the person or an agent typed, read as a GitHub
//! issue or pull request where it names one, kept canonical as `HOST/OWNER/REPO#N`, and the
//! address `o` opens. Never fetched: oso only builds the address, and only for `github.com` or
//! the host `GH_HOST` names (Q7-1); anything else is kept as typed, cleaned, an issue with no
//! address. `#N` needs the repository the space's first member's remote names on GitHub,
//! which a job reads; with none it is kept as typed (Q7-2).
//!
//! Must not depend on: the app, threads or processes; these are plain functions.

use super::Spaces;
use super::stored::{MAX_DISPLAY, MAX_ISSUE, clean_display, cut_bytes, is_plain};
use crate::git::GhRepo;

/// What an issue's text says, as typed or as the record keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// None: the text was empty.
    None,
    /// Issue or pull request `number` of a repository on a GitHub host, `HOST/OWNER/REPO`.
    GitHub { repo: String, number: u64 },
    /// `#N`, or `OWNER/REPO#N`, whose host or repository is the first member's remote's: until
    /// that is read, or with none, it is kept as typed.
    Numbered {
        owner_repo: Option<(String, String)>,
        number: u64,
    },
    /// Any other text, such as a tracker's key: cleaned, kept as typed, no address.
    Text(String),
}

/// The largest issue number taken.
const MAX_NUMBER: u64 = 999_999_999;

impl Issue {
    /// What `raw` names. A URL or `HOST/OWNER/REPO#N` on any host is a [`Issue::GitHub`]
    /// here; [`Issue::address`] gives an address only for the hosts allowed.
    pub fn parse(raw: &str) -> Issue {
        let text = clean(raw);
        if text.is_empty() {
            return Issue::None;
        }
        if let Some(found) = from_url(&text).or_else(|| from_canonical(&text)) {
            return found;
        }
        if let Some((before, number)) = text.rsplit_once('#')
            && let Some(number) = number_of(number)
        {
            if before.is_empty() {
                return Issue::Numbered {
                    owner_repo: None,
                    number,
                };
            }
            if let Some((owner, repo)) = before.split_once('/')
                && plain(owner)
                && plain(repo)
            {
                return Issue::Numbered {
                    owner_repo: Some((owner.to_owned(), repo.to_owned())),
                    number,
                };
            }
        }
        Issue::Text(text)
    }

    /// With the repository on GitHub that the space's first member's remote names,
    /// `HOST/OWNER/REPO`, if one was read: `#N` takes it whole, `OWNER/REPO#N` its host. With
    /// none, `OWNER/REPO#N` is on `github.com`, and `#N` stays as typed.
    #[must_use]
    pub fn resolved(self, remote: Option<&str>) -> Issue {
        let Issue::Numbered { owner_repo, number } = self else {
            return self;
        };
        let host = remote.and_then(|repo| repo.split('/').next());
        match (owner_repo, remote) {
            (None, Some(repo)) => Issue::GitHub {
                repo: repo.to_owned(),
                number,
            },
            (Some((owner, name)), _) => Issue::GitHub {
                repo: format!("{}/{owner}/{name}", host.unwrap_or("github.com")),
                number,
            },
            (None, None) => Issue::Numbered {
                owner_repo: None,
                number,
            },
        }
    }

    /// Whether it needs the first member's remote read to be canonical.
    pub fn needs_remote(&self) -> bool {
        matches!(
            self,
            Issue::Numbered {
                owner_repo: None,
                ..
            }
        )
    }

    /// As the record keeps it: `HOST/OWNER/REPO#N`, `#N`, the text, or empty.
    pub fn stored(&self) -> String {
        let text = match self {
            Issue::None => String::new(),
            Issue::GitHub { repo, number } => format!("{repo}#{number}"),
            Issue::Numbered {
                owner_repo: None,
                number,
            } => format!("#{number}"),
            Issue::Numbered {
                owner_repo: Some((owner, repo)),
                number,
            } => format!("{owner}/{repo}#{number}"),
            Issue::Text(text) => text.clone(),
        };
        cut_bytes(&text, MAX_ISSUE).to_owned()
    }

    /// Its number, for the space's names, if it has one.
    pub fn number(&self) -> Option<u64> {
        match self {
            Issue::GitHub { number, .. } | Issue::Numbered { number, .. } => Some(*number),
            Issue::None | Issue::Text(_) => None,
        }
    }

    /// The address `o` opens: only for an issue on `github.com` or `gh_host`, the host
    /// `GH_HOST` names (Q7-1).
    pub fn address(&self, gh_host: Option<&str>) -> Option<String> {
        let Issue::GitHub { repo, number } = self else {
            return None;
        };
        let github = GhRepo::from_url(&format!("https://{repo}"), gh_host)?;
        Some(github.issue_address(*number))
    }
}

/// `raw` cleaned as a description is: no control or invisible character, each run of white
/// space one blank, trimmed, at most [`MAX_ISSUE`] bytes.
fn clean(raw: &str) -> String {
    let words: Vec<String> = raw
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.chars().filter(|&c| is_plain(c)).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect();
    cut_bytes(&words.join(" "), MAX_ISSUE).trim_end().to_owned()
}

/// `https://HOST/OWNER/REPO/issues/N` or `/pull/N`, a query or fragment aside.
fn from_url(text: &str) -> Option<Issue> {
    let rest = text.strip_prefix("https://")?;
    let rest = rest.split(['?', '#']).next()?.trim_end_matches('/');
    let parts: Vec<&str> = rest.split('/').collect();
    let [host, owner, repo, kind, number] = parts.as_slice() else {
        return None;
    };
    if !["issues", "pull"].contains(kind) || ![host, owner, repo].iter().all(|p| plain(p)) {
        return None;
    }
    Some(Issue::GitHub {
        repo: format!("{}/{owner}/{repo}", host.to_ascii_lowercase()),
        number: number_of(number)?,
    })
}

/// `HOST/OWNER/REPO#N`, as the record keeps one.
fn from_canonical(text: &str) -> Option<Issue> {
    let (repo, number) = text.rsplit_once('#')?;
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() != 3 || !parts.iter().all(|p| plain(p)) || !parts[0].contains('.') {
        return None;
    }
    Some(Issue::GitHub {
        repo: repo.to_owned(),
        number: number_of(number)?,
    })
}

/// A number from 1 to [`MAX_NUMBER`], in digits only.
fn number_of(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| (1..=MAX_NUMBER).contains(n))
}

/// A host's, owner's or repository's name as GitHub allows it: letters, digits, `.`, `_` and
/// `-`, not `.` or `..`, not starting with `-`.
fn plain(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('-')
        && part != "."
        && part != ".."
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// A slug's base `base`, starting with `number` where there is one: `123-login-timeout`.
pub fn slug_with(base: &str, number: Option<u64>) -> String {
    let Some(number) = number else {
        return base.to_owned();
    };
    let prefix = format!("{number}-");
    if base == number.to_string() || base.starts_with(&prefix) {
        return base.to_owned();
    }
    super::stored::slug(&format!("{prefix}{base}"))
}

/// A display name `display`, ending with `#number` where there is one: `Login timeout #123`.
/// The suffix is kept whole: the name before it is cut to make room.
pub fn display_with(display: &str, number: Option<u64>) -> String {
    let display = clean_display(display);
    let Some(number) = number else {
        return display;
    };
    let suffix = format!("#{number}");
    if display.ends_with(&suffix) {
        return display;
    }
    let room = MAX_DISPLAY.saturating_sub(suffix.len() + 1);
    let kept = clean_display(cut_bytes(&display, room));
    if kept.is_empty() {
        suffix
    } else {
        format!("{kept} {suffix}")
    }
}

impl Spaces {
    /// Gives space `at` the issue `issue` (`space-set-issue`): its slug stays (ADR 0159), and
    /// its display name's `#N` changes only where the space was not renamed, its name ending
    /// with the old issue's `#N`, or there was none (Q7-3). What the person sees it called now.
    ///
    /// # Errors
    ///
    /// No such space.
    pub fn set_issue(&mut self, at: usize, issue: &Issue, now: u64) -> Result<String, String> {
        let space = self.spaces.get(at).ok_or("No such space")?;
        let stored = &space.stored;
        let label = stored.label();
        let (old, new) = (Issue::parse(&stored.issue).number(), issue.number());
        // The name before the old `#N`; none where the person renamed the space since.
        let base = match old {
            None => Some(label),
            Some(old) => label.strip_suffix(&format!("#{old}")).map(str::trim_end),
        };
        let display = base
            .filter(|_| old.is_some() || new.is_some())
            .map(|base| display_with(if base.is_empty() { &stored.name } else { base }, new))
            .and_then(|display| self.display_for(at, &display, &stored.name));
        let stored = &mut self.spaces[at].stored;
        stored.issue = issue.stored();
        if let Some(display) = display {
            stored.display = display;
        }
        stored.changed = now;
        self.unsaved = true;
        Ok(stored.label().to_owned())
    }
}

#[cfg(test)]
mod tests;
