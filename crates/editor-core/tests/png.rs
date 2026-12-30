#![cfg(test)]

#[path = "common/png.rs"]
mod picture;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, Command, Edit, Editor, EditorError, LayerEdit};
use picture::decode;

#[test]
fn exporting_an_edited_project_preserves_image_size_colours_and_transparency() {
    let palette = [[1, 2, 3, 0], [40, 50, 60, 255], [70, 80, 90, 128]];
    let mut editor = Editor::new(project::project_with_image("Star", 3, 2, &palette));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((2, 0), 2), Command::point((0, 1), 1)])).expect("edit both rows");

    let png = editor.project().images()[0].to_png(0).expect("the edited project encodes");

    assert_eq!(
        decode(&png),
        (3, 2, vec![[1, 2, 3, 0], [1, 2, 3, 0], [70, 80, 90, 128], [40, 50, 60, 255], [1, 2, 3, 0], [1, 2, 3, 0]]),
        "the PNG preserves the two edited rows including RGB under full transparency",
    );
}

#[test]
fn req_007_exports_the_visible_layers_in_stacking_order() {
    let palette = [[0; 4], [0, 0, 255, 128], [255, 0, 0, 128]];
    let mut editor = Editor::new(project::project_with_image("Overlap", 1, 1, &palette));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("blue");
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add layer");
    editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 2)])).expect("red");
    assert_eq!(decode(&editor.project().images()[0].to_png(0).expect("export")), (1, 1, vec![[170, 0, 85, 192]]), "red over blue");
    editor.apply(0, Edit::Layer(1, LayerEdit::Reorder(0))).expect("move red below blue");
    assert_eq!(decode(&editor.project().images()[0].to_png(0).expect("export")), (1, 1, vec![[85, 0, 170, 192]]), "blue over red");
}

#[test]
fn req_007_picks_the_top_visible_nontransparent_index_even_when_locked() {
    let palette = [[1, 2, 3, 0], [0, 0, 255, 255], [255, 0, 0, 1], [99, 88, 77, 0]];
    let mut editor = Editor::new(project::project_with_image("Pick", 2, 2, &palette));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 1)])).expect("blue");
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add");
    editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 1), 2), Command::point((1, 1), 3)])).expect("two alpha values");
    editor.apply(0, Edit::Layer(1, LayerEdit::Locked(true))).expect("lock");
    assert_eq!(editor.project().images()[0].pick(0, (0, 1)), Ok(2), "even alpha one counts");
    assert_eq!(editor.project().images()[0].pick(0, (1, 1)), Ok(1), "skip transparent nonzero indices");
    editor.apply(0, Edit::Layer(0, LayerEdit::Visible(false))).expect("hide blue");
    assert_eq!(editor.project().images()[0].pick(0, (1, 1)), Ok(0), "all transparent");
    editor.apply(0, Edit::Layer(1, LayerEdit::Visible(false))).expect("hide red");
    assert_eq!(editor.project().images()[0].pick(0, (0, 1)), Ok(0), "all hidden");
    for point in [(2, 0), (1, 2), (u32::MAX, u32::MAX)] {
        assert_eq!(editor.project().images()[0].pick(0, point), Err(EditorError::OutsideImage), "reject {point:?} before indexing");
    }
}

#[test]
fn req_007_rounds_every_stage_before_compositing_the_next_layer() {
    let palette = [[0; 4], [0, 0, 0, 255], [1, 0, 0, 128], [0, 0, 0, 127], [255; 4]];
    let mut editor = Editor::new(project::project_with_image("Rounding", 2, 1, &palette));
    for layer in 0..3 {
        if layer > 0 {
            editor.apply(0, Edit::Layer(layer - 1, LayerEdit::AddAbove { id: None, name: None })).expect("stack");
        }
        editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer }, &[Command::fill((0, 0), layer as u8 + 1)])).expect("fill");
    }
    editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 2 }, &[Command::point((1, 0), 4)])).expect("opaque white");
    assert_eq!(
        decode(&editor.project().images()[0].to_png(0).expect("export")),
        (2, 1, vec![[1, 0, 0, 255], [255; 4]]),
        "red rounds up to one twice and white replaces the lower layers"
    );
}

#[test]
fn req_007_preserves_the_lowest_visible_transparent_rgb_until_all_layers_are_hidden() {
    let palette = [[1, 2, 3, 0], [4, 5, 6, 0], [255; 4]];
    let mut editor = Editor::new(project::project_with_image("Transparency", 1, 1, &palette));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 2)])).expect("white");
    editor.apply(0, Edit::Layer(0, LayerEdit::Visible(false))).expect("hide white");
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("middle");
    editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 1)])).expect("transparent color");
    editor.apply(0, Edit::Layer(1, LayerEdit::AddAbove { id: None, name: None })).expect("transparent top layer");
    for layer in [2, 1] {
        assert_eq!(decode(&editor.project().images()[0].to_png(0).expect("export")).2, [[4, 5, 6, 0]], "keep the middle layer's RGB");
        editor.apply(0, Edit::Layer(layer, LayerEdit::Visible(false))).expect("hide");
    }
    assert_eq!(decode(&editor.project().images()[0].to_png(0).expect("export")).2, [[0; 4]], "no visible layers");
}
