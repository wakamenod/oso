//! `jejeje-submit` before the browser (ADR 0227): the task's submit page on AtCoder, from the
//! task's address `.je-meta.json` gives, and the languages a file's extension suggests.
//!
//! Must not depend on: the editor or the browser; [`submit_page`] reads the disk, so it runs on
//! jejeje's thread.
//!
//! - Only AtCoder is filled, at [`ORIGIN`]; another judge's task is said, not opened. The
//!   contest's and the task's ids are taken only as letters, digits, `_` and `-`, so that the
//!   page's address and path are oso's own text.
//! - A dev build may take another origin from `OSO_DEV_JUDGE_ORIGIN`, `http://127.0.0.1:PORT`
//!   only, for a stand-in page in checks; a release build has no such name.
//! - What the browser checks of a page's address, and the languages' order, are kept here, with
//!   no browser type, so that their tests run in every build, CI's with no browser among them;
//!   only `browser::submit` calls them.

use super::{Done, MAX_SAID, Run};
use crate::git::printable;

/// AtCoder, the only judge whose submit page is filled.
pub(crate) const ORIGIN: &str = "https://atcoder.jp";
/// The most bytes of code put in a page: what AtCoder takes.
pub(crate) const MAX_CODE: usize = 512 * 1024;
/// The longest id of a contest or a task taken.
const MAX_ID: usize = 64;

/// The submit page of one AtCoder task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SubmitPage {
    /// The page's origin: [`ORIGIN`], or a dev build's stand-in.
    pub(crate) origin: String,
    /// `/contests/<contest>/submit`, the path the page must be at.
    pub(crate) path: String,
    /// The task's id, which the form's task select takes.
    pub(crate) task: String,
}

#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser fills a page")
)]
impl SubmitPage {
    /// The page's address, the task picked in its form.
    pub(crate) fn address(&self) -> String {
        format!("{}{}?taskScreenName={}", self.origin, self.path, self.task)
    }

    /// Whether `address` is this page, whatever its query and fragment.
    pub(crate) fn is_at(&self, address: &str) -> bool {
        (address.strip_prefix(&self.origin))
            .map(|rest| &rest[..rest.find(['?', '#']).unwrap_or(rest.len())])
            .is_some_and(|path| path == self.path)
    }

    /// Whether `address` is the judge's sign-in page, where it sends a person not signed in.
    pub(crate) fn is_sign_in(&self, address: &str) -> bool {
        (address.strip_prefix(&self.origin)).is_some_and(|rest| {
            rest == "/login" || rest.starts_with("/login?") || rest.starts_with("/login#")
        })
    }
}

/// The origin whose submit page is filled: [`ORIGIN`], but in a dev build `OSO_DEV_JUDGE_ORIGIN`
/// if it is `http://127.0.0.1:PORT`, for a stand-in page.
pub(crate) fn origin() -> String {
    #[cfg(feature = "dev")]
    {
        if let Ok(origin) = std::env::var("OSO_DEV_JUDGE_ORIGIN")
            && (origin.strip_prefix("http://127.0.0.1:")).is_some_and(|port| {
                !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
            })
        {
            return origin;
        }
    }
    ORIGIN.to_owned()
}

/// The submit page of the task at `url`, an AtCoder task's address,
/// `https://atcoder.jp/contests/<contest>/tasks/<task>`, on `origin`; `None` for any other.
pub(crate) fn of_task(url: &str, origin: &str) -> Option<SubmitPage> {
    let rest = url.strip_prefix(ORIGIN)?.strip_prefix("/contests/")?;
    let rest = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    let mut parts = rest.split('/');
    let (contest, tasks, task) = (parts.next()?, parts.next()?, parts.next()?);
    let more = parts.next().is_some_and(|part| !part.is_empty()) || parts.next().is_some();
    if tasks != "tasks" || more || !id(contest) || !id(task) {
        return None;
    }
    Some(SubmitPage {
        origin: origin.to_owned(),
        path: format!("/contests/{contest}/submit"),
        task: task.to_owned(),
    })
}

/// Whether `text` is an id oso puts in an address: letters, digits, `_` and `-`.
fn id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ID
        && (text.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The task's submit page, from `.je-meta.json`, on the thread: else what to say.
pub(super) fn submit_page(run: &Run, number: u64) -> Done {
    let found = super::problem_page(run);
    let shown_dir = || printable(&run.directory.to_string_lossy(), MAX_SAID);
    let judge = match found {
        Ok(judge) => judge,
        // An address the file gives is not copied here: there is nothing to submit to.
        Err(super::Done::Copied { said, .. }) => return Done::Said(said),
        Err(done) => return done,
    };
    if let Some(task) = judge.missing_task {
        return Done::Said(format!(
            "No task {task} in the contest: run this from the task's directory, not {}",
            shown_dir()
        ));
    }
    match of_task(&judge.url, &origin()) {
        Some(page) => Done::SubmitPage { number, page },
        None => Done::Said(format!(
            "Only AtCoder's tasks are submitted from oso; not {}",
            printable(&judge.url, MAX_SAID)
        )),
    }
}

/// What a language's label starts with for the file extension `extension`, as jejeje.el
/// suggests one: C++ for `.cpp`, Rust for `.rs`, and so on.
#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser fills a page")
)]
pub(crate) fn suggested(extension: &str) -> Option<&'static str> {
    Some(match extension.to_ascii_lowercase().as_str() {
        "cpp" | "cc" | "cxx" => "C++",
        "c" => "C",
        "py" => "Python",
        "rb" => "Ruby",
        "rs" => "Rust",
        "hs" => "Haskell",
        "java" => "Java",
        "go" => "Go",
        "js" => "JavaScript",
        "ts" => "TypeScript",
        "kt" => "Kotlin",
        "cs" => "C#",
        "d" => "D",
        _ => return None,
    })
}

/// Whether the label `label` is of the language `name`: it starts with it, then a space, a
/// bracket or nothing, so that `C` is not `C++` nor `C#`, and `Java` not `JavaScript`.
fn is_of(label: &str, name: &str) -> bool {
    let Some(rest) = label.get(..name.len()) else {
        return false;
    };
    rest.eq_ignore_ascii_case(name)
        && matches!(label[name.len()..].chars().next(), None | Some(' ' | '('))
}

/// The order of `labels` in the language prompt, as indices: `last`, the label picked last for
/// the extension, first, then those of the language `suggested` names, then the rest, each in
/// the page's order.
#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(dead_code, reason = "only a build with the browser fills a page")
)]
pub(crate) fn order(labels: &[&str], last: Option<&str>, suggested: Option<&str>) -> Vec<usize> {
    let rank = |label: &str| {
        if Some(label) == last {
            0
        } else if suggested.is_some_and(|name| is_of(label, name)) {
            1
        } else {
            2
        }
    };
    let mut indices: Vec<usize> = (0..labels.len()).collect();
    indices.sort_by_key(|&i| rank(labels[i]));
    indices
}

#[cfg(test)]
mod tests {
    use super::{ORIGIN, SubmitPage, of_task, order, suggested};

    #[test]
    fn only_an_atcoder_task_s_address_gives_its_submit_page() {
        let page = of_task("https://atcoder.jp/contests/abc300/tasks/abc300_a", ORIGIN).unwrap();
        assert_eq!(
            page,
            SubmitPage {
                origin: ORIGIN.into(),
                path: "/contests/abc300/submit".into(),
                task: "abc300_a".into(),
            }
        );
        assert_eq!(
            page.address(),
            "https://atcoder.jp/contests/abc300/submit?taskScreenName=abc300_a"
        );
        // A query, a fragment or a slash after the task is no matter.
        for url in [
            "https://atcoder.jp/contests/abc300/tasks/abc300_a?lang=ja",
            "https://atcoder.jp/contests/abc300/tasks/abc300_a/",
            "https://atcoder.jp/contests/abc300/tasks/abc300_a#x",
        ] {
            assert_eq!(of_task(url, ORIGIN).as_ref(), Some(&page), "{url}");
        }
        // The stand-in's origin, in a dev build's check.
        let dev = of_task(
            "https://atcoder.jp/contests/abc300/tasks/abc300_a",
            "http://127.0.0.1:8000",
        )
        .unwrap();
        assert_eq!(
            dev.address(),
            "http://127.0.0.1:8000/contests/abc300/submit?taskScreenName=abc300_a"
        );
        for url in [
            "http://atcoder.jp/contests/abc300/tasks/abc300_a",
            "https://atcoder.jp.example/contests/abc300/tasks/abc300_a",
            "https://atcoder.jp@x/contests/abc300/tasks/abc300_a",
            "https://codeforces.com/contest/1900/problem/A",
            "https://atcoder.jp/contests/abc300",
            "https://atcoder.jp/contests/abc300/tasks",
            "https://atcoder.jp/contests/abc300/tasks/abc300_a/editorial",
            "https://atcoder.jp/contests/abc300/submissions/abc300_a",
            "https://atcoder.jp/contests/a%2Fb/tasks/abc300_a",
            "https://atcoder.jp/contests/../tasks/abc300_a",
            "https://atcoder.jp/contests/abc300/tasks/a.b",
        ] {
            assert_eq!(of_task(url, ORIGIN), None, "{url}");
        }
        let long = format!("https://atcoder.jp/contests/{}/tasks/a", "x".repeat(65));
        assert_eq!(of_task(&long, ORIGIN), None);
    }

    #[test]
    fn the_page_is_told_by_its_origin_and_path_and_the_sign_in_page_apart() {
        let page = of_task("https://atcoder.jp/contests/abc300/tasks/abc300_a", ORIGIN).unwrap();
        assert!(page.is_at("https://atcoder.jp/contests/abc300/submit"));
        assert!(page.is_at("https://atcoder.jp/contests/abc300/submit?taskScreenName=abc300_b"));
        assert!(!page.is_at("https://atcoder.jp/contests/abc300/submit/x"));
        assert!(!page.is_at("https://atcoder.jp/contests/abc301/submit"));
        assert!(!page.is_at("https://atcoder.jp.evil/contests/abc300/submit"));
        assert!(!page.is_at("http://atcoder.jp/contests/abc300/submit"));
        assert!(page.is_sign_in(
            "https://atcoder.jp/login?continue=https%3A%2F%2Fatcoder.jp%2Fcontests%2Fabc300%2Fsubmit"
        ));
        assert!(page.is_sign_in("https://atcoder.jp/login"));
        assert!(!page.is_sign_in("https://atcoder.jp/loginx"));
        assert!(!page.is_sign_in("https://example.com/login"));
    }

    #[test]
    fn the_last_language_comes_first_then_those_the_extension_suggests() {
        let labels = [
            "C# 11.0 (.NET 7.0.7)",
            "C++ 20 (gcc 12.2)",
            "C (gcc 12.2.0)",
            "Java (OpenJDK 17)",
            "JavaScript (Node.js 18.16.1)",
            "Python (CPython 3.11.4)",
            "Python (PyPy 3.10-v7.3.12)",
            "C++ 23 (Clang 16.0.6)",
        ];
        assert_eq!(
            order(&labels, None, suggested("cpp")),
            [1, 7, 0, 2, 3, 4, 5, 6]
        );
        assert_eq!(
            order(&labels, None, suggested("c")),
            [2, 0, 1, 3, 4, 5, 6, 7]
        );
        assert_eq!(
            order(&labels, None, suggested("java")),
            [3, 0, 1, 2, 4, 5, 6, 7]
        );
        assert_eq!(
            order(&labels, Some("Python (PyPy 3.10-v7.3.12)"), suggested("PY")),
            [6, 5, 0, 1, 2, 3, 4, 7]
        );
        assert_eq!(
            order(&labels, None, suggested("txt")),
            [0, 1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(suggested("rs"), Some("Rust"));
    }
}
