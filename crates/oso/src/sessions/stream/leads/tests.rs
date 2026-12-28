//! Where a path leads, on the disk, and a look that hangs.
//!
//! Must not depend on: a process or the UI.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[cfg(unix)]
use super::{About, Kind, Part, Target, asked_again};
use super::{Leads, Looks, Places, WITHIN, looking_by};
use crate::sessions::driver::Lines;
use crate::sessions::driver::event::ask::{Named, Paths};
use crate::sessions::native::asks::Made;
use crate::sessions::stream::{Out, Requested, asked};

/// A directory of the test's own, gone with it: a project, `src` in it, and what is beside it.
struct Scratch(PathBuf);

impl Scratch {
    /// `name` tells it from another test's.
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("oso-leads-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        for made in ["proj/src", "proj/.git", "out"] {
            std::fs::create_dir_all(at.join(made)).unwrap();
        }
        let at = std::fs::canonicalize(at).unwrap();
        for file in ["proj/src/real.rs", "out/plan.md"] {
            std::fs::write(at.join(file), "x").unwrap();
        }
        Self(at)
    }

    fn project(&self) -> PathBuf {
        self.0.join("proj")
    }

    fn leads(&self, path: &str) -> Option<Leads> {
        let project = self.project();
        (Places::of(&project, None).unwrap()).leads(path, &[])
    }

    /// The target `at`, from the scratch directory.
    #[cfg(unix)]
    fn target(&self, at: &str) -> Target {
        let below = at.strip_prefix("proj/").map(str::to_owned);
        Target {
            path: self.0.join(at).to_str().unwrap().to_owned(),
            project: below.clone(),
            below,
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn link(to: impl AsRef<Path>, at: PathBuf) {
    std::os::unix::fs::symlink(to, at).unwrap();
}

/// The request of a call of `tool` with `input`, looked up by `looks`.
fn requested(looks: &mut Looks, tool: &str, input: &Value) -> Requested {
    let line = json!({ "type": "control_request", "request_id": "q", "request": {
        "subtype": "can_use_tool", "tool_name": tool, "tool_use_id": "t", "input": input,
    } });
    let mut requested = asked(Lines::Claude, line.to_string().as_bytes(), 1).unwrap();
    looks.add_to(&mut requested);
    requested
}

fn shown(requested: &Requested) -> &str {
    match &requested.made {
        Made::Call(block) => &block.body().text,
        _ => panic!("no call's"),
    }
}

#[test]
fn a_path_that_leads_where_it_says_says_nothing() {
    let scratch = Scratch::new("1");
    let whole = scratch.project().join("src/real.rs");
    let outside = scratch.0.join("out/plan.md");
    for path in [
        "src/real.rs",
        "./src/../src/real.rs",
        "src/new.rs",
        "none/such/new.rs",
        ".",
        "../out/plan.md",
        whole.to_str().unwrap(),
        outside.to_str().unwrap(),
    ] {
        assert_eq!(scratch.leads(path), None, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_followed_to_where_it_leads() {
    let scratch = Scratch::new("2");
    let project = scratch.project();
    link("../out/plan.md", project.join("plan.md"));
    link(scratch.0.join("out"), project.join("far"));
    link("src/real.rs", project.join("old.rs"));
    link("old.rs", project.join("older.rs"));
    link("../out/none.txt", project.join("nowhere"));
    link("none/deep", project.join("nowhere-here"));
    link("loop-b", project.join("loop-a"));
    link("loop-a", project.join("loop-b"));
    link(&project, scratch.0.join("out/back"));
    for (path, to) in [
        ("plan.md", "out/plan.md"),
        ("far/plan.md", "out/plan.md"),
        // Not there yet, but the link's directory is.
        ("far/new.txt", "out/new.txt"),
        ("old.rs", "proj/src/real.rs"),
        ("older.rs", "proj/src/real.rs"),
    ] {
        let target = scratch.target(to);
        assert_eq!(scratch.leads(path), Some(Leads::To(target)), "{path}");
    }
    let nowhere = |at| Some(Leads::Nowhere(scratch.target(at)));
    assert_eq!(scratch.leads("nowhere"), nowhere("out/none.txt"));
    assert_eq!(scratch.leads("nowhere-here"), nowhere("proj/none/deep"));
    // `..` goes by the text, as the backends have it: not to beside the target.
    assert_eq!(scratch.leads("far/../src/real.rs"), None);
    assert_eq!(scratch.leads("loop-a"), Some(Leads::Unknown));
    // From outside into the project, and to the project itself.
    let back = scratch.0.join("out/back");
    let leads = scratch.leads(back.join("src/real.rs").to_str().unwrap());
    assert_eq!(leads, Some(Leads::To(scratch.target("proj/src/real.rs"))));
    let leads = scratch.leads(back.to_str().unwrap());
    let Some(Leads::To(to)) = leads else {
        panic!("{leads:?}");
    };
    assert_eq!(to.below.as_deref(), Some("."));
}

/// A session's directory that is itself reached through a link is no link of the call's.
#[cfg(unix)]
#[test]
fn the_sessions_own_directory_may_be_a_link() {
    let scratch = Scratch::new("3");
    link(scratch.project(), scratch.0.join("named"));
    let named = scratch.0.join("named");
    let places = Places::of(&named, None).unwrap();
    assert_eq!(places.leads("src/real.rs", &[]), None);
    let whole = named.join("src/real.rs");
    assert_eq!(places.leads(whole.to_str().unwrap(), &[]), None);
}

/// A session below its project: what leads elsewhere in the project is in it, and not below the session.
#[cfg(unix)]
#[test]
fn a_session_below_its_project_has_two_bounds() {
    let scratch = Scratch::new("4");
    std::fs::create_dir(scratch.project().join("part")).unwrap();
    link("../src/real.rs", scratch.project().join("part/r.rs"));
    let directory = scratch.project().join("part");
    let places = Places::of(&directory, Some(&scratch.project())).unwrap();
    let Some(Leads::To(to)) = places.leads("r.rs", &[]) else {
        panic!("no link");
    };
    assert_eq!((to.below, to.project), (None, Some("src/real.rs".into())));
}

/// The system's own links at the root say nothing.
#[cfg(target_os = "macos")]
#[test]
fn the_systems_own_links_are_none() {
    let scratch = Scratch::new("5");
    for path in ["/tmp", "/etc/hosts", "/tmp/oso-none-such", "/var"] {
        assert_eq!(scratch.leads(path), None, "{path}");
    }
}

#[test]
fn a_path_the_request_gives_otherwise_is_not_known() {
    let scratch = Scratch::new("6");
    let project = scratch.project();
    let places = Places::of(&project, None).unwrap();
    let whole = |at: &str| vec![project.join(at).to_str().unwrap().to_owned()];
    assert_eq!(places.leads("src/real.rs", &whole("src/real.rs")), None);
    assert_eq!(
        places.leads("src/real.rs", &whole("other/src/real.rs")),
        Some(Leads::Unknown)
    );
    // `~` is a name where the request says so, and else may be the home directory.
    assert_eq!(places.leads("~/x", &whole("~/x")), None);
    assert_eq!(places.leads("~/x", &[]), Some(Leads::Unknown));
}

/// A link that leads out has its row under the path of whatever reads, searches or changes files; one that
/// stays in the project only that of a change; and both are with what the call acts on.
#[cfg(unix)]
#[test]
fn a_links_row_is_under_its_path() {
    let scratch = Scratch::new("7");
    link("../out/plan.md", scratch.project().join("plan.md"));
    link("src/real.rs", scratch.project().join("old.rs"));
    let mut looks = Looks::new(&scratch.project(), None);
    let edit = |file: &str| {
        let file = scratch.project().join(file);
        json!({ "file_path": file, "old_string": "a", "new_string": "b" })
    };
    let out = scratch.0.join("out/plan.md");
    let out = format!("A link: it leads to {}, outside the project", out.display());
    let asked = requested(&mut looks, "Edit", &edit("plan.md"));
    let lines: Vec<&str> = shown(&asked).lines().collect();
    assert_eq!(lines[1..], [out.as_str(), "- a", "+ b"]);
    assert_eq!(asked.asked.acts.as_ref().unwrap().leads.len(), 1);
    let asked = requested(&mut looks, "Edit", &edit("old.rs"));
    let row = "A link: it leads to src/real.rs, in the project";
    assert_eq!(shown(&asked).lines().nth(1), Some(row));
    let read = |file: &str| json!({ "file_path": scratch.project().join(file) });
    let asked = requested(&mut looks, "Read", &read("plan.md"));
    assert!(shown(&asked).ends_with(&out), "{}", shown(&asked));
    let asked = requested(&mut looks, "Read", &read("old.rs"));
    assert!(!shown(&asked).contains("A link"), "{}", shown(&asked));
    assert_eq!(asked.asked.acts.as_ref().unwrap().leads.len(), 1);
    let asked = requested(&mut looks, "Edit", &edit("src/real.rs"));
    assert!(!shown(&asked).contains("A link"), "{}", shown(&asked));
    // A command's paths are not looked up.
    let command = json!({ "command": "cat plan.md", "path": "plan.md" });
    let asked = requested(&mut looks, "Bash", &command);
    assert!(!shown(&asked).contains("A link"), "{}", shown(&asked));
}

/// The row is under the path's own field, though another before it has the same text: on Claude Code, and on
/// opencode, where what would run and what the agent wrote each have theirs.
#[cfg(unix)]
#[test]
fn a_row_is_under_the_path_and_not_under_the_same_text() {
    use crate::sessions::driver::event::ask::Shown;
    let scratch = Scratch::new("9");
    link("../out", scratch.project().join("lib"));
    let mut looks = Looks::new(&scratch.project(), None);
    let out = scratch.0.join("out");
    let row = format!("A link: it leads to {}, outside the project", out.display());
    let input = json!({ "output_mode": "lib", "path": "lib", "pattern": "lib" });
    // Under `path` and nowhere else.
    let under = |shown: &str, times: usize| {
        let lines: Vec<&str> = shown.lines().collect();
        let rows: Vec<usize> = (0..lines.len()).filter(|&at| lines[at] == row).collect();
        assert_eq!(rows.len(), times, "{shown}");
        for at in rows {
            assert_eq!(lines[at - 1].trim_start(), "path lib", "{shown}");
        }
    };
    under(shown(&requested(&mut looks, "Grep", &input)), 1);

    let field = |name: &str| Part::Field(name.to_owned(), Shown::Text("lib".to_owned()));
    let both = vec![
        field("glob"),
        field("path"),
        field("path"),
        field("pattern"),
    ];
    let mut asked = requested(&mut looks, "Read", &json!({}));
    asked.asked.about = About::Call {
        kind: Kind::Search,
        parts: Some(both),
    };
    asked.asked.paths.named = ([1, 2].into_iter())
        .map(|part| Named {
            path: "lib".to_owned(),
            part: Some(part),
        })
        .collect();
    looks.add_to(&mut asked);
    under(shown(&asked), 2);
}

/// On opencode the path and its row are the first of an edit, however long its change is.
#[cfg(unix)]
#[test]
fn a_long_change_on_opencode_cuts_off_neither_the_path_nor_its_row() {
    use crate::sessions::driver::event::Event;
    use crate::sessions::driver::event::ask::Request;
    use crate::sessions::driver::opencode::reader::{Reader, Told};
    let scratch = Scratch::new("10");
    link("../out/plan.md", scratch.project().join("plan.md"));
    let block = |new: &str| {
        let mut reader = Reader::new(
            scratch.project().to_str().unwrap().to_owned(),
            Some("s".to_owned()),
        );
        let line = json!({ "id": 1, "method": "session/request_permission", "params": {
            "sessionId": "s",
            "toolCall": { "toolCallId": "c", "name": "edit", "kind": "edit", "rawInput": {
                "path": "plan.md", "oldString": "old", "newString": new,
            }},
            "options": [{ "optionId": "once", "kind": "allow_once", "name": "Once" }],
        }});
        let told = reader.read(line.to_string().as_bytes()).told;
        let asked = told.into_iter().find_map(|told| match told {
            Told::Event(Event::Request(request)) => match *request {
                Request::Asked(asked) => Some(asked),
                _ => None,
            },
            _ => None,
        });
        let mut requested = Requested::of(asked.expect("it asks"), 1);
        Looks::new(&scratch.project(), None).add_to(&mut requested);
        shown(&requested).to_owned()
    };
    let out = scratch.0.join("out/plan.md");
    let row = format!("A link: it leads to {}, outside the project", out.display());
    for new in ["new", &vec!["new"; 3000].join("\n")] {
        let block = block(new);
        let lines: Vec<&str> = block.lines().map(str::trim_start).collect();
        let at = lines.iter().position(|line| *line == "path plan.md");
        let at = at.expect("its path");
        assert_eq!(lines[at + 1], row);
        assert!(at < 3, "{at}");
        assert_eq!(
            lines.last().unwrap().contains("more not shown"),
            new != "new"
        );
    }
}

/// While a look hangs, each later request is told at once that nothing is known; once it is over, looks go on.
#[test]
fn a_look_that_hangs_holds_back_one_request_once() {
    let (go, wait) = mpsc::channel::<()>();
    let mut looks = Looks::by(Box::new(move |paths| {
        if paths.named[0].path == "slow" {
            let _ = wait.recv();
        }
        vec![None; paths.named.len()]
    }));
    let paths = |name: &str| Paths {
        named: vec![Named {
            path: name.to_owned(),
            part: None,
        }],
        whole: Vec::new(),
    };
    assert_eq!(looks.look(&paths("a")), [None]);
    let start = Instant::now();
    assert_eq!(looks.look(&paths("slow")), [Some(Leads::Unknown)]);
    assert!(start.elapsed() >= WITHIN);
    let asked = Instant::now();
    for _ in 0..20 {
        assert_eq!(looks.look(&paths("b")), [Some(Leads::Unknown)]);
    }
    assert!(asked.elapsed() < WITHIN, "each waited");
    go.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while looks.look(&paths("b")) != [None] {
        assert!(Instant::now() < deadline, "it never looked again");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A request whose look is under way is nowhere yet, so nobody can answer it; then it is handed on once, before
/// what came after it, as its session's end.
#[test]
fn a_request_is_handed_on_once_after_its_look_and_before_what_follows() {
    let (go, wait) = mpsc::channel::<()>();
    let (say, heard) = mpsc::channel();
    let looks = Looks::by(Box::new(move |paths| {
        let _ = say.send("looks");
        let _ = wait.recv_timeout(WITHIN / 4);
        vec![None; paths.named.len()]
    }));
    let (hand, handed) = mpsc::channel();
    let mut deliver = looking_by(looks, Box::new(move |out| hand.send(out).unwrap()));
    let requested = requested(
        &mut Looks::by(Box::new(|paths| vec![None; paths.named.len()])),
        "Read",
        &json!({ "file_path": "/a/b.txt" }),
    );
    let stream = std::thread::spawn(move || {
        deliver(Out::Asked(Box::new(requested)));
        deliver(Out::Ended {
            status: Some(0),
            stderr: String::new(),
        });
    });
    heard.recv().unwrap();
    assert!(handed.try_recv().is_err(), "handed on before its look");
    let _ = go.send(());
    stream.join().unwrap();
    let handed: Vec<Out> = handed.iter().collect();
    assert!(matches!(handed[..], [Out::Asked(_), Out::Ended { .. }]));
}

/// The requests that a restart left open are each made again once, with where they lead.
#[cfg(unix)]
#[test]
fn an_open_request_is_made_again_once() {
    let scratch = Scratch::new("8");
    link("../out/plan.md", scratch.project().join("plan.md"));
    let line = |id: &str, file: &str| {
        json!({ "type": "control_request", "request_id": id, "request": {
            "subtype": "can_use_tool", "tool_name": "Read", "tool_use_id": id,
            "input": { "file_path": file },
        } })
        .to_string()
    };
    let lines = [line("a", "plan.md"), line("b", "src/real.rs")];
    let places = (scratch.project(), None);
    let again = asked_again(Lines::Claude, &lines, 7, Some(&places));
    let ids: Vec<&str> = again.iter().map(|r| r.asked.request_id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
    assert!(shown(&again[0]).contains("outside the project"));
    assert!(!shown(&again[1]).contains("A link"));
}

/// The path of a request whose paths could not be looked up says so.
#[test]
fn a_look_that_failed_has_its_row() {
    let mut looks = Looks::new(Path::new("/oso/none/such"), None);
    let asked = requested(&mut looks, "Read", &json!({ "file_path": "/a/b.txt" }));
    let row = "Where this path leads could not be looked up";
    assert!(shown(&asked).ends_with(row), "{}", shown(&asked));
}
