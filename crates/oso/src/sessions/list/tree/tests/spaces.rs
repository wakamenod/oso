//! The space level of `*Spaces*`' tree (ADR 0136, ADR 0140): spaces of several repositories,
//! their orchestrators, what a space's row says, and closed spaces. What opens and folds is in
//! `folds_tests`.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use super::*;

/// A main checkout at `root`.
pub(in crate::sessions::list) fn main_at(root: &str) -> Worktree {
    Worktree {
        primary: true,
        ..worktree(root, "main", None)
    }
}

/// A space of the tree called `name` with the repositories `projects`.
pub(in crate::sessions::list) fn space(
    n: u8,
    name: &str,
    projects: Vec<Project>,
) -> super::super::SpaceRows {
    super::super::SpaceRows {
        id: crate::sessions::spaces::SpaceId::from_random([n; 16]),
        name: name.to_owned(),
        projects,
        directory: None,
        orchestrator: None,
        made_by: None,
        permanent: false,
        noted: super::super::space::Noted::default(),
        wake_waits: false,
    }
}

pub(in crate::sessions::list) fn project(root: &str, worktrees: Vec<Worktree>) -> Project {
    Project {
        root: PathBuf::from(root),
        name: PathBuf::from(root)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        worktrees,
    }
}

#[test]
fn ten_spaces_of_three_repositories_and_three_hundred_externals_render_in_budget() {
    let t = Instant::now();
    let spaces: Vec<super::super::SpaceRows> = (0..10u8)
        .map(|s| {
            let projects = (0..3)
                .map(|r| {
                    let root = format!("/w/s{s}/r{r}");
                    let mut worktrees = vec![main_at(&root)];
                    worktrees
                        .extend((0..4).map(|w| worktree(&format!("{root}/wt/{w}"), "b", Some(w))));
                    project(&root, worktrees)
                })
                .collect();
            space(s, &format!("space-{s}"), projects)
        })
        .collect();
    let tree = Tree {
        spaces,
        wall: Some(wall()),
        ..Tree::default()
    };
    let mut entries: Vec<Entry> = (0..40)
        .map(|n| {
            let mut entry = session(
                n,
                &format!("s{n}"),
                State::Working,
                &format!("/w/s{}/r{}/wt/{}", n % 10, n % 3, n % 4),
            );
            entry.space = format!("space-{}", n % 10);
            entry
        })
        .collect();
    entries.extend((0..300).map(|n| external(10_000 + n, "x", &format!("/x/p{}", n % 30), None)));
    let mut list = List::default();
    list.set_tree(tree);
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let start = Instant::now();
        let rendered = list.render(&entries, 44, t);
        best = best.min(start.elapsed());
        assert!(rendered.lines.len() > 100);
    }
    // A debug build is several times slower; the budget is a release build's (ADR 0131).
    assert!(cfg!(debug_assertions) || best.as_micros() < 500, "{best:?}");
}

#[test]
fn a_session_in_a_main_checkout_two_spaces_show_goes_under_its_own() {
    let tree = Tree {
        spaces: vec![
            space(1, "first", vec![project("/w/oso", vec![main_at("/w/oso")])]),
            space(
                2,
                "second",
                vec![project("/w/oso", vec![main_at("/w/oso")])],
            ),
        ],
        wall: Some(wall()),
        ..Tree::default()
    };
    let second = tree.spaces[1].id.clone();
    let mut list = List::default();
    list.set_tree(tree);
    let mut entry = session(1, "mine", State::Idle, "/w/oso");
    entry.space_id = Some(second.clone());
    let rendered = list.render(std::slice::from_ref(&entry), 44, Instant::now());
    let at = |line: &Line| rendered.lines.iter().position(|l| l == line);
    let row = at(&Line::Session(entry.key)).unwrap_or_else(|| panic!("{}", rendered.text));
    assert!(row > at(&Line::Space(second)).unwrap(), "{}", rendered.text);
    let rows = rendered
        .lines
        .iter()
        .filter(|l| **l == Line::Session(entry.key));
    assert_eq!(rows.count(), 1, "{}", rendered.text);
    assert!(
        rendered
            .text
            .lines()
            .nth(row)
            .unwrap()
            .starts_with("   ○  main  ")
    );
}

#[test]
fn a_space_of_several_repositories_shows_each_with_its_worktrees_a_level_deeper() {
    let api = |dir: &str| format!("/w/back/wt/{dir}");
    let tree = Tree {
        spaces: vec![space(
            1,
            "fix-login",
            vec![
                project(
                    "/w/back",
                    vec![
                        main_at("/w/back"),
                        worktree(&api("api"), "fix/api", Some(1)),
                        worktree(&api("db"), "fix/db", Some(2)),
                        worktree(&api("idle"), "idle", Some(3)),
                    ],
                ),
                project(
                    "/w/front",
                    vec![worktree("/w/front/wt/msg", "msg", Some(1))],
                ),
                project("/w/docs", vec![main_at("/w/docs")]),
            ],
        )],
        wall: Some(wall()),
        ..Tree::default()
    };
    let mut list = List::default();
    list.set_tree(tree);
    let entries = [
        session(1, "api", State::Working, &api("api")),
        session(2, "db-a", State::Idle, &api("db")),
        session(3, "db-b", State::Idle, &api("db")),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let text: Vec<&str> = rendered.text.lines().collect();
    let expected = [
        String::new(),
        " ▾ fix-login".to_owned(),
        // A repository's name ends with a `/` (ADR 0140).
        "   ▾ back/".to_owned(),
        edges("     ▶  api", "now"),
        "     ▾ db".to_owned(),
        edges("       ○  db-a", "now"),
        edges("       ○  db-b", "now"),
        "     ▸  1 other worktree".to_owned(),
        // With no session it is folded; the last has nothing to show.
        "   ▸ front/".to_owned(),
        "   ▸ docs/".to_owned(),
    ];
    assert_eq!(text, expected);
    assert_eq!(rendered.lines[0], Line::Blank);
    assert!(matches!(rendered.lines[1], Line::Space(_)));
    assert!(matches!(rendered.lines[2], Line::Repository(..)));
    assert_eq!(face_of(&rendered, "back/"), None);
    assert_eq!(face_of(&rendered, "front/"), Some(Highlight::SessionQuiet));
    // Folded by hand, it says what is busy in it, else how many it has.
    list.fold(&rendered.lines[2]);
    list.fold(&rendered.lines[8]);
    list.fold(&rendered.lines[9]);
    let text = shown(&list, &entries, 44);
    assert_eq!(text[2], edges("   ▸ back/", "▶  1"));
    assert_eq!(text[3], "   ▾ front/");
    assert_eq!(text[4], "     ▸  1 other worktree");
    assert_eq!(text[5], "   ▸ docs/", "nothing to open");
    let text = shown(&list, &entries[1..], 44);
    assert_eq!(text[2], edges("   ▸ back/", "2"));
}

#[test]
fn the_orchestrator_comes_first_by_its_part_and_the_earlier_ones_after_it() {
    let own = PathBuf::from("/s/login");
    let mut login = space(1, "Login", vec![project("/w/a", vec![main_at("/w/a")])]);
    login.directory = Some(own.clone());
    login.orchestrator = Some(Key::Hosted(2));
    login.noted.slug = "login".into();
    let id = login.id.clone();
    let tree = Tree {
        spaces: vec![login],
        ..Tree::default()
    };
    let mut list = List::default();
    list.set_tree(tree);
    let of = |n, name: &str| Entry {
        space_id: Some(id.clone()),
        ..session(n, name, State::Idle, "/s/login")
    };
    let text = shown(&list, &[of(1, "login-1"), of(2, "login")], 44);
    assert_eq!(
        text[2..],
        [
            edges("   ○  orchestrator", "now"),
            edges("   ○  login-1  earlier", "now")
        ]
    );
    // That it is an earlier one outlasts its state's word, which its mark says too.
    let ended = Entry {
        state: State::Stopped,
        ..of(1, "fix-login-was-1")
    };
    let text = shown(&list, &[ended, of(2, "login")], 44);
    assert_eq!(text[3], edges("   ■  fix-login-was-1  earlier", "now"));
    // Its own name is not said (ADR 0140, as amended).
    let text = shown(&list, &[of(2, "captain")], 44);
    assert_eq!(text[2], edges("   ○  orchestrator", "now"));
}

#[test]
fn closed_spaces_and_their_sessions_go_last() {
    let gone = crate::sessions::spaces::SpaceId::from_random([9; 16]);
    let tree = Tree {
        spaces: vec![space(
            1,
            "open",
            vec![project("/w/a", vec![main_at("/w/a")])],
        )],
        closed: vec![super::super::ClosedSpace {
            id: gone.clone(),
            name: "old".to_owned(),
            title: "An old issue".to_owned(),
            kept: 2,
        }],
        ..Tree::default()
    };
    let mut list = List::default();
    list.set_tree(tree);
    let mut entry = session(1, "left", State::Stopped, "/w/a");
    entry.space_id = Some(gone);
    let text = shown(&list, std::slice::from_ref(&entry), 50);
    assert_eq!(text[..2], ["", " ▾ open"]);
    assert!(text[2].starts_with(" ▸ Archived ") && text[2].ends_with(" 1"));
    assert!(text[3].starts_with(" ▸ Archived spaces ") && text[3].ends_with(" 1"));
    // Room parts the open space from what is folded, and nothing parts two folded headings.
    let rendered = list.render(std::slice::from_ref(&entry), 50, Instant::now());
    assert_eq!(rendered.rooms, [1]);
    list.fold(&Line::Header(Group::ArchivedSpaces));
    let text = shown(&list, &[entry], 50);
    assert_eq!(
        text.last().unwrap(),
        "   ■  old  2 worktrees kept  An old issue"
    );
}

/// What a space's row says after its name: that its orchestrator is waited for, which session
/// made it (ADR 0265), that it is permanent (ADR 0275), its issue where its name does not end
/// with it, and the space that shares it.
#[test]
fn a_space_s_row_says_what_its_name_does_not() {
    let row = |change: fn(&mut super::super::SpaceRows), width| {
        let mut login = space(1, "Login #12", vec![project("/w/a", vec![main_at("/w/a")])]);
        change(&mut login);
        let mut list = List::default();
        list.set_tree(Tree {
            spaces: vec![login],
            ..Tree::default()
        });
        shown(&list, &[], width)[1].clone()
    };
    assert_eq!(row(|s| s.permanent = true, 60), " ▾ Login #12  permanent");
    let made = |s: &mut super::super::SpaceRows| {
        s.made_by = Some("oso-2".into());
        s.wake_waits = true;
        s.noted.also_in = Some("Login again #12".into());
        s.noted.issue = "github.com/acme/web#12".into();
    };
    assert_eq!(
        row(made, 70),
        " ▾ Login #12  wake waits  made by oso-2  \u{29c9} Login again #12"
    );
    // Narrow, the warnings stay and the name is cut for them.
    let long = |s: &mut super::super::SpaceRows| {
        s.name = "Login and what comes after".into();
        s.made_by = Some("oso-2".into());
        s.wake_waits = true;
    };
    let narrow = row(long, 44);
    assert!(
        narrow.contains("wake waits") && narrow.contains("made by") && narrow.contains('…'),
        "{narrow:?}"
    );
    let issue = |s: &mut super::super::SpaceRows| {
        s.name = "Login".into();
        s.noted.issue = "github.com/acme/web#12".into();
    };
    assert_eq!(row(issue, 60), " ▾ Login  github.com/acme/web#12");
}

/// A worktree whose branch starts with another open space's slug and `/` is marked as maybe that
/// space's (ADR 0275, section 8), on its own row, and not on the one it has with its session
/// (ADR 0140, as amended).
#[test]
fn a_worktree_that_may_be_another_space_s_says_so_on_its_own_row() {
    let wt = "/w/a/wt/x";
    let login = space(
        1,
        "Login",
        vec![project(
            "/w/a",
            vec![main_at("/w/a"), worktree(wt, "billing/tax", Some(1))],
        )],
    );
    let mut billing = space(2, "Billing", vec![project("/w/b", vec![main_at("/w/b")])]);
    billing.noted.slug = "billing".into();
    let mut list = List::default();
    list.set_tree(Tree {
        spaces: vec![login, billing],
        wall: Some(wall()),
        ..Tree::default()
    });
    let entry = session(1, "x", State::Idle, wt);
    let text = shown(&list, std::slice::from_ref(&entry), 44);
    assert_eq!(text[2], edges("   ○  x", "now"));
    // With no session it keeps a row, as the person may move it: not in the folded others.
    let text = shown(&list, &[], 44);
    assert_eq!(text[2], edges("   \u{2800}  x  space Billing?", "1d"));
}
