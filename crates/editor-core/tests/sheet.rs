#![cfg(test)]

#[path = "common/png.rs"]
mod picture;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, Command, Edit, Editor, EditorError, FrameEdit, LayerEdit, NewFrame, Project, RangeEdit, SheetLayout};
use picture::decode;
use serde_json::{Value, json};

const CLEAR: [u8; 4] = [0; 4];
const BLUE: [u8; 4] = [0, 0, 255, 128];
const RED: [u8; 4] = [255, 0, 0, 128];
const RED_OVER_BLUE: [u8; 4] = [170, 0, 85, 192];

fn frames(width: u32, height: u32, count: usize) -> Editor {
    let mut editor = Editor::new(project::project_with_image("Walk", width, height, &[CLEAR, BLUE, RED]));
    for frame in 1..count {
        editor.apply(0, Edit::Frame(frame - 1, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("another frame");
    }
    editor
}

fn paint(editor: &mut Editor, frame: usize, layer: usize, pixels: &[(u32, u32, u8)]) {
    for &(x, y, color) in pixels {
        editor.apply(0, Edit::Draw(CelPosition { frame, layer }, &[Command::point((x, y), color)])).expect("a pixel");
    }
}

fn sheet(project: &Project, columns: Option<u32>) -> ((u32, u32, Vec<[u8; 4]>), Value) {
    let sheet = project.images()[0].sheet(columns).expect("a sheet");
    let json = sheet.to_json("walk.png").expect("coordinates");
    (decode(&sheet.to_png().expect("a PNG")), serde_json::from_str(&json).expect("JSON"))
}

fn number(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a number")).expect("a small number")
}

fn size(project: &Project, columns: Option<u32>) -> Result<[usize; 2], EditorError> {
    let sheet = project.images()[0].sheet(columns).map_err(|rejection| rejection.error)?;
    let json: Value = serde_json::from_str(&sheet.to_json("walk.png").expect("coordinates")).expect("JSON");
    Ok([number(&json["meta"]["size"]["w"]), number(&json["meta"]["size"]["h"])])
}

#[test]
fn req_018_frames_fill_rows_from_the_top_left_without_gaps_and_the_unused_cell_is_transparent() {
    let mut editor = frames(2, 1, 3);
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a second layer");
    editor.apply(0, Edit::Layer(1, LayerEdit::AddAbove { id: None, name: None })).expect("a third layer");
    paint(&mut editor, 0, 0, &[(0, 0, 1)]);
    paint(&mut editor, 1, 0, &[(1, 0, 1)]);
    paint(&mut editor, 1, 1, &[(1, 0, 2)]);
    paint(&mut editor, 2, 1, &[(0, 0, 2)]);
    paint(&mut editor, 2, 2, &[(1, 0, 1)]);
    editor.apply(0, Edit::Layer(2, LayerEdit::Visible(false))).expect("hide the third layer");
    let (picture, json) = sheet(editor.project(), Some(2));
    assert_eq!(picture, (4, 2, vec![BLUE, CLEAR, CLEAR, RED_OVER_BLUE, RED, CLEAR, CLEAR, CLEAR]), "two frames above, one below");
    let corners: Vec<_> = json["frames"].as_array().expect("frames").iter().map(|frame| [&frame["frame"]["x"], &frame["frame"]["y"]].map(number)).collect();
    assert_eq!(corners, [[0, 0], [2, 0], [0, 1]]);
}

#[test]
fn req_018_the_coordinates_follow_the_array_form_of_aseprite() {
    let mut editor = frames(16, 8, 2);
    editor.apply(0, Edit::Frame(0, FrameEdit::Duration { through: 0, duration_ms: 120 })).expect("a time");
    editor.apply(0, Edit::Frame(1, FrameEdit::Duration { through: 1, duration_ms: 80 })).expect("a time");
    let ids: Vec<_> = editor.project().images()[0].frame_ids().collect();
    editor.apply(0, Edit::Range(0, RangeEdit::Set { name: "down", from: ids[0], to: ids[1] })).expect("a range");
    editor.apply(0, Edit::Range(1, RangeEdit::Set { name: "stand", from: ids[1], to: ids[1] })).expect("a range");
    let json = editor.project().images()[0].sheet(None).expect("a sheet").to_json("walk.png").expect("coordinates");
    let expected = concat!(
        r#"{"frames":["#,
        r#"{"filename":"0","frame":{"x":0,"y":0,"w":16,"h":8},"rotated":false,"trimmed":false,"spriteSourceSize":{"x":0,"y":0,"w":16,"h":8},"sourceSize":{"w":16,"h":8},"duration":120},"#,
        r#"{"filename":"1","frame":{"x":16,"y":0,"w":16,"h":8},"rotated":false,"trimmed":false,"spriteSourceSize":{"x":0,"y":0,"w":16,"h":8},"sourceSize":{"w":16,"h":8},"duration":80}"#,
        r#"],"meta":{"image":"walk.png","format":"RGBA8888","size":{"w":32,"h":8},"scale":"1","#,
        r#""frameTags":[{"name":"down","from":0,"to":1,"direction":"forward"},{"name":"stand","from":1,"to":1,"direction":"forward"}]}}"#
    );
    assert_eq!(json, expected);
}

#[test]
fn req_018_cutting_the_png_by_the_coordinates_gives_every_frame_back() {
    let mut editor = frames(3, 2, 7);
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a second layer");
    for frame in 0..7 {
        let bits = frame as u32 + 1;
        let pixels =
            |shift: u32, color| (0..6).filter(move |bit| (bits * 37 + shift) >> bit & 1 == 1).map(move |bit| (bit % 3, bit / 3, color)).collect::<Vec<_>>();
        paint(&mut editor, frame, 0, &pixels(0, 1));
        paint(&mut editor, frame, 1, &pixels(11, 2));
        editor.apply(0, Edit::Frame(frame, FrameEdit::Duration { through: frame, duration_ms: 10 * bits })).expect("a time");
    }
    let project = editor.project();
    let expected: Vec<_> = (0..7).map(|frame| project.images()[0].rgba(frame).expect("a frame").as_chunks().0.to_vec()).collect();
    for columns in (1..=7).map(Some).chain([None]) {
        let ((width, height, pixels), json) = sheet(project, columns);
        assert_eq!([&json["meta"]["size"]["w"], &json["meta"]["size"]["h"]].map(number), [width as usize, height as usize], "{columns:?}");
        let mut unused = vec![true; pixels.len()];
        let entries = json["frames"].as_array().expect("frames");
        let cut: Vec<Vec<_>> = entries
            .iter()
            .map(|entry| {
                let [x, y, w, h] = ["x", "y", "w", "h"].map(|side| number(&entry["frame"][side]));
                let cells = (y..y + h).flat_map(|row| (x..x + w).map(move |column| row * width as usize + column));
                cells
                    .map(|at| (std::mem::take(&mut unused[at]), pixels[at]))
                    .inspect(|&(is_free, _)| assert!(is_free, "no overlap"))
                    .map(|(_, pixel)| pixel)
                    .collect()
            })
            .collect();
        assert_eq!(cut, expected, "{columns:?}");
        assert_eq!(entries.iter().map(|entry| number(&entry["duration"])).collect::<Vec<_>>(), [10, 20, 30, 40, 50, 60, 70]);
        assert!(pixels.iter().zip(unused).all(|(pixel, is_unused)| !is_unused || *pixel == CLEAR), "the rest is transparent: {columns:?}");
    }
}

#[test]
fn req_018_a_project_of_one_frame_makes_a_sheet_of_that_frame() {
    let mut editor = frames(2, 2, 1);
    paint(&mut editor, 0, 0, &[(1, 0, 2)]);
    for columns in [None, Some(1)] {
        let (picture, json) = sheet(editor.project(), columns);
        assert_eq!(picture, (2, 2, vec![CLEAR, RED, CLEAR, CLEAR]));
        assert_eq!((json["frames"].as_array().map(Vec::len), &json["meta"]["frameTags"]), (Some(1), &json!([])));
    }
}

#[test]
fn req_018_names_with_quotes_controls_and_japanese_stay_the_same_in_the_json() {
    let name = "歩く \"left\" \\ \u{1}\n\u{7f}\u{9b}";
    let mut editor = frames(1, 1, 1);
    let frame = editor.project().images()[0].frame_ids().next().expect("a frame");
    editor.apply(0, Edit::Range(0, RangeEdit::Set { name, from: frame, to: frame })).expect("a range");
    let json = editor.project().images()[0].sheet(None).expect("a sheet").to_json("歩\"\u{2}.png").expect("coordinates");
    let json: Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!((json["meta"]["frameTags"][0]["name"].as_str(), json["meta"]["image"].as_str()), (Some(name), Some("歩\"\u{2}.png")));
}

#[test]
fn req_018_the_number_of_columns_is_from_one_to_the_number_of_frames() {
    let editor = frames(2, 3, 5);
    assert_eq!([1, 2, 5].map(|columns| size(editor.project(), Some(columns)).expect("a sheet")), [[2, 15], [4, 9], [10, 3]]);
    for columns in [0, 6, u32::MAX] {
        let refused = editor.project().images()[0].sheet(Some(columns)).err().expect("a refusal");
        assert_eq!(refused.error, EditorError::InvalidInput);
        assert!(refused.message.contains("from 1 to 5"), "{}", refused.message);
    }
}

#[test]
fn req_018_without_columns_one_row_is_used_until_it_no_longer_fits() {
    for (width, height, count, expected) in [
        (1024, 1, 4, [4096, 1]),
        (1024, 1, 5, [4096, 2]),
        (1023, 1, 5, [4092, 2]),
        (16, 1, 256, [4096, 1]),
        (17, 1, 256, [4080, 2]),
        (1024, 1024, 7, [4096, 2048]),
        (1024, 683, 9, [4096, 2049]),
        (900, 900, 10, [3600, 2700]),
        (824, 856, 10, [3296, 2568]),
        (1, 1024, 4, [4, 1024]),
    ] {
        assert_eq!(size(frames(width, height, count).project(), None), Ok(expected), "{count} frames of {width}x{height}");
    }
}

#[test]
fn req_018_columns_that_do_not_fit_are_refused_with_a_number_that_does() {
    assert_eq!(size(frames(1, 1024, 4).project(), Some(1)), Ok([1, 4096]), "exactly as high as allowed");
    assert_eq!(size(frames(1024, 1, 4).project(), Some(4)), Ok([4096, 1]), "exactly as wide as allowed");
    for (width, height, count, columns, size, fitting) in
        [(1, 1024, 5, 1, "1x5120", "5 columns"), (1024, 1, 5, 5, "5120x1", "4 columns"), (1024, 683, 9, 9, "9216x683", "4 columns")]
    {
        let editor = frames(width, height, count);
        let refused = editor.project().images()[0].sheet(Some(columns)).err().expect("a refusal");
        assert_eq!(refused.error, EditorError::ResourceLimit);
        for part in [size, "4096", fitting] {
            assert!(refused.message.contains(part), "{part}: {}", refused.message);
        }
    }
}

#[test]
fn req_018_the_arrangement_and_its_pixels_can_be_read_before_encoding() {
    let mut editor = frames(2, 3, 5);
    paint(&mut editor, 4, 0, &[(1, 2, 2)]);
    for (choice, columns, rows, width, height) in [(None, 5, 1, 10, 3), (Some(2), 2, 3, 4, 9), (Some(1), 1, 5, 2, 15)] {
        let sheet = editor.project().images()[0].sheet(choice).expect("a sheet");
        assert_eq!(sheet.layout(), SheetLayout { width, height, columns, rows, frame_count: 5 }, "{choice:?}");
        let picture = decode(&sheet.to_png().expect("a PNG"));
        assert_eq!((picture.0, picture.1, picture.2.as_flattened()), (width, height, sheet.rgba().expect("pixels").as_slice()), "{choice:?}");
    }
}
