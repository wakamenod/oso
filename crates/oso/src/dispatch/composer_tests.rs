//! The keys of a native session's composer and queue (ADR 0165, step 2): in the composer,
//! typing writes and `C-c` keys ask the host; in the transcript, `i` goes to the composer and
//! `e`, `d` and `M-<up>` act on the queued message at point.
//!
//! Must not depend on: `app` or winit; these drive the default dispatcher.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Approval, Editor, NativeAction, SessionRequest};

use super::Dispatcher;
use super::motion_tests::send;

pub(super) fn actions(editor: &mut Editor) -> Vec<NativeAction> {
    (editor.take_session_requests().into_iter())
        .filter_map(|request| match request {
            SessionRequest::Native { action, .. } => Some(action),
            _ => None,
        })
        .collect()
}

#[test]
fn the_composer_takes_typing_and_its_own_keys() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let composer = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    assert!(
        editor
            .buffer_mut(composer)
            .unwrap()
            .set_mode(Mode::Composer)
    );
    editor.show(composer);
    send(
        &mut d,
        &mut editor,
        "h i C-c C-c C-c C-k M-p M-n C-c C-o C-c C-q C-c C-s",
    );
    assert_eq!(editor.current().1.text().to_string(), "hi");
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Send,
            NativeAction::Cancel,
            NativeAction::History(1),
            NativeAction::History(-1),
            NativeAction::Transcript,
            NativeAction::Queue,
            NativeAction::Suggestion,
        ]
    );
}

/// `C-g` ends what is nearer first, one thing at a time, and hides the composer once nothing is, its
/// text kept (ADR 0308, as amended).
#[test]
fn c_g_ends_what_is_nearer_first_and_then_hides_the_composer() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "h i");
    for (nearer, what) in [
        ("C-SPC C-b C-g", "a region"),
        ("M-x C-g", "a prompt"),
        ("C-s h C-g", "a search"),
        ("C-u 4 C-g", "an argument"),
        ("C-x C-g", "a prefix"),
        ("<f3> C-g", "a macro being recorded"),
    ] {
        send(&mut d, &mut editor, nearer);
        assert_eq!(actions(&mut editor), [], "{what}");
    }
    editor.set_quit_when_idle(true);
    send(&mut d, &mut editor, "C-g");
    assert_eq!(actions(&mut editor), [], "an exit that waits");
    assert!(!editor.quit_when_idle());

    send(&mut d, &mut editor, "C-g");
    assert_eq!(actions(&mut editor), [NativeAction::Hide]);
    assert_eq!(text(&editor), "hi");
    // In the transcript it is the usual `C-g`, however often.
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.show(transcript);
    send(&mut d, &mut editor, "C-g C-g");
    assert_eq!(actions(&mut editor), []);
}

/// `C-u C-c C-o` hides the composer, `C-u C-c C-c` sends now (ADR 0308, Q5).
#[test]
fn a_prefix_hides_the_composer_as_it_goes_back_and_sends_now() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let composer = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    assert!(
        editor
            .buffer_mut(composer)
            .unwrap()
            .set_mode(Mode::Composer)
    );
    editor.show(composer);
    send(&mut d, &mut editor, "C-u C-c C-o C-u C-c C-c");
    assert_eq!(
        actions(&mut editor),
        [NativeAction::Hide, NativeAction::SendNow]
    );
}

#[test]
fn the_transcripts_letters_go_to_the_composer_and_act_on_a_queued_message() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.show(transcript);
    send(
        &mut d,
        &mut editor,
        "a i e d + M-<up> M-<down> C-c C-q C-c C-k C-c C-s",
    );
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Compose,
            NativeAction::Compose,
            NativeAction::EditQueued,
            NativeAction::DropQueued,
            NativeAction::SendOutput,
            NativeAction::MoveQueued(-1),
            NativeAction::MoveQueued(1),
            NativeAction::Queue,
            // The interrupt, over session mode's `C-c C-k`, which it leaves to a terminal.
            NativeAction::Cancel,
            // So is `C-c C-s`.
            NativeAction::Suggestion,
        ]
    );
}

#[test]
fn a_requests_line_answers_its_call_pages_the_transcript_and_types_nothing() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let line = editor.add_internal_buffer("*request: s*", Mode::Request);
    editor.show(line);
    send(
        &mut d,
        &mut editor,
        "y n N C-c C-k RET SPC C-v DEL M-v M-< M-> i a C-c C-o C-g C-c C-s",
    );
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Allow,
            NativeAction::Deny,
            NativeAction::Note,
            NativeAction::Deny,
            NativeAction::Open,
            NativeAction::ReadOn(1),
            NativeAction::ReadOn(1),
            NativeAction::ReadOn(-1),
            NativeAction::ReadOn(-1),
            NativeAction::ReadOn(isize::MIN),
            NativeAction::ReadOn(isize::MAX),
            NativeAction::Compose,
            NativeAction::Compose,
            NativeAction::Transcript,
            NativeAction::Transcript,
        ]
    );
    // `C-c C-j` goes to what waits, a call's questions' float, as from the transcript.
    send(&mut d, &mut editor, "C-c C-j");
    assert_eq!(actions(&mut editor), [NativeAction::Request]);
    // Any argument asks to allow it unread, and pages by its count.
    send(&mut d, &mut editor, "C-u y M-1 y C-u 3 SPC");
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Unread,
            NativeAction::Unread,
            NativeAction::ReadOn(3)
        ]
    );
    // A plan's own keys, which its host lets do nothing to a call (ADR 0353).
    send(&mut d, &mut editor, "Y A e");
    let [edits, auto] = [Approval::AcceptEdits, Approval::Auto].map(NativeAction::Approve);
    let own = [edits, auto, NativeAction::EditPlan];
    assert_eq!(actions(&mut editor), own);
    // Nothing is typed, an option's number or a letter.
    send(&mut d, &mut editor, "o 3 j");
    assert_eq!(actions(&mut editor), []);
    assert_eq!(text(&editor), "");
}

#[test]
fn c_c_c_j_goes_to_the_request_from_the_transcript_and_the_composer() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.show(transcript);
    send(&mut d, &mut editor, "C-c C-j");
    composer(&mut editor, "a draft");
    send(&mut d, &mut editor, "C-c C-j y");
    assert_eq!(
        actions(&mut editor),
        [NativeAction::Request, NativeAction::Request]
    );
    // A letter there is text.
    assert_eq!(text(&editor), "ya draft");
}

#[test]
fn c_c_c_y_in_the_composer_asks_for_the_clipboards_image_as_the_persons() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "a draft");
    let id = editor.window().buffer();
    send(&mut d, &mut editor, "C-c C-y");
    assert_eq!(
        editor.take_session_requests(),
        [SessionRequest::YankImage(id)]
    );
    assert!(!d.take_image_yank_origin(), "the person's own key");
    assert!(d.take_image_yank_origin(), "noted once");
    assert_eq!(text(&editor), "a draft", "the host puts it in");
}

/// The host reads no system clipboard for a socket's (ADR 0142).
#[cfg(feature = "dev")]
#[test]
fn a_sockets_c_c_c_y_in_the_composer_is_noted_as_the_sockets() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    d.set_input_from_socket(true);
    send(&mut d, &mut editor, "C-c C-y");
    d.set_input_from_socket(false);
    // The person's after it: each request has its own origin, in order.
    send(&mut d, &mut editor, "C-c C-y");
    assert_eq!(editor.take_session_requests().len(), 2);
    assert!(d.take_image_yank_origin(), "the socket's");
    assert!(!d.take_image_yank_origin(), "the person's");
}

#[test]
fn c_c_c_y_in_the_transcript_asks_for_the_image_and_elsewhere_it_is_refused() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.set_hosts_session(transcript, true);
    editor.show(transcript);
    send(&mut d, &mut editor, "C-c C-y");
    assert_eq!(
        editor.take_session_requests(),
        [SessionRequest::YankImage(transcript)]
    );
    assert!(!d.take_image_yank_origin());
    // On a request's line or a plan's edit, or with a prompt over the composer, nothing is
    // asked and no origin noted.
    for mode in [Mode::Request, Mode::Plan, Mode::Fundamental] {
        let other = editor.add_buffer(Buffer::from_text("*other*", ""));
        assert!(editor.buffer_mut(other).unwrap().set_mode(mode) || mode == Mode::Fundamental);
        editor.show(other);
        d.run_command(&mut editor, "session-yank-image", None)
            .1
            .unwrap_err();
    }
    composer(&mut editor, "");
    send(&mut d, &mut editor, "M-x");
    d.run_command(&mut editor, "session-yank-image", None)
        .1
        .unwrap_err();
    assert!(editor.take_session_requests().is_empty());
    assert!(d.take_image_yank_origin(), "none noted");
}

#[test]
fn c_c_at_in_the_transcript_mentions_a_session_in_its_composer() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.set_hosts_session(transcript, true);
    editor.show(transcript);
    let listed = [oso_core::complete::Candidate::new("other", "", "")];
    editor.set_listed(crate::commands::agent_sessions::MENTION_LIST, listed.into());
    send(&mut d, &mut editor, "C-c @ o t h e r RET");
    assert_eq!(
        editor.take_session_requests(),
        [SessionRequest::Send {
            to: oso_core::editor::SendTo::Buffer(transcript),
            parts: vec![oso_core::editor::SendPart::Note("@other ".to_owned())],
        }]
    );
}

/// A composer, selected, holding `text`.
pub(super) fn composer(editor: &mut Editor, text: &str) {
    let composer = editor.add_buffer(Buffer::from_text("*compose: s*", text));
    assert!(
        editor
            .buffer_mut(composer)
            .unwrap()
            .set_mode(Mode::Composer)
    );
    editor.show(composer);
}

pub(super) fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn list_commands(editor: &mut Editor) {
    use oso_core::complete::Candidate;
    let items = [
        Candidate::new("model", "<model>", "Set the model"),
        Candidate::new("context", "", "Show the context"),
    ];
    editor.set_listed(crate::commands::agent_sessions::SLASH_LIST, items.into());
}

#[test]
fn a_slash_as_an_empty_composers_first_character_completes_over_its_commands() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "/");
    assert!(editor.prompt().is_some(), "the commands' prompt opens");
    send(&mut d, &mut editor, "m o d RET");
    assert_eq!(editor.current().1.text().to_string(), "/model ");
    assert!(editor.prompt().is_none());
    // Its arguments follow.
    send(&mut d, &mut editor, "h");
    assert_eq!(editor.current().1.text().to_string(), "/model h");
}

#[test]
fn c_g_leaves_the_slash_and_a_slash_elsewhere_is_only_a_slash() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "/ C-g");
    assert!(editor.prompt().is_none());
    // It closed the list and hid no composer; the next one does (ADR 0308, as amended).
    assert_eq!(actions(&mut editor), []);
    assert_eq!(editor.current().1.text().to_string(), "/");
    send(&mut d, &mut editor, "t m p /");
    assert!(
        editor.prompt().is_none(),
        "not the composer's first character"
    );
    assert_eq!(editor.current().1.text().to_string(), "/tmp/");

    // With no command listed, `/` is only a `/`.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    send(&mut d, &mut editor, "/");
    assert!(editor.prompt().is_none());
}

#[test]
fn c_c_slash_replaces_the_command_the_composer_begins_with() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "/mo haiku");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "C-c / c o n t RET");
    assert_eq!(editor.current().1.text().to_string(), "/context haiku");

    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "why");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "C-c / m o d e l RET");
    assert_eq!(editor.current().1.text().to_string(), "/model why");

    // Outside a composer it says so.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    list_commands(&mut editor);
    send(&mut d, &mut editor, "/");
    assert!(editor.prompt().is_none(), "a buffer's `/` is a `/`");
}

#[test]
fn c_c_slash_puts_a_command_before_a_path_and_point_stays() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "/tmp/x look");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "M-> C-c / m o d e l RET");
    assert_eq!(editor.current().1.text().to_string(), "/model /tmp/x look");
    send(&mut d, &mut editor, "!");
    assert_eq!(
        editor.current().1.text().to_string(),
        "/model /tmp/x look!",
        "point stays at the end of what was written"
    );
}

#[test]
fn a_macros_slash_opens_the_prompt_as_the_persons_does() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "C-x ( / m o d RET C-x )");
    assert_eq!(editor.current().1.text().to_string(), "/model ");
    send(&mut d, &mut editor, "C-a C-k");
    assert_eq!(editor.current().1.text().to_string(), "");
    send(&mut d, &mut editor, "C-x e");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.macro_replaying() {
        d.replay(&mut editor, until);
    }
    assert_eq!(editor.current().1.text().to_string(), "/model ");
    assert!(editor.prompt().is_none());
}

fn list_arguments(editor: &mut Editor) {
    use crate::commands::agent_sessions::{EFFORT_LIST, MODEL_LIST};
    use oso_core::complete::Candidate;
    let models = [
        Candidate::new("sonnet", "", "Sonnet 5.5  Most efficient"),
        Candidate::new("haiku", "", "Haiku 5.5  Fastest"),
    ];
    editor.set_listed(MODEL_LIST, models.into());
    let efforts = [
        Candidate::new("low", "", ""),
        Candidate::new("high", "", ""),
    ];
    editor.set_listed(EFFORT_LIST, efforts.into());
}

#[test]
fn model_chosen_in_the_commands_prompt_completes_its_argument() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    list_commands(&mut editor);
    list_arguments(&mut editor);
    send(&mut d, &mut editor, "/ m o d e l RET");
    assert!(editor.prompt().is_some(), "the models' prompt opens");
    send(&mut d, &mut editor, "h a i RET");
    assert_eq!(editor.current().1.text().to_string(), "/model haiku");
    assert!(editor.prompt().is_none());
    // Nothing is sent: the person sends it.
    assert!(actions(&mut editor).is_empty());
    // `C-c /` on it completes its argument again, in place of the one typed.
    send(&mut d, &mut editor, "C-c / s o n RET");
    assert_eq!(editor.current().1.text().to_string(), "/model sonnet");
    // `C-g` leaves the command for its argument by hand.
    send(&mut d, &mut editor, "C-a C-k / m o d e l RET C-g");
    assert_eq!(editor.current().1.text().to_string(), "/model ");
}

#[test]
fn c_c_slash_on_effort_completes_its_level_and_elsewhere_the_commands() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "/effort lo and so");
    list_commands(&mut editor);
    list_arguments(&mut editor);
    send(&mut d, &mut editor, "C-c / h i RET");
    assert_eq!(editor.current().1.text().to_string(), "/effort high and so");
    // A word that only begins so is no `/model`: the commands' prompt opens.
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "/models x");
    list_commands(&mut editor);
    list_arguments(&mut editor);
    send(&mut d, &mut editor, "C-c / c o n t RET");
    assert_eq!(editor.current().1.text().to_string(), "/context /models x");
}

#[test]
fn an_argument_chosen_after_the_command_takes_no_word_the_composer_held() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "fix this bug");
    list_commands(&mut editor);
    list_arguments(&mut editor);
    send(&mut d, &mut editor, "C-c / m o d e l RET");
    assert!(editor.prompt().is_some(), "the models' prompt opens");
    send(&mut d, &mut editor, "h a i RET");
    assert_eq!(
        editor.current().1.text().to_string(),
        "/model haiku fix this bug"
    );
}

/// In a call's questions' float a digit picks the option it numbers, `M-n` jumps a question and
/// `q` hides it; a key or text it does not bind leaves it open and says so (ADR 0310).
#[test]
fn a_digit_picks_in_a_questions_float_and_a_stray_key_keeps_it() {
    use oso_core::frame::{Bound, FloatPlace, Percent};
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    let float = editor.add_internal_buffer("*questions: s*", Mode::Questions);
    editor.set_internal_text(float, " Which?\n› ○ 1 A\n  ○ 2 B\n");
    let bound = Bound {
        max: 40,
        share: Percent::new(100),
        least: 1,
    };
    let place = FloatPlace::Centred {
        columns: bound,
        rows: bound,
    };
    editor.open_request_float(float, place).unwrap();
    send(&mut d, &mut editor, "2 9 M-n C-n SPC RET C-c C-c C-c C-k");
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Pick(2),
            NativeAction::Pick(9),
            NativeAction::Question(1),
            NativeAction::Choice(1),
            NativeAction::Take,
            NativeAction::Take,
            NativeAction::Send,
            NativeAction::Deny,
        ]
    );
    // Neither a letter nor a key it does not bind closes it.
    send(&mut d, &mut editor, "a C-t");
    d.insert_text(&mut editor, "typed");
    assert_eq!(actions(&mut editor), []);
    assert_eq!(editor.buffer_float(), Some(float));
    assert!(editor.buffer_float_layout().is_some(), "it still shows");
    send(&mut d, &mut editor, "q");
    assert_eq!(actions(&mut editor), [NativeAction::Transcript]);
}

/// With `[sessions] ret_sends`, `RET` asks what `C-c C-c` does, with an argument too, `S-RET`
/// breaks the line, and so do `C-j` and `C-o` (ADR 0340).
#[test]
fn with_ret_sends_ret_sends_and_s_ret_breaks_the_line() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    composer(&mut editor, "");
    assert!(d.set_ret_sends(true));
    assert!(!d.set_ret_sends(true), "as it was");
    send(&mut d, &mut editor, "a S-RET b C-j c C-o");
    assert_eq!(text(&editor), "a\nb\nc\n");
    assert_eq!(actions(&mut editor), []);
    send(&mut d, &mut editor, "RET C-u RET C-c C-c C-u C-c C-c");
    assert_eq!(
        actions(&mut editor),
        [
            NativeAction::Send,
            NativeAction::SendNow,
            NativeAction::Send,
            NativeAction::SendNow,
        ]
    );
    assert_eq!(text(&editor), "a\nb\nc\n", "the host takes the text");
    // Off again, `RET` breaks the line, as does `S-RET`, read without Shift.
    assert!(d.set_ret_sends(false));
    send(&mut d, &mut editor, "RET S-RET");
    assert_eq!(actions(&mut editor), []);
    assert_eq!(text(&editor), "a\nb\nc\n\n\n");
}

/// `RET` that answers a prompt over the composer, or ends a search in it, sends nothing.
#[test]
fn with_ret_sends_a_prompts_ret_and_a_searchs_only_answer_it() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    d.set_ret_sends(true);
    composer(&mut editor, "");
    list_commands(&mut editor);
    send(&mut d, &mut editor, "/ m o d RET");
    assert_eq!(text(&editor), "/model ");
    editor.set_past_prompts([std::sync::Arc::from("sent before")].into());
    send(&mut d, &mut editor, "C-c C-r RET");
    // The host puts it in.
    assert_eq!(actions(&mut editor), [NativeAction::PastPrompt]);
    assert_eq!(text(&editor), "/model ");
    send(&mut d, &mut editor, "C-r m o d RET");
    assert!(editor.isearch().is_none());
    assert_eq!(actions(&mut editor), []);
    send(&mut d, &mut editor, "RET");
    assert_eq!(actions(&mut editor), [NativeAction::Send]);
}

/// Text that comes as text, an input method's commit or a paste, never sends, whatever it holds.
#[test]
fn with_ret_sends_text_with_a_line_break_sends_nothing() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    d.set_ret_sends(true);
    composer(&mut editor, "");
    d.commit_text(&mut editor, "日本");
    d.insert_text(&mut editor, "x\ny");
    assert_eq!(text(&editor), "日本x\ny");
    assert_eq!(actions(&mut editor), []);
}

/// Only a composer's `RET` changes, and `C-h m` lists the keys as they are.
#[test]
fn ret_sends_changes_the_composer_alone_and_its_help() {
    let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
    d.set_ret_sends(true);
    let notes = editor.add_buffer(Buffer::from_text("notes", ""));
    editor.show(notes);
    send(&mut d, &mut editor, "RET");
    assert_eq!(text(&editor), "\n");
    composer(&mut editor, "");
    send(&mut d, &mut editor, "C-h m");
    let help = (editor.windows())
        .filter_map(|window| editor.buffer(window.buffer()))
        .find(|buffer| buffer.name() == "*Help*")
        .map(|buffer| buffer.text().to_string())
        .expect("a window shows *Help*");
    let row = |keys: &str| {
        (help.lines())
            .find(|line| line.starts_with(&format!("{keys} ")))
            .unwrap_or_default()
            .to_owned()
    };
    assert!(row("RET").contains("native-composer-send"), "{help}");
    assert!(row("S-RET").contains("newline"), "{help}");
    assert!(row("C-c C-c").contains("native-composer-send"), "{help}");
}
