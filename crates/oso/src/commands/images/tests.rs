//! Tests of image-mode's commands (ADR 0231, step 4b): what each asks of the host for the
//! selected window's picture, and what each refuses.
//!
//! Must not depend on: the host or the view helper; they read only what was asked.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, ImageFormat, Mode};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::editor::{Editor, ImageChange, ImageFit, ImageRequest, ImageScroll, ImageSpeed};

use crate::commands::tests::{editor, run};

/// An editor whose selected window shows a picture's buffer.
fn picture() -> Editor {
    let mut editor = editor("text");
    let id = editor.add_buffer(Buffer::visiting(PathBuf::from("/p/a.png")));
    editor.show(id);
    editor
}

/// What running `name` with `args` asked of the host.
fn asked(name: &str, args: Args) -> Vec<ImageChange> {
    let mut editor = picture();
    let (result, _) = run(&mut editor, name, args);
    assert_eq!(result, Ok(()), "{name}");
    let (window, buffer) = (editor.window().id(), editor.window().buffer());
    editor
        .take_image_requests()
        .into_iter()
        .map(|request| {
            assert_eq!((request.window, request.buffer), (window, buffer));
            request.change
        })
        .collect()
}

/// What running `name` with the answer `typed` asked, or its error.
fn typed(name: &str, typed: &str) -> Result<Vec<ImageChange>, String> {
    let mut editor = picture();
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(typed),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(&mut editor, invocation);
    registry
        .execute(id, &mut ctx, Args::NONE)
        .map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })?;
    Ok(editor
        .take_image_requests()
        .into_iter()
        .map(|request: ImageRequest| request.change)
        .collect())
}

fn prefix(prefix: Prefix) -> Args {
    Args::with_prefix(Some(prefix))
}

#[test]
fn outside_a_picture_they_say_so_and_ask_nothing() {
    let mut editor = editor("text");
    for command in super::COMMANDS {
        let (result, _) = run(&mut editor, command.name, Args::NONE);
        assert!(result.is_err(), "{}", command.name);
    }
    assert!(editor.take_image_requests().is_empty());
}

#[test]
fn a_picture_opens_in_a_window_from_the_viewer_only() {
    let mut editor = picture();
    let (result, _) = run(&mut editor, "image-open-in-window", Args::NONE);
    assert_eq!(result, Err("No picture is shown in a float".to_owned()));
    assert!(editor.take_image_requests().is_empty());
}

#[test]
fn sizes_go_up_and_down_20_percent_a_step_or_n_tenths() {
    assert_eq!(
        asked("image-increase-size", Args::NONE),
        [ImageChange::Zoom(1.2)]
    );
    assert_eq!(
        asked("image-decrease-size", Args::NONE),
        [ImageChange::Zoom(0.8)]
    );
    assert_eq!(
        asked("image-increase-size", prefix(Prefix::Number(5))),
        [ImageChange::Zoom(1.5)]
    );
    let mut editor = picture();
    let (result, _) = run(
        &mut editor,
        "image-decrease-size",
        prefix(Prefix::Number(10)),
    );
    assert_eq!(
        result,
        Err("The picture cannot be shown that small".to_owned())
    );
}

#[test]
fn fits_scales_and_resets_ask_as_their_keys_say() {
    for (name, change) in [
        (
            "image-transform-fit-to-window",
            ImageChange::Fit(ImageFit::Window),
        ),
        (
            "image-transform-fit-to-width",
            ImageChange::Fit(ImageFit::Width),
        ),
        (
            "image-transform-fit-to-height",
            ImageChange::Fit(ImageFit::Height),
        ),
        ("image-transform-fit-both", ImageChange::Fit(ImageFit::Both)),
        ("image-transform-reset-to-original", ImageChange::Scale(1.0)),
        ("image-transform-reset-to-initial", ImageChange::Initial),
        ("image-flip-horizontally", ImageChange::Flip),
        ("image-flip-vertically", ImageChange::FlipVertically),
    ] {
        assert_eq!(asked(name, Args::NONE), [change], "{name}");
    }
    assert_eq!(
        typed("image-transform-set-scale", " 0.5 "),
        Ok(vec![ImageChange::Scale(0.5)])
    );
    assert_eq!(
        typed("image-transform-set-scale", "-2"),
        Err("Not a positive number: -2".to_owned())
    );
    assert_eq!(
        typed("image-transform-set-percent", "250"),
        Ok(vec![ImageChange::Scale(2.5)])
    );
    assert_eq!(
        typed("image-transform-set-percent", ""),
        Ok(vec![ImageChange::Scale(1.0)])
    );
}

#[test]
fn turns_go_a_quarter_and_set_ones_take_only_quarters() {
    assert_eq!(asked("image-rotate", Args::NONE), [ImageChange::Turn(1)]);
    assert_eq!(
        asked("image-rotate", prefix(Prefix::Universal(4))),
        [ImageChange::Turn(-1)]
    );
    assert_eq!(
        typed("image-transform-set-rotation", "-90"),
        Ok(vec![ImageChange::Turned(3)])
    );
    assert_eq!(
        typed("image-transform-set-rotation", "450"),
        Ok(vec![ImageChange::Turned(1)])
    );
    assert_eq!(
        typed("image-transform-set-rotation", "45"),
        Err("Only quarter turns are shown here: 0, 90, 180 or 270 degrees".to_owned())
    );
}

#[test]
fn scrolls_go_by_windows_lines_and_columns_or_to_an_edge() {
    let scroll = |name, args| asked(name, args);
    assert_eq!(
        scroll("image-scroll-up", Args::NONE),
        [ImageChange::Scroll(ImageScroll::Screens(1))]
    );
    assert_eq!(
        scroll("image-scroll-up", prefix(Prefix::Negative)),
        [ImageChange::Scroll(ImageScroll::Screens(-1))]
    );
    assert_eq!(
        scroll("image-scroll-down", prefix(Prefix::Number(3))),
        [ImageChange::Scroll(ImageScroll::Lines(-3))]
    );
    assert_eq!(
        scroll("image-previous-line", prefix(Prefix::Number(2))),
        [ImageChange::Scroll(ImageScroll::Lines(-2))]
    );
    assert_eq!(
        scroll("image-forward-hscroll", Args::NONE),
        [ImageChange::Scroll(ImageScroll::Columns(1))]
    );
    for (name, to) in [
        ("image-bol", ImageScroll::Left),
        ("image-eol", ImageScroll::Right),
        ("image-bob", ImageScroll::Top),
        ("image-eob", ImageScroll::Bottom),
    ] {
        assert_eq!(scroll(name, Args::NONE), [ImageChange::Scroll(to)]);
    }
}

#[test]
fn w_copies_the_picture_s_whole_path() {
    let mut editor = picture();
    let (result, _) = run(&mut editor, "image-mode-copy-file-name-as-kill", Args::NONE);
    assert_eq!(result, Ok(()));
    let written = editor.take_clipboard_write().expect("a clipboard write");
    assert_eq!(written.text(), "/p/a.png");
}

#[test]
fn n_and_p_ask_for_the_picture_that_many_on_or_back() {
    let visit = |name: &str, args| asked(name, args);
    assert_eq!(
        visit("image-next-file", Args::NONE),
        [ImageChange::Visit(1)]
    );
    assert_eq!(
        visit("image-previous-file", Args::NONE),
        [ImageChange::Visit(-1)]
    );
    assert_eq!(
        visit("image-next-file", prefix(Prefix::Number(3))),
        [ImageChange::Visit(3)]
    );
    assert_eq!(
        visit("image-previous-file", prefix(Prefix::Negative)),
        [ImageChange::Visit(1)]
    );
}

#[test]
fn animation_keys_ask_for_play_frames_and_speeds() {
    assert_eq!(
        asked("image-toggle-animation", Args::NONE),
        [ImageChange::Animate]
    );
    assert_eq!(
        asked("image-next-frame", Args::NONE),
        [ImageChange::Frame(1)]
    );
    assert_eq!(
        asked("image-previous-frame", prefix(Prefix::Number(3))),
        [ImageChange::Frame(-3)]
    );
    assert_eq!(
        asked("image-next-frame", prefix(Prefix::Negative)),
        [ImageChange::Frame(-1)]
    );
    assert_eq!(
        typed("image-goto-frame", "3"),
        Ok(vec![ImageChange::FrameNumber(3)])
    );
    for (name, speed) in [
        ("image-increase-speed", ImageSpeed::Faster),
        ("image-decrease-speed", ImageSpeed::Slower),
        ("image-reverse-speed", ImageSpeed::Reverse),
        ("image-reset-speed", ImageSpeed::Reset),
    ] {
        assert_eq!(
            asked(name, Args::NONE),
            [ImageChange::Speed(speed)],
            "{name}"
        );
    }
}

/// The last line `*Messages*` holds.
fn last_message(editor: &Editor) -> String {
    let messages = editor.buffer(editor.messages_buffer()).unwrap();
    let text = messages.text().to_string();
    text.lines().last().unwrap_or_default().to_owned()
}

#[test]
fn c_c_c_c_shows_the_file_as_text_and_back_with_emacs_s_words() {
    let mut editor = editor("text");
    let mut svg = Buffer::visiting(PathBuf::from("/p/a.svg"));
    svg.apply_load(oso_core::load::decode_all(
        b"<svg/>",
        oso_core::display_map::TabWidth::default(),
    ));
    let id = editor.add_buffer(svg);
    editor.show(id);

    assert_eq!(
        run(&mut editor, "image-toggle-display", Args::NONE).0,
        Ok(())
    );
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.mode(), Mode::Fundamental);
    assert_eq!(buffer.picture_as_text(), Some(ImageFormat::Svg));
    assert_eq!(
        last_message(&editor),
        "Type C-c C-c to view the image as an image"
    );

    assert_eq!(
        run(&mut editor, "image-toggle-display", Args::NONE).0,
        Ok(())
    );
    assert_eq!(
        editor.buffer(id).unwrap().mode(),
        Mode::Image(ImageFormat::Svg)
    );
    assert_eq!(
        last_message(&editor),
        "Type C-c C-c to view the image as text"
    );
}

#[test]
fn a_png_s_text_view_goes_back_with_no_word() {
    let mut editor = picture();
    let id = editor.window().buffer();
    assert_eq!(
        run(&mut editor, "image-toggle-display", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.buffer(id).unwrap().mode(), Mode::Fundamental);
    let before = last_message(&editor);
    assert_eq!(
        run(&mut editor, "image-toggle-display", Args::NONE).0,
        Ok(())
    );
    assert_eq!(
        editor.buffer(id).unwrap().mode(),
        Mode::Image(ImageFormat::Png)
    );
    assert_eq!(
        last_message(&editor),
        before,
        "Emacs says nothing for a PNG"
    );
}
