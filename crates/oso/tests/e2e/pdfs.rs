//! PDFs through a running instance (ADR 0231, step 5b): a PDF's file opens in pdf-view-mode,
//! read-only, and on macOS, the one OS with the view helper so far, the window draws its first
//! page fitted to the text area, its modeline says `P1/2  PDFView`, and agents learn its page
//! count and the page shown; pdf-view-mode's keys go through the pages, stop at the last saying
//! so, go to a page typed, centre a narrow page, zoom it and fit it to the window's width; and
//! (step 5c) scroll a page fitted to the width on to the next page at its bottom and back to the
//! previous one's bottom at its top, and turn it; and (step 5c-2) walk the window's history of
//! pages, keep a place in a register and show it again, and open the file again, after an exit,
//! on the page and fit it showed last; and (step 5d-1) show the outline in a buffer of its own,
//! go to an entry's page from it, go to a page by its label, and say when a PDF has no outline;
//! `M-RET` deletes the outline's window (ADR 0245); and (step 5d-2) fold its entries with `TAB`
//! and `Q`, and show the one `.` goes to; and (step 6b) search its pages' texts with `C-s`,
//! the match marked on the page it goes to, `C-g` going back to where it began and `RET`
//! staying, with `B` back; and the wheel scrolls a page on to the next page at its bottom and
//! back at its top; and (step 6c) `M-s o` lists the lines that match in a buffer of their own,
//! whose keys show a match in the PDF's window, and lists a search's string from its prompt;
//! and (step 5e-2) `C-c C-r m` and `C-c C-r t` colour the page again, midnight's white paper
//! dark, and off again.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which file takes
//! which mode, how a page is fitted, and the helper's drawing are in unit tests.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::harness::{App, Scratch};
use super::png::Png;

/// The first page's one colour, sRGB.
const RED: [u8; 3] = [255, 0, 0];

/// The second page's.
const BLUE: [u8; 3] = [0, 0, 255];

/// The third page's, in the keys' flow.
const GREEN: [u8; 3] = [0, 255, 0];

/// A PDF of two pages of 200 × 100 points, the first all red, the second all blue: made here,
/// so the flow reads no file but its own.
fn two_pages() -> Vec<u8> {
    pdf((200, 100), &["1 0 0", "0 0 1"])
}

/// A PDF of a page of `size` points for each of `fills`, each page all that colour.
fn pdf(size: (u32, u32), fills: &[&str]) -> Vec<u8> {
    pdf_with(size, fills, "", &[])
}

/// A PDF of three pages of 100 × 200 points, red, blue and green, labelled `i`, `ii` and `1`,
/// whose outline is `Preface` on the first page, `Chapter` on the second and, below it,
/// `Section` on the third.
fn outlined() -> Vec<u8> {
    // The pages are objects 3, 5 and 7; the outline's start at 9.
    let catalog = "/Outlines 9 0 R /PageLabels << /Nums [0 << /S /r >> 2 << /S /D >>] >>";
    let outline = [
        "<< /Type /Outlines /First 10 0 R /Last 11 0 R /Count 3 >>",
        "<< /Title (Preface) /Parent 9 0 R /Next 11 0 R /Dest [3 0 R /Fit] >>",
        "<< /Title (Chapter) /Parent 9 0 R /Prev 10 0 R /First 12 0 R /Last 12 0 R /Count 1 \
         /Dest [5 0 R /Fit] >>",
        "<< /Title (Section) /Parent 11 0 R /Dest [7 0 R /Fit] >>",
    ];
    pdf_with((100, 200), &["1 0 0", "0 0 1", "0 1 0"], catalog, &outline)
}

/// As [`pdf`], with `catalog` added to the catalog's entries and `extra` objects after the
/// pages', numbered from 3 + 2 × the pages.
fn pdf_with((width, height): (u32, u32), fills: &[&str], catalog: &str, extra: &[&str]) -> Vec<u8> {
    let bodies: Vec<String> = (fills.iter())
        .map(|fill| format!("{fill} rg 0 0 {width} {height} re f"))
        .collect();
    pdf_of((width, height), &bodies, "", (catalog, extra))
}

/// A PDF of three pages of 300 × 100 points, white, each with a line of black Helvetica, which
/// the PDF does not embed: `first page`, `a word here` and `another word`.
fn texts() -> Vec<u8> {
    let font = "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >>";
    let bodies: Vec<String> = ["first page", "a word here", "another word"]
        .iter()
        .map(|line| {
            format!("1 1 1 rg 0 0 300 100 re f 0 0 0 rg BT /F1 24 Tf 20 40 Td ({line}) Tj ET")
        })
        .collect();
    pdf_of((300, 100), &bodies, font, ("", &[]))
}

/// A PDF of a page of `size` points for each of `bodies`, its content stream, with `resources`
/// in each page's resources, `catalog` added to the catalog's entries and `extra` objects after
/// the pages', numbered from 3 + 2 × the pages.
fn pdf_of(
    (width, height): (u32, u32),
    bodies: &[String],
    resources: &str,
    (catalog, extra): (&str, &[&str]),
) -> Vec<u8> {
    let page = |contents: usize| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] \
             /Resources << {resources} >> /Contents {contents} 0 R >>"
        )
    };
    let stream = |body: &str| format!("<< /Length {} >>\nstream\n{body}\nendstream", body.len());
    let kids: Vec<String> = (0..bodies.len())
        .map(|at| format!("{} 0 R", 3 + 2 * at))
        .collect();
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog}>>"),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            bodies.len()
        ),
    ];
    for (at, body) in bodies.iter().enumerate() {
        objects.push(page(4 + 2 * at));
        objects.push(stream(body));
    }
    objects.extend(extra.iter().map(|object| (*object).to_owned()));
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
                .is_some_and(|modeline| modeline.contains("P1/2  PDFView"))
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

/// The middle across of the screenshot's pixels that are `colour`, and how many there are.
fn across(shot: &Png, colour: [u8; 3]) -> (f64, usize) {
    let (mut x, mut n) = (0.0, 0);
    for (at, pixel) in shot.rgba.chunks_exact(4).enumerate() {
        if (0..3).all(|channel| pixel[channel].abs_diff(colour[channel]) <= 8) {
            x += f64::from(at as u32 % shot.width);
            n += 1;
        }
    }
    (x / n.max(1) as f64, n)
}

/// Waits until the screenshot shows `colour` and none of `others`, and gives it.
fn wait_for_colour(app: &mut App, colour: [u8; 3], others: &[[u8; 3]]) -> Png {
    let started = Instant::now();
    loop {
        let shot = app.screenshot();
        let shows = count(&shot, colour) > 1000;
        let alone = others.iter().all(|other| count(&shot, *other) == 0);
        if shows && alone {
            return shot;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{colour:?} did not show alone"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the modeline shows `page` and gives the state.
fn wait_for_page(app: &mut App, page: &str) -> Value {
    let what = format!("{page}  PDFView");
    app.wait_for(&what, |state| {
        shown_pdf(state).is_some()
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains(&what))
    })
}

/// The width a `state` gives the PDF's page shown, and its fit.
fn shown_width(state: &Value) -> (u64, String) {
    let pdf = shown_pdf(state).expect("a page shows");
    let width = pdf["shown"]["width"].as_u64().expect("a width");
    (width, pdf["fit"].as_str().unwrap_or_default().to_owned())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn pdf_view_mode_s_keys_go_through_the_pages_and_fit_them() {
    let scratch = Scratch::new("pdf-keys");
    let file = scratch.write("three.pdf", &pdf((100, 200), &["1 0 0", "0 1 0", "0 0 1"]));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    let first = wait_for_page(&mut app, "P1/3");
    let (fitted, fit) = shown_width(&first);
    assert_eq!(fit, "page");
    let shot = wait_for_colour(&mut app, RED, &[GREEN, BLUE]);
    // A page half as wide as tall is narrower than the window: centred across it.
    let (middle, _) = across(&shot, RED);
    let half = f64::from(shot.width) / 2.0;
    assert!(
        (middle - half).abs() <= 12.0,
        "the page is centred: its middle at {middle}, the window's at {half}"
    );

    app.send_keys("n");
    wait_for_page(&mut app, "P2/3");
    wait_for_colour(&mut app, GREEN, &[RED, BLUE]);
    app.send_keys("M->");
    wait_for_page(&mut app, "P3/3");
    wait_for_colour(&mut app, BLUE, &[RED, GREEN]);
    app.send_keys("n");
    app.wait_for("Last page", |state| state["echo"] == "Last page");
    wait_for_page(&mut app, "P3/3");
    app.send_keys("M-<");
    wait_for_page(&mut app, "P1/3");

    app.send_keys("M-g g");
    app.wait_for("the page prompt", |state| {
        state["prompts"][0]["prompt"] == "Goto page: "
    });
    app.send_keys("2 RET");
    wait_for_page(&mut app, "P2/3");
    wait_for_colour(&mut app, GREEN, &[RED, BLUE]);

    app.send_keys("+");
    let zoomed = app.wait_for("a zoom", |state| {
        shown_pdf(state).is_some_and(|_| shown_width(state).1 == "scale")
            && shown_width(state).0 != fitted
    });
    let (width, _) = shown_width(&zoomed);
    let wanted = fitted as f64 * 1.1;
    assert!(
        (width as f64 - wanted).abs() <= 2.0,
        "`+` shows it 10% larger: {width} for {wanted}"
    );
    app.send_keys("W");
    let wide = app.wait_for("fit width", |state| {
        shown_pdf(state).is_some_and(|_| shown_width(state).1 == "width")
            && shown_width(state).0 > width
    });
    let (wide, _) = shown_width(&wide);
    assert!(wide > 2 * fitted, "as wide as the window: {wide}");
    app.send_keys("0");
    app.wait_for("the first view again", |state| {
        shown_pdf(state).is_some_and(|_| shown_width(state) == (fitted, "page".to_owned()))
    });
}

/// How far down a `state` says the PDF's page shown is scrolled.
fn scrolled_down(state: &Value) -> u64 {
    shown_pdf(state).map_or(0, |pdf| pdf["scroll"]["y"].as_u64().unwrap_or(0))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn pdf_view_mode_scrolls_on_to_the_next_page_at_the_edge_and_turns_the_page() {
    let scratch = Scratch::new("pdf-scroll");
    let file = scratch.write("three.pdf", &pdf((100, 200), &["1 0 0", "0 1 0", "0 0 1"]));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/3");
    // As wide as the window, a page twice as tall as wide is taller than it.
    app.send_keys("W");
    app.wait_for("fit width", |state| {
        shown_pdf(state).is_some_and(|_| shown_width(state).1 == "width")
    });
    app.send_keys("SPC");
    let down = app.wait_for("a scroll", |state| scrolled_down(state) > 0);
    assert!(
        down["modeline"]
            .as_str()
            .unwrap_or_default()
            .contains("P1/3"),
        "a scroll stays on its page"
    );
    let mut turned_over = false;
    for _ in 0..10 {
        app.send_keys("SPC");
        let state = app.state();
        if state["modeline"]
            .as_str()
            .unwrap_or_default()
            .contains("P2/3")
        {
            turned_over = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(turned_over, "`SPC` at the bottom goes on to the next page");
    let next = wait_for_page(&mut app, "P2/3");
    assert_eq!(scrolled_down(&next), 0, "from its top");
    wait_for_colour(&mut app, GREEN, &[RED, BLUE]);

    app.send_keys("DEL");
    wait_for_page(&mut app, "P1/3");
    app.wait_for("the previous page's bottom", |state| {
        scrolled_down(state) > 0
    });
    wait_for_colour(&mut app, RED, &[GREEN, BLUE]);
    app.send_keys("C-n");
    wait_for_page(&mut app, "P2/3");

    app.send_keys("P R");
    let turned = app.wait_for("a quarter turn", |state| {
        shown_pdf(state).is_some_and(|pdf| {
            pdf["rotation"] == 90
                && pdf["fit"] == "page"
                && pdf["shown"]["width"].as_u64() > pdf["shown"]["height"].as_u64()
        })
    });
    let shown = &shown_pdf(&turned).expect("a page shows")["shown"];
    assert!(
        shown["width"].as_u64() > shown["height"].as_u64(),
        "a tall page turned shows wide: {shown}"
    );
    wait_for_colour(&mut app, GREEN, &[RED, BLUE]);
}

/// Waits until the prompt that says `prompt` is open.
fn wait_for_prompt(app: &mut App, prompt: &str) {
    app.wait_for(prompt, |state| state["prompts"][0]["prompt"] == prompt);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn pdf_view_mode_s_history_and_registers_go_back_and_the_page_is_kept_over_an_exit() {
    let scratch = Scratch::new("pdf-places");
    let file = scratch.write("three.pdf", &pdf((100, 200), &["1 0 0", "0 1 0", "0 0 1"]));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/3");

    app.send_keys("M-g g");
    wait_for_prompt(&mut app, "Goto page: ");
    app.send_keys("3 RET");
    wait_for_page(&mut app, "P3/3");
    app.send_keys("B");
    wait_for_page(&mut app, "P1/3");
    app.send_keys("N");
    wait_for_page(&mut app, "P3/3");
    app.send_keys("N");
    app.wait_for("the history's end", |state| {
        state["echo"] == "Beginning of history"
    });

    app.send_keys("m");
    wait_for_prompt(&mut app, "Position to register: ");
    app.send_keys("a");
    app.wait_for("the prompt closed", |state| {
        state["prompts"] == serde_json::json!([])
    });
    app.send_keys("M-<");
    wait_for_page(&mut app, "P1/3");
    app.send_keys("'");
    wait_for_prompt(&mut app, "Jump to register: ");
    app.send_keys("a");
    wait_for_page(&mut app, "P3/3");
    wait_for_colour(&mut app, BLUE, &[RED, GREEN]);

    app.send_keys("W");
    app.wait_for("fit width", |state| {
        shown_pdf(state).is_some_and(|_| shown_width(state).1 == "width")
    });
    // At once: the exit waits for the places' write itself.
    let _ = app.exchange("exit", None);
    app.wait_for_exit();

    let mut again = App::start(Some(&file), scratch.path());
    again.wait_until_ready();
    let state = wait_for_page(&mut again, "P3/3");
    assert_eq!(shown_width(&state).1, "width", "the fit is kept too");
    wait_for_colour(&mut again, BLUE, &[RED, GREEN]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn pdf_outline_lists_the_entries_goes_to_their_pages_and_m_g_l_goes_to_a_label() {
    let scratch = Scratch::new("pdf-outline");
    let file = scratch.write("outlined.pdf", &outlined());
    let plain = scratch.write("plain.pdf", &two_pages());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/3");

    app.send_keys("o");
    let state = app.wait_for("the outline", |state| {
        state["buffer"]["name"] == "*Outline outlined.pdf*"
    });
    assert_eq!(state["text"]["rows"][0], "Preface (1)");
    assert_eq!(state["text"]["rows"][1], "Chapter (2)");
    assert_eq!(state["text"]["rows"][2], "  Section (3)");
    assert_eq!(state["echo"], "Try SPC, o, . or M-RET");

    // TAB on `Chapter` hides `Section` behind an ellipsis, and shows it again (step 5d-2).
    app.send_keys("n TAB");
    app.wait_for("Chapter folded", |state| {
        state["text"]["rows"][1] == "Chapter (2)..." && state["text"]["rows"][2] != "  Section (3)"
    });
    app.send_keys("TAB");
    app.wait_for("Chapter shown", |state| {
        state["text"]["rows"][2] == "  Section (3)"
    });
    // Q on a top-level entry leaves only the top level.
    app.send_keys("Q");
    app.wait_for("the top level", |state| {
        state["text"]["rows"][1] == "Chapter (2)..."
    });

    // RET on `Chapter` shows its page in the PDF's window and selects it.
    app.send_keys("RET");
    wait_for_page(&mut app, "P2/3");
    wait_for_colour(&mut app, BLUE, &[RED, GREEN]);

    // The labels are the PDF's: `1` is the third page's. They are read after the page.
    app.wait_for("the labels", |state| {
        shown_pdf(state).is_some_and(|pdf| pdf["labels"] == 3)
    });
    app.send_keys("M-g l");
    wait_for_prompt(&mut app, "Goto label: ");
    app.send_keys("1 RET");
    wait_for_page(&mut app, "P3/3");
    wait_for_colour(&mut app, GREEN, &[RED, BLUE]);

    // `M-RET` on `Chapter` shows its page and deletes the outline's window, which `o` split
    // off, leaving the PDF's selected (ADR 0245).
    app.send_keys("C-x o");
    app.wait_for("the outline selected", |state| {
        state["buffer"]["name"] == "*Outline outlined.pdf*"
    });
    app.send_keys("M-RET");
    wait_for_page(&mut app, "P2/3");
    let state = app.wait_for("one window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|windows| windows.len() == 1)
    });
    assert_eq!(state["buffer"]["name"], "outlined.pdf");

    // On the third page, `o` shows the outline again, folded as it was, and `.` shows the
    // hidden `Section`, the third page's, and goes to it.
    app.send_keys("n");
    wait_for_page(&mut app, "P3/3");
    app.send_keys("o");
    app.wait_for("the outline again", |state| {
        state["buffer"]["name"] == "*Outline outlined.pdf*"
            && state["text"]["rows"][1] == "Chapter (2)..."
    });
    app.send_keys(".");
    app.wait_for("Section shown", |state| {
        state["text"]["rows"][2] == "  Section (3)" && state["cursor"]["row"] == 2
    });

    app.open_file(&plain);
    app.wait_for("the plain PDF", |state| {
        state["buffer"]["name"] == "plain.pdf"
    });
    wait_for_page(&mut app, "P1/2");
    app.send_keys("o");
    app.wait_for("no outline", |state| state["echo"] == "PDF has no outline");
}

/// How many of the screenshot's pixels have a colour, not a grey: a search's marks tint the
/// white page and its black text.
fn tinted(shot: &Png) -> usize {
    shot.rgba
        .chunks_exact(4)
        .filter(|pixel| {
            let (most, least) = (pixel[..3].iter().max(), pixel[..3].iter().min());
            most.zip(least)
                .is_some_and(|(most, least)| most - least > 48)
        })
        .count()
}

/// The row the innermost prompt's float starts on, once it shows.
fn prompt_row(state: &Value) -> Option<u64> {
    state["prompts"][0]["region"]["row"].as_u64()
}

/// Waits until the state says the search's match current on the page shown is `current`.
fn wait_for_match(app: &mut App, current: u64) -> Value {
    app.wait_for(&format!("match {current}"), |state| {
        shown_pdf(state).is_some_and(|pdf| pdf["search"]["current"] == current)
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_s_searches_the_pages_marks_the_match_and_c_g_or_ret_ends_it() {
    let scratch = Scratch::new("pdf-search");
    let file = scratch.write("texts.pdf", &texts());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/3");

    // The first page has no `word`: the search reads the next and shows it, its match marked.
    app.send_keys("C-s");
    wait_for_prompt(&mut app, "I-search: ");
    let unmarked = tinted(&app.screenshot());
    let usual = prompt_row(&app.state()).expect("the prompt's float");
    app.send_keys("w o r d");
    wait_for_page(&mut app, "P2/3");
    let state = wait_for_match(&mut app, 1);
    assert_eq!(shown_pdf(&state).unwrap()["search"]["matches"], 1);
    // The match is under the float, and the page shows whole: the float goes low (step 6b-2).
    app.wait_for("the prompt's float low", |state| {
        prompt_row(state).is_some_and(|row| row > usual)
    });
    let started = Instant::now();
    while tinted(&app.screenshot()) < unmarked + 200 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the match was not marked"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // `C-s` goes on to the third page; past its match, the search fails.
    app.send_keys("C-s");
    wait_for_page(&mut app, "P3/3");
    wait_for_match(&mut app, 1);
    app.send_keys("C-s");
    app.wait_for("failing", |state| {
        shown_pdf(state).is_some_and(|pdf| pdf["search"]["failing"] == true)
    });

    // `C-g` ends it on the page it began on, with no search left.
    app.send_keys("C-g");
    let state = wait_for_page(&mut app, "P1/3");
    assert!(shown_pdf(&state).unwrap()["search"].is_null());

    // `RET` stays where it is, and `B` goes back to where the search began.
    app.send_keys("C-s");
    wait_for_prompt(&mut app, "I-search: ");
    app.send_keys("w o r d C-s");
    wait_for_page(&mut app, "P3/3");
    app.send_keys("RET");
    app.wait_for("the prompt closed", |state| {
        state["prompts"] == serde_json::json!([])
    });
    let state = wait_for_page(&mut app, "P3/3");
    assert!(shown_pdf(&state).unwrap()["search"].is_null());
    app.send_keys("B");
    wait_for_page(&mut app, "P1/3");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_wheel_scrolls_a_pdf_s_page_on_to_the_next_page_and_back() {
    let scratch = Scratch::new("pdf-wheel");
    let file = scratch.write("tall.pdf", &pdf((100, 200), &["1 0 0", "0 0 1"]));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/2");
    // As wide as the window, the page is twice as tall as wide: taller than the window.
    app.send_keys("W");
    app.wait_for("fit width", |state| {
        shown_pdf(state).is_some_and(|pdf| pdf["fit"] == "width")
    });
    let scrolled =
        |state: &Value| shown_pdf(state).map_or(0, |pdf| pdf["scroll"]["y"].as_u64().unwrap_or(0));
    let wheel = |lines: i64| json!({ "lines": [0, lines], "at": { "row": 5, "column": 10 } });
    // A turn down scrolls the page, on its first page.
    app.call("wheel", Some(wheel(-1)));
    app.wait_for("a scroll", |state| scrolled(state) > 0);
    wait_for_page(&mut app, "P1/2");
    // On past its bottom: the next page; and up past its top: the page before, at its bottom.
    for (lines, page) in [(-10, "P2/2"), (10, "P1/2")] {
        let started = Instant::now();
        while !app.state()["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains(page))
        {
            assert!(started.elapsed() < Duration::from_secs(10), "no {page}");
            app.call("wheel", Some(wheel(lines)));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    app.wait_for("the page before's bottom", |state| scrolled(state) > 0);
}

/// Waits until the list shows and the PDF's window stays selected, the pages all searched.
fn wait_for_list(app: &mut App, matches: &str) {
    let said = format!("Occur search finished with {matches}");
    app.wait_for("the list", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|windows| windows.len() == 2)
            && state["buffer"]["name"] == "texts.pdf"
            && state["echo"] == said.as_str()
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_s_o_lists_the_lines_that_match_and_shows_a_match_in_the_pdf_s_window() {
    let scratch = Scratch::new("pdf-occur");
    let file = scratch.write("texts.pdf", &texts());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("pdf-view-mode", |state| {
        state["buffer"]["read_only"] == "pdf"
    });
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_page(&mut app, "P1/3");

    // `M-s o` lists the two lines with `word`, in another window, the PDF's staying selected.
    app.send_keys("M-s o");
    wait_for_prompt(&mut app, "List lines matching regexp: ");
    app.send_keys("w o r d RET");
    wait_for_list(&mut app, "2 matches");
    app.send_keys("C-x o");
    let state = app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*PDF-Occur*"
    });
    let rows = &state["text"]["rows"];
    assert_eq!(rows[0], "2 matches in document `texts.pdf`");
    assert_eq!(rows[1], "2: a word here");
    assert_eq!(rows[2], "3: another word");
    // The list's matches are highlighted too: the page's mark is counted past them.
    let unmarked = tinted(&app.screenshot());

    // `RET` on the second shows its page, its match marked, and selects the PDF's window.
    app.send_keys("n n RET");
    wait_for_page(&mut app, "P3/3");
    app.wait_for("the PDF selected", |state| {
        state["buffer"]["name"] == "texts.pdf"
    });
    let started = Instant::now();
    while tinted(&app.screenshot()) < unmarked + 200 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the match was not marked"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // `C-o` on the first shows its page and stays in the list; `q` deletes the list's window,
    // which `M-s o` split off.
    // The modeline is the list's, selected: the page is the PDF's state's, from 1.
    app.send_keys("C-x o p C-o");
    app.wait_for("the second page, the list still selected", |state| {
        state["buffer"]["name"] == "*PDF-Occur*"
            && shown_pdf(state).is_some_and(|pdf| pdf["page"] == 2)
    });
    app.send_keys("q");
    app.wait_for("one window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|windows| windows.len() == 1)
            && state["buffer"]["name"] == "texts.pdf"
    });

    // The prompt offers the last pattern, which `RET` takes.
    app.send_keys("M-s o");
    wait_for_prompt(&mut app, "List lines matching regexp (default word): ");
    app.send_keys("RET");
    wait_for_list(&mut app, "2 matches");
    app.send_keys("C-x o q");
    app.wait_for("one window again", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|windows| windows.len() == 1)
    });

    // In a search's prompt, `M-s o` ends the search where it is and lists its string.
    app.send_keys("C-s");
    wait_for_prompt(&mut app, "I-search: ");
    app.send_keys("a n o t h e r");
    wait_for_page(&mut app, "P3/3");
    wait_for_match(&mut app, 1);
    app.send_keys("M-s o");
    wait_for_list(&mut app, "1 match");
    let state = wait_for_page(&mut app, "P3/3");
    assert!(shown_pdf(&state).unwrap()["search"].is_null());
}

/// White, which a page of the recolour's flow is all of.
const WHITE: [u8; 3] = [255, 255, 255];

/// What white paper shows as in midnight mode: pdf-tools' midnight background, `#002b36`.
const MIDNIGHT_PAPER: [u8; 3] = [0x00, 0x2b, 0x36];

/// Waits until the modeline follows its mode with `lighter`, or with none, and state names
/// `recolour`, and gives the state.
fn wait_for_recolour(app: &mut App, lighter: &str, recolour: &Value) -> Value {
    let what = format!("P1/1  PDFView{lighter}");
    app.wait_for(&what, |state| {
        let after = (state["modeline"].as_str())
            .and_then(|modeline| modeline.split("P1/1  PDFView").nth(1))
            .map(|rest| rest.split("  ").next().unwrap_or_default().trim_end());
        shown_pdf(state).is_some_and(|pdf| pdf["recolour"] == *recolour) && after == Some(lighter)
    })
}

/// Waits until `enough` holds of how many of the screenshot's pixels are `colour`, and gives
/// it.
fn wait_for_count(app: &mut App, colour: [u8; 3], enough: impl Fn(usize) -> bool) -> Png {
    let started = Instant::now();
    loop {
        let shot = app.screenshot();
        if enough(count(&shot, colour)) {
            return shot;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{colour:?}: {} pixels",
            count(&shot, colour)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_c_c_r_m_and_t_colour_the_page_again_and_off() {
    let scratch = Scratch::new("pdfs");
    let file = scratch.write("white.pdf", &pdf((200, 100), &["1 1 1"]));
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    if !cfg!(target_os = "macos") {
        return;
    }
    wait_for_recolour(&mut app, "", &Value::Null);
    // The page is white; a light theme's background may count as white too.
    let white = count(&wait_for_colour(&mut app, WHITE, &[MIDNIGHT_PAPER]), WHITE);

    // Midnight: the white paper takes pdf-tools' midnight background.
    app.send_keys("C-c C-r m");
    wait_for_recolour(&mut app, " Mid", &json!("midnight"));
    wait_for_count(&mut app, MIDNIGHT_PAPER, |pixels| pixels > 1000);

    // Themed takes its place: the paper takes the theme's background, not midnight's.
    app.send_keys("C-c C-r t");
    wait_for_recolour(&mut app, " Thm", &json!("themed"));
    wait_for_count(&mut app, MIDNIGHT_PAPER, |pixels| pixels == 0);

    // Its own key turns it off: the page is white again.
    app.send_keys("C-c C-r t");
    wait_for_recolour(&mut app, "", &Value::Null);
    wait_for_count(&mut app, WHITE, |pixels| pixels >= white * 9 / 10);
}
