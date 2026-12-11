//! `[git]`: what git's runs with the repository's hooks are given, `pass_env`, the names of
//! variables passed on from oso's own environment (ADR 0127, step 1b); and the branches work
//! has landed in once it is in them, `landing` and `[[git.repository]]` (ADR 0275).
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::paths::user_path;
use super::problems::{Found, cut, quoted};
use super::terminal::{env, refused};
use super::{table, type_name, unknown};
use crate::sessions::worktree::landing::plain_branch;

/// The most branches one `landing` names.
pub(super) const MAX_LANDING: usize = 16;
/// The most `[[git.repository]]` tables read.
pub(super) const MAX_REPOSITORIES: usize = 64;
/// The longest `[[git.repository]] root`, in bytes.
pub(super) const MAX_REPOSITORY_ROOT: usize = 1024;

/// `[git]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitSettings {
    /// `pass_env`: names of variables passed on from oso's own environment to a run of git
    /// whose hooks run, beside the process module's allowlist and the SSH agent's and GnuPG's.
    pub pass_env: Option<Vec<String>>,
    /// `landing`: the branches a remote's work has landed in once it is in one of them (ADR
    /// 0275), as written. `None` when it is not set: `main` and `master`, else the branch the
    /// remote's `HEAD` names.
    pub landing: Option<Vec<String>>,
    /// `[[git.repository]]`: a repository's own `landing`, in the order written.
    pub repositories: Vec<RepositoryGit>,
}

/// One `[[git.repository]]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryGit {
    /// `root`: the repository's main checkout, as written: an absolute path, or one starting
    /// with `~/`.
    pub root: String,
    /// `landing`: its landing branches, in place of `[git] landing`.
    pub landing: Vec<String>,
}

/// `[git]`.
pub(super) fn git(value: &Spanned<DeValue<'_>>, found: &mut Found) -> GitSettings {
    let mut git = GitSettings::default();
    let Some(entries) = table(value, "[git]", found) else {
        return git;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "pass_env" => git.pass_env = env(value, "[git] pass_env", git_refused, found),
            "landing" => git.landing = landing(value, "[git] landing", found),
            "repository" => git.repositories = repositories(value, found),
            other => unknown(found, name.span().start, other, "[git]"),
        }
    }
    git
}

/// The `[[git.repository]]` tables in `value`, each with a root and a landing list; one that
/// lacks either is reported and skipped.
fn repositories(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<RepositoryGit> {
    let label = "[[git.repository]]";
    let DeValue::Array(items) = value.get_ref() else {
        let what = type_name(value.get_ref());
        found.at(
            value.span().start,
            format_args!("{label} takes tables, not {what}"),
        );
        return Vec::new();
    };
    let mut kept = Vec::new();
    for item in items {
        let Some(entries) = table(item, label, found) else {
            continue;
        };
        let (mut root, mut branches) = (None, None);
        for (name, value) in entries {
            match name.get_ref().as_ref() {
                "root" => {
                    let what = "a main checkout's";
                    root = user_path(
                        value,
                        "[[git.repository]] root",
                        what,
                        MAX_REPOSITORY_ROOT,
                        found,
                    );
                }
                "landing" => branches = landing(value, "[[git.repository]] landing", found),
                other => unknown(found, name.span().start, other, label),
            }
        }
        let at = item.span().start;
        match (root, branches) {
            (Some(root), Some(landing)) if kept.len() < MAX_REPOSITORIES => {
                kept.push(RepositoryGit { root, landing });
            }
            (Some(_), Some(_)) => {
                found.at(
                    at,
                    format_args!(
                        "{label} is read at most {MAX_REPOSITORIES} times, the rest skipped"
                    ),
                );
                break;
            }
            _ => found.at(
                at,
                format_args!("{label} takes a root and a landing list, skipped"),
            ),
        }
    }
    kept
}

/// A list of branch names, called `label` in a message: each a branch git takes, at most
/// [`MAX_LANDING`], repeats dropped. `None` when it is no list.
fn landing(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<Vec<String>> {
    let DeValue::Array(items) = value.get_ref() else {
        let what = type_name(value.get_ref());
        found.at(
            value.span().start,
            format_args!("{label} takes a list of branch names, not {what}"),
        );
        return None;
    };
    let mut names: Vec<String> = Vec::new();
    for item in items {
        let at = item.span().start;
        let DeValue::String(name) = item.get_ref() else {
            let what = type_name(item.get_ref());
            found.at(at, format_args!("{label} takes branch names, not {what}"));
            continue;
        };
        if !plain_branch(name) {
            let name = quoted(cut(name));
            found.at(
                at,
                format_args!("{label} {name} is not a branch name, skipped"),
            );
        } else if names.len() == MAX_LANDING {
            let max = MAX_LANDING;
            found.at(
                at,
                format_args!("{label} takes at most {max} branches, the rest skipped"),
            );
            break;
        } else if !names.iter().any(|kept| kept == name.as_ref()) {
            names.push(name.as_ref().to_owned());
        }
    }
    Some(names)
}

/// Why `name` cannot be passed on to git's hooks, if it cannot: as [`refused`] says, and git's
/// own variables are oso's to set, as one could send git to another repository. On Windows,
/// whose names ignore case, so does this.
fn git_refused(name: &str) -> Option<&'static str> {
    let upper = name.to_ascii_uppercase();
    let own = if cfg!(windows) { upper.as_str() } else { name };
    if own.starts_with("GIT_") {
        Some("git's own variables are oso's to set")
    } else {
        refused(name)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fixture, messages};
    use super::{RepositoryGit, plain_branch};

    #[test]
    fn landing_and_a_repository_s_own_are_read() {
        let f = Fixture::new();
        let loaded = f.parse(
            "[git]\nlanding = [\"main\", \"release/1.x\", \"main\"]\n\n\
             [[git.repository]]\nroot = \"~/src/service\"\nlanding = [\"production\"]\n",
        );
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let git = &loaded.settings.git;
        assert_eq!(
            git.landing.as_deref(),
            Some(&["main".to_owned(), "release/1.x".to_owned()][..])
        );
        assert_eq!(
            git.repositories,
            [RepositoryGit {
                root: "~/src/service".into(),
                landing: vec!["production".into()],
            }]
        );
    }

    #[test]
    fn bad_branches_and_incomplete_repositories_are_reported_and_skipped() {
        let f = Fixture::new();
        let loaded = f.parse(
            "[git]\nlanding = [\"main\", \"-x\", \"a..b\", 3]\n\n\
             [[git.repository]]\nroot = \"relative\"\nlanding = [\"main\"]\n\n\
             [[git.repository]]\nlanding = [\"main\"]\nother = 1\n",
        );
        let said = messages(&loaded);
        assert_eq!(said.len(), 7, "{said:?}");
        assert!(said[0].contains("\"-x\" is not a branch name"), "{said:?}");
        assert!(
            said[1].contains("\"a..b\" is not a branch name"),
            "{said:?}"
        );
        assert!(
            said[2].contains("takes branch names, not a number"),
            "{said:?}"
        );
        // Each table's own message is at its start, before what is in it.
        assert!(said[3].starts_with("4:1:") && said[3].contains("a root and a landing list"));
        assert!(said[4].contains("takes an absolute path"), "{said:?}");
        assert!(said[5].starts_with("8:1:") && said[5].contains("a root and a landing list"));
        assert!(said[6].contains("unknown name \"other\""), "{said:?}");
        let git = &loaded.settings.git;
        assert_eq!(git.landing.as_deref(), Some(&["main".to_owned()][..]));
        assert!(git.repositories.is_empty());
    }

    #[test]
    fn a_plain_branch_is_one_a_refspec_carries_as_it_is() {
        for name in ["main", "release/1.x", "prod_2"] {
            assert!(plain_branch(name), "{name}");
        }
        for name in [
            "", "-x", "a..b", "a/", ".a", "a.lock", "a:b", "a*", "a b", "ü",
        ] {
            assert!(!plain_branch(name), "{name}");
        }
    }
}
