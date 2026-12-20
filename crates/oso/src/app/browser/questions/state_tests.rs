//! The pages' questions: who waits, what is refused, how many a load asks, and each stage.
//!
//! Must not depend on: the app or CEF; pages are plain numbers here.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_browser::Dialog;

use super::{Arrival, Asked, MOST_A_LOAD, Question, Questions, Stage, Then};

fn alert() -> Asked {
    Asked::Dialog {
        dialog: Dialog::Alert {
            message: "hi".into(),
        },
        origin: "https://a.example/".into(),
    }
}

fn auth() -> Asked {
    Asked::Auth {
        origin: "http://a.example/".into(),
        host: "a.example".into(),
        realm: String::new(),
        proxy: false,
    }
}

#[test]
fn one_question_waits_a_page_and_a_load_asks_three_at_most() {
    let mut questions = Questions::<u32>::default();
    assert_eq!(questions.arrive(1, 10, alert(), None), Arrival::Waits);
    assert_eq!(
        questions.arrive(1, 11, alert(), None),
        Arrival::No { say: false }
    );
    assert_eq!(questions.arrive(2, 12, alert(), None), Arrival::Waits);
    let open = questions.take_for(1).unwrap();
    assert_eq!(
        questions.arrive(1, 13, alert(), Some(&open)),
        Arrival::No { say: false }
    );
    // Dismissed ones count as answered ones do.
    for _ in 0..MOST_A_LOAD {
        questions.count(&open);
    }
    assert_eq!(
        questions.arrive(1, 14, alert(), None),
        Arrival::No { say: true }
    );
    assert_eq!(
        questions.arrive(1, 15, alert(), None),
        Arrival::No { say: false }
    );
    // So with authentications, apart.
    assert_eq!(questions.arrive(1, 16, auth(), None), Arrival::Waits);
    // The page moves on: its counts start again.
    questions.page_moved(1);
    assert!(questions.take_for(1).is_some());
    assert_eq!(questions.arrive(1, 17, alert(), None), Arrival::Waits);
    questions.dialogs_reset(1);
    assert!(questions.take_for(1).is_none());
    questions.page_closed(2);
    assert!(questions.take_for(2).is_none());
}

fn question(asked: Asked, stage: Stage) -> Question<u32> {
    Question {
        page: 1,
        id: 1,
        asked,
        stage,
        chosen: Vec::new(),
    }
}

/// A page that asks with no room to show its site, and changes its own address to be asked
/// again, has oso say so once, until a question of it shows.
#[test]
fn a_page_with_no_room_to_ask_is_told_of_once() {
    let mut questions = Questions::<u32>::default();
    let mut said = 0;
    for id in 0..20 {
        match questions.arrive(1, id, alert(), None) {
            Arrival::Waits => {
                let asked = questions.take_for(1).unwrap();
                said += u32::from(questions.no_room(&asked));
                questions.count(&asked);
            }
            Arrival::No { say } => said += u32::from(say),
        }
        if id % 5 == 4 {
            questions.page_moved(1);
        }
    }
    assert_eq!(said, 1);
    // Another page's is its own, and so is one whose prompt before it the person answered.
    let other = Question {
        page: 2,
        ..question(alert(), Stage::Ask)
    };
    assert!(questions.no_room(&other));
    let password = Stage::Password {
        user: "alice".into(),
    };
    assert!(questions.no_room(&question(auth(), password)));
    assert!(!questions.no_room(&question(auth(), Stage::Ask)));
    questions.shown(1);
    assert!(questions.no_room(&question(alert(), Stage::Ask)));
}

#[test]
fn an_authentication_asks_a_password_after_its_user_name() {
    let Then::Next(next) = question(auth(), Stage::Ask).answered(Some("alice".into())) else {
        panic!("no password asked");
    };
    assert_eq!(
        next.stage,
        Stage::Password {
            user: "alice".into()
        }
    );
    assert!(matches!(next.dismissed(), Then::No(_)));
}

#[test]
fn a_chooser_of_several_confirms_each_file_and_ends_with_those_chosen() {
    let files = Asked::Files { multiple: true };
    let asked = question(files, Stage::Ask);
    // Nothing chosen and dismissed: no upload.
    assert!(matches!(asked.clone().dismissed(), Then::No(_)));
    let upload = asked.path_checked(Some(PathBuf::from("/a")));
    assert_eq!(
        upload.stage,
        Stage::Upload {
            path: PathBuf::from("/a")
        }
    );
    let Then::Next(another) = upload.clone().answered(None) else {
        panic!("not asked for another");
    };
    assert_eq!(
        (another.stage.clone(), another.chosen.clone()),
        (Stage::Another, vec![PathBuf::from("/a")])
    );
    // `n` to another: the files chosen go.
    let Then::Files(done) = another.clone().dismissed() else {
        panic!("not ended");
    };
    assert_eq!(done.chosen, [PathBuf::from("/a")]);
    // `y` to another: a path again; a path refused asks again.
    let Then::Next(again) = another.answered(None) else {
        panic!("not asked again");
    };
    assert_eq!(again.stage, Stage::Ask);
    assert_eq!(again.path_checked(None).stage, Stage::Ask);
    // `n` to an upload in a chooser of several: asked for another, nothing added.
    let Then::Next(skipped) = upload.dismissed() else {
        panic!("not asked for another");
    };
    assert_eq!((skipped.stage, skipped.chosen.len()), (Stage::Another, 0));
}

#[test]
fn a_chooser_of_one_uploads_the_file_confirmed() {
    let upload = question(Asked::Files { multiple: false }, Stage::Ask)
        .path_checked(Some(PathBuf::from("/a")));
    assert!(matches!(upload.clone().answered(None), Then::Files(q) if q.chosen.len() == 1));
    assert!(matches!(upload.dismissed(), Then::No(_)));
}

const FILES: Asked = Asked::Files { multiple: true };
const FILE: Asked = Asked::Files { multiple: false };

/// Page 1's chooser as it comes, taken to open its first prompt.
fn opened(questions: &mut Questions<u32>, asked: Asked) -> Question<u32> {
    assert!(!questions.choosing(1, None));
    assert_eq!(questions.arrive(1, 1, asked, None), Arrival::Waits);
    assert!(questions.choosing(1, None), "from the moment it comes");
    let open = questions.take_for(1).unwrap();
    assert!(questions.choosing(1, Some(&open)));
    open
}

/// `open`'s path is checked and found: the chooser asks whether to upload it.
fn found(questions: &mut Questions<u32>, open: Question<u32>) -> Question<u32> {
    let check = questions.check(open, Instant::now());
    assert!(questions.choosing(1, None), "while its path is checked");
    let upload = questions.checked(check).unwrap();
    next(questions, upload.path_checked(Some(PathBuf::from("/a"))))
}

/// `question` waits for its next prompt, and opens it.
fn next(questions: &mut Questions<u32>, question: Question<u32>) -> Question<u32> {
    questions.wait_first(question);
    assert!(questions.choosing(1, None), "between its prompts");
    let open = questions.take_for(1).unwrap();
    assert!(questions.choosing(1, Some(&open)));
    open
}

fn then_next(then: Then<u32>) -> Question<u32> {
    let Then::Next(question) = then else {
        panic!("ended: {then:?}");
    };
    question
}

/// Page 1 is kept from the keyboard from its chooser's first moment to its end, however the
/// person ends it: nothing of the chooser is left in `questions` then.
#[test]
fn a_page_is_kept_from_the_keyboard_until_the_person_ends_its_chooser() {
    // `y` to the one file of a chooser of one.
    let mut questions = Questions::default();
    let open = opened(&mut questions, FILE);
    let upload = found(&mut questions, open);
    assert!(matches!(upload.answered(None), Then::Files(_)));
    assert!(!questions.choosing(1, None));

    // `n` to it.
    let open = opened(&mut questions, FILE);
    let upload = found(&mut questions, open);
    assert!(matches!(upload.dismissed(), Then::No(_)));
    assert!(!questions.choosing(1, None));

    // `C-g` at the path.
    let open = opened(&mut questions, FILES);
    assert!(matches!(open.dismissed(), Then::No(_)));
    assert!(!questions.choosing(1, None));

    // `n` or `C-g` to another, one file said yes to.
    let open = opened(&mut questions, FILES);
    let upload = found(&mut questions, open);
    let another = next(&mut questions, then_next(upload.answered(None)));
    assert!(matches!(another.clone().dismissed(), Then::Files(_)));
    assert!(!questions.choosing(1, None));

    // `C-g` at the path of a second.
    let second = next(&mut questions, then_next(another.answered(None)));
    assert!(matches!(second.dismissed(), Then::Files(q) if q.chosen.len() == 1));
    assert!(!questions.choosing(1, None));

    // `n` to the file, then to another.
    let open = opened(&mut questions, FILES);
    let upload = found(&mut questions, open);
    let another = next(&mut questions, then_next(upload.dismissed()));
    assert!(matches!(another.dismissed(), Then::No(_)));
    assert!(!questions.choosing(1, None));
}

/// A prompt that does not open dismisses a chooser's question, at whatever stage: it ends.
#[test]
fn a_chooser_whose_prompts_cannot_open_ends() {
    let upload = Stage::Upload {
        path: PathBuf::from("/a"),
    };
    for asked in [FILE, FILES] {
        for stage in [Stage::Ask, upload.clone(), Stage::Another] {
            for chosen in [Vec::new(), vec![PathBuf::from("/b")]] {
                let mut question = Question {
                    chosen,
                    ..question(asked.clone(), stage.clone())
                };
                let mut asks = 0;
                while let Then::Next(next) = question.dismissed() {
                    question = next;
                    asks += 1;
                    assert!(asks < 2, "{asked:?} {stage:?} goes on");
                }
            }
        }
    }
}

#[test]
fn a_chooser_ends_with_its_page_s_document_or_its_page_wherever_it_is() {
    for reset in [Questions::<u32>::chooser_reset, Questions::page_closed] {
        let mut questions = Questions::default();
        assert_eq!(questions.arrive(1, 1, FILES, None), Arrival::Waits);
        assert_eq!(questions.arrive(2, 2, FILES, None), Arrival::Waits);
        reset(&mut questions, 1);
        assert!(!questions.choosing(1, None));
        assert!(questions.choosing(2, None), "another page's stands");

        let open = opened(&mut questions, FILES);
        let check = questions.check(open, Instant::now());
        reset(&mut questions, 1);
        assert!(!questions.choosing(1, None));
        assert!(questions.checked(check).is_none());
        assert_eq!(questions.check_due(), None);
    }
    // A dialog, and an authentication, are no chooser's.
    let mut questions = Questions::<u32>::default();
    assert_eq!(questions.arrive(1, 1, auth(), None), Arrival::Waits);
    assert!(!questions.choosing(1, None));
    questions.chooser_reset(1);
    assert!(questions.take_for(1).is_some());
}

/// A disk that does not answer keeps no page from the keyboard for good: the path is asked
/// again, and what the late check says then is not heard.
#[test]
fn a_check_that_takes_too_long_is_given_up() {
    let mut questions = Questions::default();
    let now = Instant::now();
    let due = now + Duration::from_secs(5);
    let open = opened(&mut questions, FILES);
    let first = questions.check(open, due);
    assert_eq!(questions.check_due(), Some(due));
    assert!(questions.late(now).is_none());
    let again = questions.late(due).unwrap().path_checked(None);
    assert!(questions.late(due).is_none());
    let open = next(&mut questions, again);
    assert_eq!(open.stage, Stage::Ask);
    let second = questions.check(open, due);
    assert!(questions.checked(first).is_none());
    assert!(questions.choosing(1, None));
    assert!(questions.checked(second).is_some());
}
