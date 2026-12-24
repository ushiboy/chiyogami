#![cfg(test)]

use editor_core::{Command, Edit, Editor, Project, cel_to_png};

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
