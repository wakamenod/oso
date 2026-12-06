//! PDFs through a running instance (ADR 0231, step 5b): a PDF's file opens in pdf-view-mode,
//! read-only, and on macOS, the one OS with the view helper so far, the window draws its first
//! page fitted to the text area, its modeline says `PDFView P1/2`, and agents learn its page
//! count and the page shown.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which file takes
//! which mode, how a page is fitted, and the helper's drawing are in unit tests.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::harness::{App, Scratch};
use super::png::Png;

/// The first page's one colour, sRGB.
const RED: [u8; 3] = [255, 0, 0];

/// The second page's.
const BLUE: [u8; 3] = [0, 0, 255];

/// A PDF of two pages of 200 × 100 points, the first all red, the second all blue: made here,
/// so the flow reads no file but its own.
fn two_pages() -> Vec<u8> {
    let page = |contents: u32| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> \
             /Contents {contents} 0 R >>"
        )
    };
    let stream = |fill: &str| {
        let body = format!("{fill} rg 0 0 200 100 re f");
        format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len())
    };
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_owned(),
        page(4),
        stream("1 0 0"),
        page(6),
        stream("0 0 1"),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", at + 1).as_bytes());
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.extend_from_slice(table.as_bytes());
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// How many of the screenshot's pixels are `colour`, within a few levels.
fn count(shot: &Png, colour: [u8; 3]) -> usize {
    shot.rgba
        .chunks_exact(4)
        .filter(|pixel| (0..3).all(|at| pixel[at].abs_diff(colour[at]) <= 8))
        .count()
}

/// What `state` says of the PDF's buffer: its `pdf`, once its page shows.
fn shown_pdf(state: &Value) -> Option<&Value> {
    let buffers = state["buffers"].as_array()?;
    let pdf = buffers.iter().find(|buffer| buffer["kind"] == "pdf")?;
    Some(&pdf["pdf"]).filter(|pdf| !pdf["shown"].is_null())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_pdf_opens_read_only_and_its_first_page_is_drawn_fitted_to_the_window() {
    let scratch = Scratch::new("pdfs");
    let file = scratch.write("two.pdf", &two_pages());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    let state = app.wait_for("the first page shown", |state| {
        shown_pdf(state).is_some()
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("PDFView P1/2"))
    });
    let pdf = shown_pdf(&state).expect("waited for");
    assert_eq!(
        (pdf["pages"].as_u64(), pdf["page"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(pdf["fit"], "page");
    let size = |key: &str| pdf["shown"][key].as_u64().expect("a size") as usize;
    let (width, height) = (size("width"), size("height"));
    assert!(
        width.abs_diff(2 * height) <= 2,
        "its shape: {width} × {height}"
    );
    let whole = width * height;
    // Its edges may fall between pixels and be filtered; its inside is the colour itself.
    let inside = (width - 2) * (height - 2);
    let started = Instant::now();
    let shot = loop {
        let shot = app.screenshot();
        if count(&shot, RED) >= inside || started.elapsed() > Duration::from_secs(10) {
            break shot;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let red = count(&shot, RED);
    assert!(
        (inside..=whole + 2 * (width + height)).contains(&red),
        "the first page is drawn once, at the size it fits: {red} red pixels for {whole}"
    );
    assert_eq!(count(&shot, BLUE), 0, "the second page is not drawn");
}
