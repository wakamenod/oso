//! Tests of the peeks' shaped rows (ADR 0263): a peek builds with rows of its own, so the
//! window's next frame shapes nothing again, and a peek that fills the shared atlas leaves the
//! window's next frame drawn from the cleared one.
//!
//! Must not depend on: `capture`, `paint` or a font backend; a fake text system shapes.

use oso_core::buffer::Buffer;

use crate::pane::Pane;
use crate::scene::Scene;
use crate::scene::tests::{FakeAtlas, LIMITS, build, pane, rect, theme, view};

/// A window of `buffer`'s text, 4 rows of 20 columns, as pane 0.
fn window(buffer: &Buffer) -> [Pane<'static>; 1] {
    [pane(0, rect(0, 0, 4, 20), 0, view(buffer))]
}

/// A peek of `buffer`'s text, 3 rows of 10 columns, as pane `id`.
fn peek(buffer: &Buffer, id: u32) -> [Pane<'static>; 1] {
    [pane(id, rect(0, 0, 3, 10), 0, view(buffer))]
}

/// Builds `panes` as a peek, with the peeks' rows, and gives back the rows it shaped.
fn build_peek(scene: &mut Scene, panes: &[Pane<'_>], atlas: &mut FakeAtlas) -> Vec<String> {
    scene.swap_rows();
    let system = build(scene, panes, atlas);
    scene.swap_rows();
    system.shaped
}

fn buffers() -> (Buffer, Buffer) {
    (
        Buffer::from_text("shown", "one\ntwo\nthree\nfour"),
        Buffer::from_text("peeked", "alpha\nbeta\ngamma"),
    )
}

#[test]
fn the_window_shapes_nothing_again_after_a_peek() {
    let (shown, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    let first = build(&mut scene, &window(&shown), &mut atlas);
    assert_eq!(first.shaped.len(), 4);
    let quads = scene.quads().len();

    // The peek's pane has the window's id: the caches are apart all the same.
    let shaped = build_peek(&mut scene, &peek(&peeked, 0), &mut atlas);
    assert_eq!(shaped, ["alpha", "beta", "gamma"]);

    let before = scene.shaped_count();
    let again = build(&mut scene, &window(&shown), &mut atlas);
    assert!(again.shaped.is_empty(), "{:?}", again.shaped);
    assert_eq!(scene.shaped_count(), before);
    assert_eq!(scene.quads().len(), quads);
}

#[test]
fn a_peek_keeps_its_rows_for_the_next_peek() {
    let (shown, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &window(&shown), &mut atlas);
    build_peek(&mut scene, &peek(&peeked, 7), &mut atlas);
    build(&mut scene, &window(&shown), &mut atlas);
    assert!(build_peek(&mut scene, &peek(&peeked, 7), &mut atlas).is_empty());
}

#[test]
fn the_peeks_rows_are_kept_for_the_last_peeks_panes_only() {
    let (_, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build_peek(&mut scene, &peek(&peeked, 7), &mut atlas);
    build_peek(&mut scene, &peek(&peeked, 8), &mut atlas);
    assert_eq!(scene.shaping.peek_rows.len(), 1);
    // Pane 7 left the last peek, and its rows with it, to the store of rows shown before
    // (ADR 0274), which gives them back unshaped.
    assert!(build_peek(&mut scene, &peek(&peeked, 7), &mut atlas).is_empty());
    assert_eq!(scene.row_work().restored, 3);
    assert!(
        scene.shaping.rows.is_empty(),
        "the window's rows had none of it"
    );
}

#[test]
fn a_font_change_drops_the_peeks_rows_too() {
    let (shown, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &window(&shown), &mut atlas);
    build_peek(&mut scene, &peek(&peeked, 7), &mut atlas);
    scene.invalidate();
    assert_eq!(
        build_peek(&mut scene, &peek(&peeked, 7), &mut atlas).len(),
        3
    );
    assert_eq!(
        build(&mut scene, &window(&shown), &mut atlas).shaped.len(),
        4
    );
}

#[test]
fn a_peek_that_fills_the_atlas_leaves_the_windows_next_frame_drawn_from_the_cleared_one() {
    let (shown, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    build(&mut scene, &window(&shown), &mut atlas);
    let quads = scene.quads().len();
    assert!(quads > 0);
    assert!(scene.quads().iter().all(|quad| quad.uv()[0] == 0.0));

    // The atlas fills while the peek is built: it is cleared, and the peek built again.
    atlas.full_after = Some(atlas.looked_up.len() + 4);
    build_peek(&mut scene, &peek(&peeked, 0), &mut atlas);
    assert_eq!(atlas.generation, 1, "the peek cleared the atlas");

    let again = build(&mut scene, &window(&shown), &mut atlas);
    assert!(again.shaped.is_empty(), "{:?}", again.shaped);
    assert_eq!(scene.quads().len(), quads, "every glyph is drawn");
    for quad in scene.quads() {
        assert_eq!(quad.uv()[0], 1.0, "a glyph from before the clearing");
    }
}

/// A pane gone lets its rows go to the store of rows shown before, which a font change empties
/// (ADR 0274).
#[test]
fn a_pane_gone_keeps_its_rows_in_the_store_until_the_font_changes() {
    let (shown, peeked) = buffers();
    let (mut scene, mut atlas) = (Scene::new(LIMITS, theme()), FakeAtlas::default());
    let away = [pane(1, rect(0, 0, 3, 10), 0, view(&peeked))];
    build(&mut scene, &window(&shown), &mut atlas);
    build(&mut scene, &away, &mut atlas);
    let back = build(&mut scene, &window(&shown), &mut atlas);
    assert!(back.shaped.is_empty(), "{:?}", back.shaped);
    assert_eq!(scene.row_work().restored, 4);
    build(&mut scene, &away, &mut atlas);
    scene.invalidate();
    assert_eq!(
        build(&mut scene, &window(&shown), &mut atlas).shaped.len(),
        4
    );
    assert_eq!(scene.row_work().restored, 0);
}
