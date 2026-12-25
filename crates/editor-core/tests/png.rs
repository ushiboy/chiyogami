#![cfg(test)]

use editor_core::{Command, Edit, Editor, EditorError, LayerEdit, Project, cel_to_png};

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a readable PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a bounded image")];
    let frame = reader.next_frame(&mut rgba).expect("one frame");
    assert_eq!(frame.color_type, png::ColorType::Rgba, "the PNG stores RGBA samples");
    assert_eq!(frame.bit_depth, png::BitDepth::Eight, "each channel occupies eight bits");
    rgba.truncate(frame.buffer_size());
    (frame.width, frame.height, rgba)
}

#[test]
fn exporting_an_edited_project_preserves_image_size_colours_and_transparency() {
    let palette = [[1, 2, 3, 0], [40, 50, 60, 255], [70, 80, 90, 128]];
    let mut editor = Editor::new(Project::new("Star", 3, 2, &palette).expect("a 3x2 image"));
    editor.apply(Edit::Draw(0, &[Command::point((2, 0), 2), Command::point((0, 1), 1)])).expect("edit both rows");

    let png = editor.project().to_png().expect("the edited project encodes");

    assert_eq!(
        decode(&png),
        (3, 2, [[1, 2, 3, 0], [1, 2, 3, 0], [70, 80, 90, 128], [40, 50, 60, 255], [1, 2, 3, 0], [1, 2, 3, 0]].concat()),
        "the PNG preserves the two edited rows including RGB under full transparency",
    );
}

#[test]
fn raw_png_keeps_an_opaque_palette_entry_zero() {
    let png = cel_to_png(1, &[0], &[[1, 2, 3, 255]]).expect("an opaque first entry is valid in a raw cel");
    assert_eq!(decode(&png), (1, 1, vec![1, 2, 3, 255]), "the supplied alpha is preserved");
}

#[test]
fn a_cel_becomes_an_rgba_png_of_its_width_and_rows() {
    let palette = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];
    let png = cel_to_png(3, &[2, 0, 1, 1, 2, 0], &palette).expect("a 3x2 cel encodes");

    assert_eq!(
        decode(&png),
        (3, 2, [[0xaa, 0xbb, 0xcc, 0x80], [0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80], [0, 0, 0, 0]].concat()),
        "the PNG is 3 wide and 2 high and holds the palette colours row by row",
    );
}

#[test]
fn req_007_exports_the_visible_layers_in_stacking_order() {
    let palette = [[0; 4], [0, 0, 255, 128], [255, 0, 0, 128]];
    let mut editor = Editor::new(Project::new("Overlap", 1, 1, &palette).expect("one pixel"));
    editor.apply(Edit::Draw(0, &[Command::point((0, 0), 1)])).expect("blue");
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add layer");
    editor.apply(Edit::Draw(1, &[Command::point((0, 0), 2)])).expect("red");
    assert_eq!(decode(&editor.project().to_png().expect("export")), (1, 1, vec![170, 0, 85, 192]), "red over blue");
    editor.apply(Edit::Layer(1, LayerEdit::Reorder(0))).expect("move red below blue");
    assert_eq!(decode(&editor.project().to_png().expect("export")), (1, 1, vec![85, 0, 170, 192]), "blue over red");
}

#[test]
fn req_007_picks_the_top_visible_nontransparent_index_even_when_locked() {
    let palette = [[1, 2, 3, 0], [0, 0, 255, 255], [255, 0, 0, 1], [99, 88, 77, 0]];
    let mut editor = Editor::new(Project::new("Pick", 2, 2, &palette).expect("four pixels"));
    editor.apply(Edit::Draw(0, &[Command::fill((0, 0), 1)])).expect("blue");
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add");
    editor.apply(Edit::Draw(1, &[Command::point((0, 1), 2), Command::point((1, 1), 3)])).expect("two alpha values");
    editor.apply(Edit::Layer(1, LayerEdit::Locked(true))).expect("lock");
    assert_eq!(editor.project().pick((0, 1)), Ok(2), "even alpha one counts");
    assert_eq!(editor.project().pick((1, 1)), Ok(1), "skip transparent nonzero indices");
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide blue");
    assert_eq!(editor.project().pick((1, 1)), Ok(0), "all transparent");
    editor.apply(Edit::Layer(1, LayerEdit::Visible(false))).expect("hide red");
    assert_eq!(editor.project().pick((0, 1)), Ok(0), "all hidden");
    for point in [(2, 0), (1, 2), (u32::MAX, u32::MAX)] {
        assert_eq!(editor.project().pick(point), Err(EditorError::OutsideImage), "reject {point:?} before indexing");
    }
}

#[test]
fn req_007_rounds_every_stage_before_compositing_the_next_layer() {
    let palette = [[0; 4], [0, 0, 0, 255], [1, 0, 0, 128], [0, 0, 0, 127], [255; 4]];
    let mut editor = Editor::new(Project::new("Rounding", 2, 1, &palette).expect("two pixels"));
    for layer in 0..3 {
        if layer > 0 {
            editor.apply(Edit::Layer(layer - 1, LayerEdit::AddAbove)).expect("stack");
        }
        editor.apply(Edit::Draw(layer, &[Command::fill((0, 0), layer as u8 + 1)])).expect("fill");
    }
    editor.apply(Edit::Draw(2, &[Command::point((1, 0), 4)])).expect("opaque white");
    assert_eq!(
        decode(&editor.project().to_png().expect("export")),
        (2, 1, vec![1, 0, 0, 255, 255, 255, 255, 255]),
        "red rounds up to one twice and white replaces the lower layers"
    );
}

#[test]
fn req_007_preserves_the_lowest_visible_transparent_rgb_until_all_layers_are_hidden() {
    let palette = [[1, 2, 3, 0], [4, 5, 6, 0], [255; 4]];
    let mut editor = Editor::new(Project::new("Transparency", 1, 1, &palette).expect("one pixel"));
    editor.apply(Edit::Draw(0, &[Command::point((0, 0), 2)])).expect("white");
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide white");
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("middle");
    editor.apply(Edit::Draw(1, &[Command::point((0, 0), 1)])).expect("transparent color");
    editor.apply(Edit::Layer(1, LayerEdit::AddAbove)).expect("transparent top layer");
    for layer in [2, 1] {
        assert_eq!(decode(&editor.project().to_png().expect("export")).2, [4, 5, 6, 0], "keep the middle layer's RGB");
        editor.apply(Edit::Layer(layer, LayerEdit::Visible(false))).expect("hide");
    }
    assert_eq!(decode(&editor.project().to_png().expect("export")).2, [0; 4], "no visible layers");
}
