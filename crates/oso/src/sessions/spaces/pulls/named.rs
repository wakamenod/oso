//! Which pull request the person named at `+`'s prompt, and in which repository of the space
//! (ADR 0275, as amended in ADR 0243): `NUMBER`, `REPO#NUMBER` or the pull request's address.
//!
//! Must not depend on: threads, the UI, `app` or processes; what the repositories' remotes name
//! is given.
//!
//! - `REPO` is the repository's name in the space, as `*Spaces*` shows it, else its name on
//!   GitHub; letter case counts only where it tells two apart. `OWNER/REPO` and an address name
//!   the repository on GitHub that a remote names, never just its last part.
//! - What names none, or more than one, is refused with the names that do.

use crate::git::printable;

/// The largest pull request number taken, as `space_pull_add`'s schema says.
const MAX_NUMBER: u64 = 999_999_999;
/// The most characters of what was typed that a refusal says again.
const MAX_SAID: usize = 60;

/// What the person typed: the repository, if any was named, and the number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub repo: Option<Wanted>,
    pub number: u64,
}

/// A repository as the person named it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// By one name, in the space or on GitHub.
    Called(String),
    /// By its owner and name on GitHub, and its host, if given.
    OnGithub {
        host: Option<String>,
        owner: String,
        name: String,
    },
}

/// A repository of the space: its name there, and the one its remote names on GitHub,
/// `HOST/OWNER/NAME`, if that is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub github: Option<String>,
}

/// What the person typed at `+`'s prompt; `None` if it names no pull request.
pub fn parse_added(text: &str) -> Option<Typed> {
    let text = text.trim();
    if let Some(address) = text.strip_prefix("https://") {
        return parse_address(address);
    }
    let (repo, number) = match text.rsplit_once('#') {
        Some((repo, number)) => (Some(repo.trim()).filter(|repo| !repo.is_empty()), number),
        None => (None, text),
    };
    let parts: Vec<&str> = repo.map_or_else(Vec::new, |repo| repo.split('/').collect());
    let repo = match parts[..] {
        [] => None,
        [name] => Some(Wanted::Called(name.to_owned())),
        [owner, name] => Some(on_github(None, owner, name)?),
        [host, owner, name] => Some(on_github(Some(host), owner, name)?),
        _ => return None,
    };
    let number = number_of(number)?;
    Some(Typed { repo, number })
}

/// `HOST/OWNER/REPO/pull/N` with or without a tail, such as `/files`, `?w=1` or a comment's
/// `#issuecomment-1`.
fn parse_address(address: &str) -> Option<Typed> {
    let path = address.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').collect();
    let [host, owner, name, "pull", number, ..] = parts[..] else {
        return None;
    };
    Some(Typed {
        repo: Some(on_github(Some(host), owner, name)?),
        number: number_of(number)?,
    })
}

fn on_github(host: Option<&str>, owner: &str, name: &str) -> Option<Wanted> {
    let given = [host.unwrap_or("host"), owner, name];
    (given.iter().all(|part| !part.is_empty())).then(|| Wanted::OnGithub {
        host: host.map(str::to_owned),
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

fn number_of(text: &str) -> Option<u64> {
    let number = text.trim().parse::<u64>().ok()?;
    (1..=MAX_NUMBER).contains(&number).then_some(number)
}

impl Wanted {
    /// Whether `github`, `HOST/OWNER/NAME`, is the one named.
    fn is(&self, github: &str) -> bool {
        let mut parts = github.splitn(3, '/');
        let mut next = || parts.next().unwrap_or_default();
        let (at, of, called) = (next(), next(), next());
        match self {
            Self::Called(name) => called.eq_ignore_ascii_case(name),
            Self::OnGithub { host, owner, name } => {
                (host.as_ref()).is_none_or(|host| host.eq_ignore_ascii_case(at))
                    && of.eq_ignore_ascii_case(owner)
                    && called.eq_ignore_ascii_case(name)
            }
        }
    }

    /// As a refusal says it.
    fn said(&self) -> String {
        let said = match self {
            Self::Called(name) => name.clone(),
            Self::OnGithub { host, owner, name } => {
                let host = host.as_ref().map_or_else(String::new, |h| format!("{h}/"));
                format!("{host}{owner}/{name}")
            }
        };
        printable(&said, MAX_SAID)
    }
}

/// The repository of `names`, a space's, that `wanted` means whatever their remotes name: the
/// one of that very name there, or the only one when none was named.
pub fn at_once(wanted: Option<&Wanted>, names: &[String]) -> Option<usize> {
    match wanted {
        None => (names.len() == 1).then_some(0),
        Some(Wanted::Called(called)) => names.iter().position(|name| name == called),
        Some(Wanted::OnGithub { .. }) => None,
    }
}

/// Which of `repos`, a space's, `wanted` means.
///
/// # Errors
///
/// Why none, or more than one, is meant, and then the names that can be typed.
pub fn which(wanted: Option<&Wanted>, repos: &[Named]) -> Result<usize, Vec<String>> {
    let names: Vec<String> = repos.iter().map(|repo| repo.name.clone()).collect();
    if let Some(at) = at_once(wanted, &names) {
        return Ok(at);
    }
    let Some(wanted) = wanted else {
        let said = format!(
            "the space has {} repositories: type REPO#NUMBER",
            names.len()
        );
        return Err(vec![said, all_names(repos)]);
    };
    let on_github =
        |repo: &Named, same: &dyn Fn(&str) -> bool| repo.github.as_deref().is_some_and(same);
    let among = |fits: &dyn Fn(&Named) -> bool| -> Vec<usize> {
        (repos.iter().enumerate())
            .filter(|(_, repo)| fits(repo))
            .map(|(at, _)| at)
            .collect()
    };
    let meant = match wanted {
        Wanted::Called(called) => {
            let last = format!("/{called}");
            let exact = among(&|repo| on_github(repo, &|github| github.ends_with(&last)));
            if exact.is_empty() {
                among(&|repo| {
                    repo.name.eq_ignore_ascii_case(called) || on_github(repo, &|g| wanted.is(g))
                })
            } else {
                exact
            }
        }
        Wanted::OnGithub { .. } => among(&|repo| on_github(repo, &|github| wanted.is(github))),
    };
    let said = wanted.said();
    match meant[..] {
        [at] => Ok(at),
        // Two checkouts of one repository: its pull request is the same from either.
        [first, ..]
            if meant
                .iter()
                .all(|&at| same_github(&repos[first], &repos[at])) =>
        {
            Ok(first)
        }
        [] => {
            let said = match wanted {
                Wanted::Called(_) => format!("no repository of the space is called {said}"),
                Wanted::OnGithub { .. } => {
                    format!("no repository of the space is {said} on GitHub")
                }
            };
            Err(vec![said, all_names(repos)])
        }
        _ => {
            let several = meant.iter().map(|&at| shown(&repos[at]));
            let several = several.collect::<Vec<_>>().join(", ");
            Err(vec![format!("{said} may be each of {several}")])
        }
    }
}

fn same_github(one: &Named, other: &Named) -> bool {
    let (Some(one), Some(other)) = (&one.github, &other.github) else {
        return false;
    };
    one.eq_ignore_ascii_case(other)
}

/// The space's repositories, as they can be typed.
fn all_names(repos: &[Named]) -> String {
    let names: Vec<String> = repos.iter().map(shown).collect();
    format!("Its repositories: {}", names.join(", "))
}

/// A repository's name, with its owner and name on GitHub where that calls it otherwise.
fn shown(repo: &Named) -> String {
    let name = printable(&repo.name, MAX_SAID);
    let Some((_, github)) = repo.github.as_deref().and_then(|g| g.split_once('/')) else {
        return name;
    };
    if github.ends_with(&format!("/{}", repo.name)) {
        return name;
    }
    format!("{name} ({})", printable(github, MAX_SAID))
}

#[cfg(test)]
mod tests;
