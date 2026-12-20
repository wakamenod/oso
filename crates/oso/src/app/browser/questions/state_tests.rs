//! The pages' questions: who waits, what is refused, how many a load asks, and each stage.
//!
//! Must not depend on: the app or CEF; pages are plain numbers here.

use std::path::PathBuf;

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
