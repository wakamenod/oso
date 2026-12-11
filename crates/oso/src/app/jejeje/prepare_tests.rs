//! The tests of `jejeje-prepare`'s parsing and jobs (ADR 0191), the jobs against stand-in `je`
//! scripts in a scratch directory: no real `je` runs, and no judge is asked anything.
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

use super::{Contest, MAX_CONTESTS, MAX_QUERY, parse_contests, typed_query};

fn contest(id: &str, name: &str, url: &str) -> Contest {
    Contest {
        id: id.to_owned(),
        name: name.to_owned(),
        url: url.to_owned(),
    }
}

#[test]
fn contests_are_read_from_their_lines_and_others_left_out() {
    let text = "Fetching contest list for atcoder...\n\
        abc300 — AtCoder Beginner Contest 300 (https://atcoder.jp/contests/abc300)\n\
        \n\
        arc150 — ARC (Div. 1) 150 (https://atcoder.jp/contests/arc150)  \n\
        1900 — Codeforces Round (Div. 2) (http://codeforces.com/contest/1900)\n\
        No contests found.\n";
    assert_eq!(
        parse_contests(text),
        [
            contest(
                "abc300",
                "AtCoder Beginner Contest 300",
                "https://atcoder.jp/contests/abc300"
            ),
            contest(
                "arc150",
                "ARC (Div. 1) 150",
                "https://atcoder.jp/contests/arc150"
            ),
            contest(
                "1900",
                "Codeforces Round (Div. 2)",
                "http://codeforces.com/contest/1900"
            ),
        ]
    );
}

#[test]
fn a_line_not_of_the_form_is_no_contest() {
    for line in [
        "abc300 - AtCoder (https://atcoder.jp/contests/abc300)",
        "abc 300 — AtCoder (https://atcoder.jp/contests/abc300)",
        " — AtCoder (https://atcoder.jp/contests/abc300)",
        "abc300 —  (https://atcoder.jp/contests/abc300)",
        "abc300 — AtCoder (ftp://atcoder.jp/contests/abc300)",
        "abc300 — AtCoder (https://atcoder.jp/contests/abc300",
        "abc300 — AtCoder https://atcoder.jp/contests/abc300)",
        "abc300 — AtCoder (https://atcoder.jp/a b)",
        "abc300 — AtCoder",
        "../x — AtCoder (https://atcoder.jp/contests/x)",
        "a/b — AtCoder (https://atcoder.jp/contests/b)",
        "abc\u{e9} — AtCoder (https://atcoder.jp/contests/abc)",
    ] {
        assert_eq!(parse_contests(line), [], "{line}");
    }
}

#[test]
fn each_id_is_listed_once_and_at_most_the_cap() {
    let line = |n: usize| format!("c{n} — Contest {n} (https://atcoder.jp/contests/c{n})\n");
    let mut text = line(1);
    text.push_str(&line(1).replace("Contest 1", "Again"));
    for n in 2..=MAX_CONTESTS + 10 {
        text.push_str(&line(n));
    }
    let contests = parse_contests(&text);
    assert_eq!(contests.len(), MAX_CONTESTS);
    assert_eq!(contests[0].name, "Contest 1");
    assert_eq!(contests[1].id, "c2");
}

#[test]
fn a_judge_s_https_page_goes_to_je_else_the_id() {
    let at = contest("abc300", "ABC", "https://atcoder.jp/contests/abc300");
    assert_eq!(at.query(), "https://atcoder.jp/contests/abc300");
    for url in [
        "http://codeforces.com/contest/1900",
        "https://example.com/contests/abc300",
        "https://atcoder.jp:8443/contests/abc300",
    ] {
        assert_eq!(contest("x1", "X", url).query(), "x1", "{url}");
    }
}

#[test]
fn a_row_is_the_name_cut_and_the_id_and_names_its_query() {
    let long = "N".repeat(super::MAX_NAME + 5);
    let listed = super::Listed::of(&[
        contest("abc300", "ABC 300", "https://atcoder.jp/contests/abc300"),
        contest("x1", &long, "http://example.com/x1"),
    ]);
    let cut = format!("{}…  [x1]", "N".repeat(super::MAX_NAME));
    assert_eq!(
        listed.queries,
        [
            (
                "ABC 300  [abc300]".to_owned(),
                "https://atcoder.jp/contests/abc300".to_owned()
            ),
            (cut.clone(), "x1".to_owned()),
        ]
    );
    assert_eq!(listed.query(&cut), Some("x1"));
    assert_eq!(listed.query("abc300"), None, "only a row's whole text");
}

#[test]
fn typed_text_is_one_trimmed_line_of_printable_characters() {
    assert_eq!(typed_query("  abc300 ").as_deref(), Ok("abc300"));
    assert_eq!(
        typed_query("ABC 300 beginner").as_deref(),
        Ok("ABC 300 beginner")
    );
    assert_eq!(typed_query("-V").as_deref(), Ok("-V"), "it goes after --");
    assert_eq!(
        typed_query("  ").unwrap_err(),
        "Nothing to prepare was named"
    );
    for refused in ["a\u{1b}[2Jb", "a\u{202e}b", "a\tb", "a\nb", "a\u{200b}b"] {
        let said = typed_query(refused).unwrap_err();
        assert!(said.starts_with("That holds a character"), "{said}");
        assert!(!said.contains('\u{1b}'), "{said}");
    }
    let long = "a".repeat(MAX_QUERY + 1);
    assert!(typed_query(&long).unwrap_err().contains("longer"));
    assert!(typed_query(&"a".repeat(MAX_QUERY)).is_ok());
}

#[cfg(unix)]
mod jobs {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::super::{ContestsJob, PrepareJob, contests, prepare};
    use crate::app::jejeje::Done;
    use crate::app::jejeje::testing::Stop;

    /// An empty directory of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("oso-jejeje-prepare-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    /// A stand-in `je` in `dir` that runs `body` with `sh`.
    fn stand_in(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("je");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn listed(je: &Path, limit: Duration) -> Result<super::super::Listed, String> {
        let job = ContestsJob {
            number: 3,
            configured: Some(je.to_path_buf()),
            project: None,
            judge: "atcoder",
            limit,
            stop: Arc::new(Stop::default()),
        };
        let mut done = Vec::new();
        contests(&job, &mut |one| done.push(one));
        assert!(job.stop.is_done());
        match done.as_slice() {
            [Done::Contests { number: 3, listed }] => listed.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn contests_runs_je_contests_with_the_judge_and_a_limit_and_cleans_its_lines() {
        let dir = scratch("contests");
        let args = dir.join("args");
        let je = stand_in(
            &dir,
            &format!(
                "echo \"$@\" > '{}'\necho 'Fetching contest list for atcoder...'\n\
                 printf 'abc300 \\342\\200\\224 \\033[1mABC\\033[0m 300\\033]8;;x\\007 (https://atcoder.jp/contests/abc300)\\n'",
                args.display()
            ),
        );
        let listed = listed(&je, Duration::from_secs(10)).unwrap();
        assert_eq!(
            fs::read_to_string(&args).unwrap(),
            "contests --limit 20000 atcoder\n"
        );
        // Its colours taken out and its other controls written out, as `*jejeje*` shows them.
        let row = "ABC 300\\u{1b}]8;;x\\u{7}  [abc300]";
        assert_eq!(
            listed.queries,
            [(
                row.to_owned(),
                "https://atcoder.jp/contests/abc300".to_owned()
            )]
        );
        assert_eq!(listed.rows.len(), 1);
        assert_eq!(listed.rows[0].text(), row);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_long_list_keeps_every_contest_up_to_the_cap() {
        use super::super::MAX_CONTESTS;
        use crate::app::jejeje::results::MAX_SHOWN;
        let dir = scratch("contests-long");
        // As AtCoder's Daily Training lines are, about 118 bytes each, newest first: far past a
        // run's 1 MiB, which held about 8,900 of them.
        let id = |n: usize| format!("adt_all_{n:08}_1");
        let mut text = String::from("Fetching contest list for atcoder...\n");
        for n in 0..MAX_CONTESTS + 10 {
            text.push_str(&format!(
                "{} \u{2014} AtCoder Daily Training ALL {n:08} 18:00start (https://atcoder.jp/contests/{})\n",
                id(n),
                id(n)
            ));
        }
        assert!(text.len() > 2 * MAX_SHOWN, "{}", text.len());
        let listing = dir.join("listing");
        fs::write(&listing, &text).unwrap();
        let je = stand_in(&dir, &format!("cat '{}'", listing.display()));
        let listed = listed(&je, Duration::from_secs(20)).unwrap();
        assert_eq!(listed.rows.len(), MAX_CONTESTS);
        assert_eq!(listed.queries.len(), MAX_CONTESTS);
        let url = |n: usize| format!("https://atcoder.jp/contests/{}", id(n));
        assert_eq!(listed.queries[0].1, url(0));
        assert_eq!(listed.queries[MAX_CONTESTS - 1].1, url(MAX_CONTESTS - 1));
        assert!(
            listed
                .rows
                .iter()
                .all(|row| !row.text().contains("output cut"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_slow_or_empty_list_is_said() {
        let dir = scratch("contests-fail");
        let je = stand_in(&dir, "echo 'Error: network down' >&2; exit 1");
        assert_eq!(
            listed(&je, Duration::from_secs(10)).unwrap_err(),
            "je contests failed (exit status 1): Error: network down"
        );
        let je = stand_in(&dir, "echo 'No contests found.'");
        assert_eq!(
            listed(&je, Duration::from_secs(10)).unwrap_err(),
            "je contests listed no contest of atcoder"
        );
        // Past its limit, its whole group ends: the sleeper it left too.
        let pid = dir.join("pid");
        let je = stand_in(
            &dir,
            &format!("sleep 30 &\necho $! > '{}'\nsleep 30", pid.display()),
        );
        let started = Instant::now();
        assert_eq!(
            listed(&je, Duration::from_millis(300)).unwrap_err(),
            "je contests took more than 0.3 s and was stopped"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(
            crate::app::jejeje::stream::tests::gone(&pid),
            "the sleeper was left running"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    fn prepared(dir: &Path, je: &Path, query: &str) -> (String, Option<String>) {
        let job = PrepareJob {
            configured: Some(je.to_path_buf()),
            project: None,
            directory: dir.to_path_buf(),
            query: query.to_owned(),
            limit: Duration::from_secs(10),
            stop: Arc::new(Stop::default()),
        };
        let mut done = Vec::new();
        prepare(&job, &mut |one| done.push(one));
        assert!(job.stop.is_done());
        match done.pop() {
            Some(Done::Prepared { said, failed }) if done.is_empty() => {
                (said, failed.map(|chunk| chunk.text))
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn prepare_runs_in_the_buffer_s_directory_with_the_query_after_a_double_dash() {
        let dir = scratch("prepare");
        let je = stand_in(&dir, "echo \"$@\" > args\necho 'Contest: ABC 300 (abc300)'");
        let (said, failed) = prepared(&dir, &je, "--help");
        assert_eq!(said, format!("Prepared --help in {}", dir.display()));
        assert_eq!(failed, None, "nothing shows when it is done");
        assert_eq!(
            fs::read_to_string(dir.join("args")).unwrap(),
            "prepare -- --help\n"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_prepare_gives_its_output_cleaned_to_show() {
        let dir = scratch("prepare-fail");
        let je = stand_in(
            &dir,
            "echo 'Fetching contest info...'\nprintf 'bad \\033[2J\\n'\n\
             echo 'Error: Failed to resolve contest query' >&2\nexit 1",
        );
        let (said, failed) = prepared(&dir, &je, "abc999");
        assert_eq!(
            said,
            "je prepare failed (exit status 1): Error: Failed to resolve contest query"
        );
        assert_eq!(
            failed.as_deref(),
            Some(
                "Fetching contest info...\nbad \\u{1b}[2J\n\
                 Error: Failed to resolve contest query\n[je prepare failed: exit status 1]\n"
            )
        );
        // Its output shown is capped, so that the float takes it at once.
        let je = stand_in(&dir, "yes 'a line of output' | head -c 300000\nexit 1");
        let (_, failed) = prepared(&dir, &je, "abc999");
        let failed = failed.unwrap();
        assert!(failed.len() < super::super::MAX_FAILURE_SHOWN + 200);
        assert!(
            failed.contains("[output cut at 64 KiB]"),
            "{}",
            &failed[failed.len() - 200..]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_stopped_before_its_turn_starts_nothing() {
        let dir = scratch("stopped");
        let ran = dir.join("ran");
        let je = stand_in(&dir, &format!("touch '{}'", ran.display()));
        let stop = Arc::new(Stop::default());
        stop.ask();
        let job = ContestsJob {
            number: 1,
            configured: Some(je.clone()),
            project: None,
            judge: "atcoder",
            limit: Duration::from_secs(10),
            stop: stop.clone(),
        };
        let mut done = Vec::new();
        contests(&job, &mut |one| done.push(one));
        let job = PrepareJob {
            configured: Some(je),
            project: None,
            directory: dir.clone(),
            query: "abc300".to_owned(),
            limit: Duration::from_secs(10),
            stop,
        };
        prepare(&job, &mut |one| done.push(one));
        assert!(
            matches!(
                &done[..],
                [
                    Done::Contests { listed: Err(_), .. },
                    Done::Prepared {
                        failed: Some(_),
                        ..
                    }
                ]
            ),
            "{done:?}"
        );
        assert!(!ran.exists(), "je was started");
        fs::remove_dir_all(&dir).unwrap();
    }
}
