//! The helper's PDF role (ADR 0231, steps 5 and 6), started with `pdf` as oso starts it: it
//! answers a PDF's probe, pages, outline, labels and text inside its fonts sandbox, through the
//! client too; it reads only a read-only descriptor oso passed; each role refuses the other's
//! requests; and a helper that cannot enter its sandbox stops before it answers anything.
//!
//! Must not depend on: anything but the crates' public items. The PDFs are made here.

use std::ffi::OsString;
use std::os::fd::{AsFd, OwnedFd};
use std::time::Duration;

use oso_platform::control::ControlStream;
use oso_platform::shared_map::SharedMap;
use oso_view::channel::Channel;
use oso_view::limits::MAP_LEN;
use oso_view::message::{self, Format, OutlineEntry, PROTOCOL_VERSION, Refusal, Reply, Request};

use super::in_its_sandbox::{PATIENCE, file, ready, ready_as};

fn pdf_role() -> Vec<OsString> {
    vec!["pdf".into()]
}

/// A PDF of two pages, 200 × 100 points whose left 50 are black, the second turned a quarter,
/// with an outline of two entries and labels `i`, `ii`.
fn two_pages() -> Vec<u8> {
    let stream = "0 0 0 rg 0 0 50 1000 re f";
    let page = |rotate| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Rotate {rotate} /Contents 3 0 R >>"
        )
    };
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /PageLabels << /Nums [0 << /S /r >>] >> >>"
            .to_owned(),
        "<< /Type /Pages /Kids [4 0 R 5 0 R] /Count 2 >>".to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        page(0),
        page(90),
        "<< /Type /Outlines /First 7 0 R /Last 8 0 R /Count 2 >>".to_owned(),
        "<< /Title (One) /Parent 6 0 R /Next 8 0 R /Dest [4 0 R /Fit] >>".to_owned(),
        "<< /Title (Two) /Parent 6 0 R /Prev 7 0 R /Dest [5 0 R /Fit] >>".to_owned(),
    ];
    assemble(&objects)
}

/// A PDF of `objects`, object 1 its catalog, with its cross-reference table.
fn assemble(objects: &[String]) -> Vec<u8> {
    let mut text = String::from("%PDF-1.7\n");
    let mut offsets = Vec::new();
    for (number, object) in (1..).zip(objects) {
        offsets.push(text.len());
        text += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    let table = text.len();
    text += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        text += &format!("{offset:010} 00000 n \n");
    }
    text += &format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    );
    text.into_bytes()
}

/// Sends `request` with `fd` and reads the reply.
fn ask(channel: &Channel, request: Request, fd: &OwnedFd) -> Reply {
    channel.send_request(&request, fd.as_fd()).unwrap();
    channel.receive_reply().unwrap()
}

#[test]
fn it_answers_a_pdf_s_probe_pages_outline_and_labels() {
    let (mut child, channel, map) = ready_as(&pdf_role());
    let pdf = file(&two_pages());
    let info = Reply::Info {
        id: 1,
        format: Format::Pdf,
        width: 200,
        height: 100,
        frames: 2,
        orientation: 1,
    };
    assert_eq!(ask(&channel, Request::Probe { id: 1 }, &pdf), info);
    let page = Reply::Page {
        id: 2,
        page: 1,
        width: 100,
        height: 200,
        turns: 1,
    };
    assert_eq!(ask(&channel, Request::Page { id: 2, page: 1 }, &pdf), page);
    // Drawn up to fit, the page's shape kept; its left part dark, its right white.
    let decode = Request::Decode {
        id: 3,
        max_width: 400,
        max_height: 400,
        frame: 0,
    };
    let reply = ask(&channel, decode, &pdf);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                id: 3,
                width: 400,
                height: 200,
                frame: 0,
                ..
            }
        ),
        "{reply:?}"
    );
    let mut pixels = Vec::new();
    map.copy_out(0, 400 * 200 * 4, &mut pixels).unwrap();
    let at = |x: usize, y: usize| &pixels[(y * 400 + x) * 4..][..4];
    assert_eq!(at(10, 100), [0, 0, 0, 255]);
    assert_eq!(at(390, 100), [255, 255, 255, 255]);
    let past = Request::Decode {
        id: 4,
        max_width: 400,
        max_height: 400,
        frame: 2,
    };
    let no_frame = Reply::Refused {
        id: 4,
        refusal: Refusal::NoFrame,
    };
    assert_eq!(ask(&channel, past, &pdf), no_frame);
    let Reply::Listed { id: 5, len, count } = ask(&channel, Request::Outline { id: 5 }, &pdf)
    else {
        panic!("no outline");
    };
    let mut bytes = Vec::new();
    map.copy_out(0, len as usize, &mut bytes).unwrap();
    let entry = |page, title: &str| OutlineEntry {
        depth: 0,
        page: Some(page),
        title: title.to_owned(),
    };
    assert_eq!(
        message::read_outline(&bytes, count).unwrap(),
        [entry(0, "One"), entry(1, "Two")]
    );
    let Reply::Listed { id: 6, len, count } = ask(&channel, Request::Labels { id: 6 }, &pdf) else {
        panic!("no labels");
    };
    map.copy_out(0, len as usize, &mut bytes).unwrap();
    assert_eq!(message::read_labels(&bytes, count).unwrap(), ["i", "ii"]);
    drop(channel);
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

/// Text in a font the PDF does not embed is drawn with the system's, which only the fonts
/// sandbox reads: with none, the page would come out blank. Its characters read back, each with
/// its box, inside the sandbox too (step 6).
#[test]
fn text_in_a_font_the_pdf_does_not_embed_is_drawn_and_read() {
    let stream = "BT /F1 48 Tf 10 30 Td (Hello) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 3 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let (_child, channel, map) = ready_as(&pdf_role());
    let pdf = file(&assemble(&objects));
    let decode = Request::Decode {
        id: 1,
        max_width: 200,
        max_height: 100,
        frame: 0,
    };
    let reply = ask(&channel, decode, &pdf);
    assert!(
        matches!(
            reply,
            Reply::Pixels {
                width: 200,
                height: 100,
                ..
            }
        ),
        "{reply:?}"
    );
    let mut pixels = Vec::new();
    map.copy_out(0, 200 * 100 * 4, &mut pixels).unwrap();
    let ink = pixels.chunks(4).filter(|pixel| pixel[0] < 128).count();
    assert!(ink > 300, "{ink} dark pixels");
    let Reply::Listed { id: 2, len, count } = ask(&channel, Request::Text { id: 2, page: 0 }, &pdf)
    else {
        panic!("no text");
    };
    let mut bytes = Vec::new();
    map.copy_out(0, len as usize, &mut bytes).unwrap();
    let text = message::read_text(&bytes, count).unwrap();
    assert_eq!(text.text, "Hello");
    assert!(text.boxes.iter().all(|char_box| !char_box.is_empty()));
    assert!(
        text.boxes
            .windows(2)
            .all(|pair| pair[0].left < pair[1].left)
    );
    let no_page = Reply::Refused {
        id: 3,
        refusal: Refusal::NoFrame,
    };
    assert_eq!(
        ask(&channel, Request::Text { id: 3, page: 1 }, &pdf),
        no_page
    );
}

/// oso opens files read-only; a descriptor that could write is not read. Nor is a picture,
/// which is the other role's.
#[test]
fn it_reads_only_a_read_only_descriptor_of_a_pdf() {
    let (_child, channel, _map) = ready_as(&pdf_role());
    let path = std::env::temp_dir().join(format!("oso-view-pdf-{}", std::process::id()));
    std::fs::write(&path, two_pages()).unwrap();
    let writable: OwnedFd = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap()
        .into();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        ask(&channel, Request::Probe { id: 1 }, &writable),
        Reply::Failed { id: 1 }
    );
    let png = file(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    let unknown = Reply::Refused {
        id: 2,
        refusal: Refusal::Unknown,
    };
    assert_eq!(ask(&channel, Request::Probe { id: 2 }, &png), unknown);
}

#[test]
fn the_picture_role_refuses_a_pdf_and_its_requests() {
    let (_child, channel, _map) = ready();
    let pdf = file(&two_pages());
    let unknown = |id| Reply::Refused {
        id,
        refusal: Refusal::Unknown,
    };
    assert_eq!(ask(&channel, Request::Probe { id: 1 }, &pdf), unknown(1));
    assert_eq!(
        ask(&channel, Request::Page { id: 2, page: 0 }, &pdf),
        unknown(2)
    );
    assert_eq!(ask(&channel, Request::Outline { id: 3 }, &pdf), unknown(3));
    assert_eq!(ask(&channel, Request::Labels { id: 4 }, &pdf), unknown(4));
    assert_eq!(
        ask(&channel, Request::Text { id: 5, page: 0 }, &pdf),
        unknown(5)
    );
}

/// As oso drives it: the client starts the helper with `pdf` and reads the lists back.
#[test]
fn the_client_gets_a_pdf_s_outline_and_labels() {
    use oso_platform::process::Executable;
    use oso_view::client::{Answer, Ask, Bounds, Job, Viewer};

    let helper = Executable::absolute(env!("CARGO_BIN_EXE_oso-view-helper")).unwrap();
    let (sender, woken) = std::sync::mpsc::channel();
    let wake = Box::new(move || {
        let _ = sender.send(());
    });
    let bounds = Bounds {
        time: PATIENCE,
        ..Bounds::default()
    };
    let viewer = Viewer::start(helper, pdf_role(), bounds, wake).unwrap();
    let next = |ask| {
        viewer.ask(Job {
            slot: 1,
            file: file(&two_pages()).into(),
            ask,
        });
        woken.recv_timeout(2 * PATIENCE).unwrap();
        viewer.take().pop().unwrap().1
    };
    let info = Answer::Info {
        format: Format::Pdf,
        width: 200,
        height: 100,
        frames: 2,
        orientation: 1,
    };
    assert_eq!(next(Ask::Probe), info);
    let Answer::Outline(outline) = next(Ask::Outline) else {
        panic!("no outline");
    };
    assert_eq!(outline.len(), 2);
    assert_eq!(
        next(Ask::Labels),
        Answer::Labels(vec!["i".into(), "ii".into()])
    );
    let page = Answer::Page {
        page: 1,
        width: 100,
        height: 200,
        turns: 1,
    };
    assert_eq!(next(Ask::Page { page: 1 }), page);
    // Its pages hold no text: none comes back, and nothing is wrong.
    assert_eq!(
        next(Ask::Text { page: 0 }),
        Answer::Text(message::PageText::default())
    );
}

#[test]
fn an_argument_it_does_not_know_is_another_build_s() {
    let (_ours, theirs) = ControlStream::pair().unwrap();
    let mut child = super::start_as(&["pdfs".into()], Some(theirs.as_fd()));
    drop(theirs);
    assert_eq!(child.wait().unwrap().code(), Some(5));
}

/// The helper cannot enter its sandbox inside another one: started by `sandbox-exec` in a
/// sandbox that allows everything, its own `sandbox_init` is refused, and it must stop with
/// exit 3 before it reads the PDF sent to it, and answer nothing.
#[test]
fn a_helper_that_cannot_enter_its_sandbox_answers_nothing() {
    use oso_platform::process::{Executable, PassedFd, Sink, Source, Spawn, spawn};
    let outer = Executable::absolute("/usr/bin/sandbox-exec").unwrap();
    let (ours, theirs) = ControlStream::pair().unwrap();
    let mut child = spawn(&Spawn {
        executable: &outer,
        args: &[
            "-p".into(),
            "(version 1)(allow default)".into(),
            env!("CARGO_BIN_EXE_oso-view-helper").into(),
            "pdf".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })
    .unwrap();
    drop(theirs);
    ours.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let channel = Channel::new(ours);
    let map = SharedMap::create(MAP_LEN).unwrap();
    let hello = Request::Hello {
        version: PROTOCOL_VERSION,
        map_len: u32::try_from(MAP_LEN).unwrap(),
    };
    // It may have stopped already: what is sent may not arrive.
    let _ = channel.send_request(&hello, map.as_fd());
    let pdf = file(&two_pages());
    let _ = channel.send_request(&Request::Probe { id: 1 }, pdf.as_fd());
    assert_eq!(child.wait().unwrap().code(), Some(3), "no sandbox");
    assert!(channel.receive_reply().is_err(), "it answered");
}
