#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/patch.rs"]
mod patching;
#[path = "common/project.rs"]
mod project;

use editor_core::{ChangeSet, Direction, Editor, EditorError, Operation, Read, Reading, Rejection};
use ids::{known_ids, known_project};
use patching::apply_patch;
use serde_json::{Value, json};

const COLORS: [[u8; 4]; 2] = [[0; 4], [255, 0, 0, 255]];
const SECOND: &str =
    r##"{"op":"add_image","name":"Tree","width":3,"height":1,"palette":["#00000000","#00FF00FF"],"id":"image-2","layer_id":"layer-2","frame_id":"frame-2"}"##;

fn one_image() -> Editor {
    Editor::new(known_project(&project::project_with_image("Town", 2, 1, &COLORS)))
}

fn two_images() -> Editor {
    let mut editor = one_image();
    apply(&mut editor, SECOND);
    editor
}

fn two_images_with_an_undo_and_a_redo() -> Editor {
    let mut editor = two_images();
    for color in [1, 0] {
        apply(&mut editor, &format!(r#"{{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":{color}}}"#));
    }
    editor.step(Direction::Undo).expect("leave a redo");
    editor
}

fn answer(editor: &mut Editor, json: &str) -> Result<ChangeSet, Rejection> {
    serde_json::from_str::<Operation>(&known_ids(json)).expect(json).apply(editor)
}

fn apply(editor: &mut Editor, json: &str) -> ChangeSet {
    answer(editor, json).expect(json)
}

fn assert_refused(editor: &mut Editor, json: &str, error: EditorError, reasons: &[&str]) {
    let before = (editor.project().clone(), editor.change_set());
    let rejection = answer(editor, json).expect_err(json);
    assert_eq!(rejection.error, error, "{json}: {}", rejection.message);
    assert_says(&rejection.message, reasons);
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{json} changes nothing");
}

fn assert_says(message: &str, parts: &[&str]) {
    for part in parts {
        assert!(message.contains(&known_ids(part)), "{part} is missing: {message}");
    }
}

fn preview(editor: &Editor, arguments: &str) -> Result<[u32; 2], Rejection> {
    let mut read: Value = serde_json::from_str(&known_ids(arguments)).expect("JSON");
    (read["op"], read["scale"]) = ("preview_image".into(), 1.into());
    match editor.read(serde_json::from_value::<Read>(read).expect("a read"))? {
        Reading::Image { width, frames, .. } => Ok([width, frames.map_or(0, |frames| frames.len() as u32)]),
        other => panic!("a picture, not {other:?}"),
    }
}

#[test]
fn req_012_an_added_image_answers_with_the_ids_to_draw_with_and_a_patch_can_go_on_in_it() {
    let mut editor = one_image();
    let change = apply(&mut editor, SECOND);
    let ids = json!({"image_id": known_ids("image-2"), "layer_id": known_ids("layer-2"), "frame_id": known_ids("frame-2")});
    assert_eq!(serde_json::to_value(change.added).expect("JSON"), ids, "the chosen IDs");
    assert_eq!((change.revision, change.can_undo), (1, false), "one revision and no undo step");
    let random = apply(&mut editor, r##"{"op":"add_image","name":"Moon","width":1,"height":1,"palette":["#00000000"]}"##);
    let moon = &editor.project().images()[2];
    let ids = json!({"image_id": moon.id(), "layer_id": moon.layers()[0].id, "frame_id": moon.frame_ids().next()});
    assert_eq!(serde_json::to_value(random.added).expect("JSON"), ids, "the IDs made up for it");

    let patch = known_ids(&format!(
        r#"{{"operations":[{SECOND},{},{},{}]}}"#,
        r#"{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":1}"#,
        r#"{"op":"rename_image","image":"image-2","name":"Oak"}"#,
        r#"{"op":"delete_image","image":"image-1"}"#
    ));
    let patched = apply_patch(one_image().project().clone(), patch).expect("a valid patch");
    let [oak] = patched.project().images() else { panic!("one image is left") };
    assert_eq!((oak.id(), oak.pixels(editor_core::CelPosition::FIRST)), (editor.project().images()[1].id(), Some(&[1, 1, 1][..])), "drawn in the new image");
    assert!(patched.project().to_json().expect("save").contains(r#""name":"Oak""#), "renamed");
}

#[test]
fn req_012_a_layer_a_frame_or_an_image_decides_which_image_an_edit_changes() {
    for operation in [
        r#"{"op":"set_pixels","layer":"layer-2","x":2,"y":0,"rows":["01"]}"#,
        r#"{"op":"draw_line","frame":"frame-2","layer":"layer-2","from":[0,0],"to":[2,0],"color":1}"#,
        r#"{"op":"draw_rectangle","layer":"layer-2","from":[0,0],"to":[2,0],"color":1}"#,
        r#"{"op":"draw_rectangle","layer":"layer-2","from":[0,0],"to":[2,0],"color":1,"filled":true}"#,
        r#"{"op":"flood_fill","layer":"layer-2","at":[2,0],"color":1}"#,
        r#"{"op":"add_frame","after":"frame-2"}"#,
        r#"{"op":"update_frame","frame":"frame-2","change":{"duration_ms":80}}"#,
        r#"{"op":"set_range","name":"walk","from":"frame-2","to":"frame-2"}"#,
        r#"{"op":"add_layer","above":"layer-2"}"#,
        r#"{"op":"update_layer","layer":"layer-2","change":{"name":"Leaves"}}"#,
        r##"{"op":"set_color","image":"image-2","index":1,"rgba":"#0000FFFF"}"##,
        r##"{"op":"add_color","image":"image-2","rgba":"#0000FFFF"}"##,
        r#"{"op":"delete_color","image":"image-2","index":1}"#,
        r#"{"op":"rename_image","image":"image-2","name":"Oak"}"#,
    ] {
        let mut editor = two_images();
        let before = editor.project().clone();
        apply(&mut editor, operation);
        assert_eq!(editor.project().images()[0], before.images()[0], "{operation} leaves the first image");
        assert_ne!(editor.project().images()[1], before.images()[1], "{operation} changes the second one");
    }
    let mut editor = two_images();
    for image in ["1", "2"] {
        apply(&mut editor, &format!(r#"{{"op":"set_range","name":"walk","from":"frame-{image}","to":"frame-{image}"}}"#));
    }
    apply(&mut editor, r#"{"op":"delete_range","image":"image-2","name":"walk"}"#);
    let counts: Vec<_> = editor.project().images().iter().map(|image| image.ranges().len()).collect();
    assert_eq!(counts, [1, 0], "a name can be used in both images");
}

#[test]
fn req_012_ids_of_different_images_in_one_call_are_refused_and_named() {
    let mut editor = two_images_with_an_undo_and_a_redo();
    for (operation, reasons) in [
        (r#"{"op":"flood_fill","frame":"frame-1","layer":"layer-2","at":[0,0],"color":1}"#, ["\"frame-1\"", "\"image-1\"", "\"image-2\"", "get_project"]),
        (r#"{"op":"set_range","name":"walk","from":"frame-1","to":"frame-2"}"#, ["\"frame-2\"", "\"image-2\"", "\"image-1\"", "get_project"]),
    ] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &reasons);
    }
    for (operation, reason) in [
        (r#"{"op":"flood_fill","frame":"layer-9","layer":"layer-2","at":[0,0],"color":1}"#, "no frame has the ID \"layer-9\""),
        (r#"{"op":"delete_layer","layer":"layer-9"}"#, "no layer has the ID \"layer-9\""),
        (r##"{"op":"add_color","image":"layer-9","rgba":"#0000FFFF"}"##, "no image has the ID \"layer-9\""),
        (r#"{"op":"delete_image","image":"layer-9"}"#, "no image has the ID \"layer-9\""),
        (r#"{"op":"delete_range","image":"image-2","name":"walk"}"#, "no range"),
    ] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &[reason, "get_project", "validate"]);
    }
}

#[test]
fn req_012_an_omitted_image_or_frame_is_refused_when_there_are_several_with_what_to_pass() {
    let mut editor = two_images_with_an_undo_and_a_redo();
    for operation in
        [r##"{"op":"set_color","index":1,"rgba":"#0000FFFF"}"##, r##"{"op":"add_color","rgba":"#0000FFFF"}"##, r#"{"op":"delete_range","name":"walk"}"#]
    {
        assert_refused(&mut editor, operation, EditorError::InvalidInput, &["2 images", "pass image", "get_project", "validate"]);
    }
    apply(&mut editor, r#"{"op":"add_frame","after":"frame-2","id":"frame-3"}"#);
    let fill = |layer: &str| format!(r#"{{"op":"flood_fill","layer":"{layer}","at":[0,0],"color":1}}"#);
    assert_refused(&mut editor, &fill("layer-2"), EditorError::InvalidInput, &["2 frames", "pass frame", "get_project", "validate"]);
    apply(&mut editor, &fill("layer-1"));
}

#[test]
fn req_016_a_preview_takes_the_image_the_frame_or_both_as_long_as_they_fit() {
    let mut editor = two_images();
    assert_eq!(preview(&editor, r#"{"image":"image-1"}"#), Ok([2, 0]), "the only frame of an image");
    assert_eq!(preview(&editor, r#"{"frame":"frame-2"}"#), Ok([3, 0]), "the image of a frame");
    assert_eq!(preview(&editor, r#"{"image":"image-2","frame":"frame-2"}"#), Ok([3, 0]), "both");
    apply(&mut editor, r#"{"op":"add_frame","after":"frame-2","id":"frame-3"}"#);
    assert_eq!(preview(&editor, r#"{"image":"image-2","frame":"all"}"#), Ok([3, 2]), "every frame of one image");
    let refused = |arguments: &str, error: EditorError, reasons: &[&str]| {
        let rejection = preview(&editor, arguments).expect_err(arguments);
        assert_eq!(rejection.error, error, "{arguments}: {}", rejection.message);
        assert_says(&rejection.message, reasons);
    };
    refused(r#"{"image":"image-1","frame":"frame-3"}"#, EditorError::InvalidReference, &["\"frame-3\"", "\"image-2\"", "\"image-1\""]);
    refused(r#"{"image":"layer-9","frame":"frame-3"}"#, EditorError::InvalidReference, &["no image has the ID \"layer-9\""]);
    refused(r#"{"image":"image-2"}"#, EditorError::InvalidInput, &["2 frames", "pass frame"]);
    for arguments in ["{}", r#"{"frame":"all"}"#] {
        refused(arguments, EditorError::InvalidInput, &["2 images", "pass image", "get_project"]);
    }
}

#[test]
fn req_012_a_refused_change_to_the_list_of_images_says_what_to_do_next() {
    let mut editor = two_images_with_an_undo_and_a_redo();
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"name":"Body"}}"#);
    let blank = "an image name needs non-whitespace text";
    let add = |field: &str, value: Value| {
        let mut operation = json!({"op": "add_image", "name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]});
        operation[field] = value;
        operation.to_string()
    };
    let size = ["1 to 1024", "256 colors"].as_slice();
    for (operation, error, reasons) in [
        (add("name", " ".into()), EditorError::InvalidLayerName, &[blank][..]),
        (add("name", "x".repeat(301).into()), EditorError::NameTooLong, &["300"]),
        (add("width", 0.into()), EditorError::InvalidDimensions, size),
        (add("height", 1025.into()), EditorError::ResourceLimit, size),
        (add("palette", json!(vec!["#00000000"; 257])), EditorError::ResourceLimit, size),
        (add("palette", json!([])), EditorError::InvalidPalette, &["alpha 00"]),
        (add("palette", json!(["#112233FF"])), EditorError::InvalidPalette, &["alpha 00"]),
        (add("id", "image-2".into()), EditorError::InvalidReference, &["an image already has the ID \"image-2\"", "leave id out"]),
        (add("layer_id", "layer-1".into()), EditorError::InvalidReference, &["a layer already has the ID \"layer-1\"", "leave layer_id out"]),
        (add("frame_id", "frame-1".into()), EditorError::InvalidReference, &["a frame already has the ID \"frame-1\"", "leave frame_id out"]),
        (r#"{"op":"rename_image","image":"image-1","name":"\t"}"#.into(), EditorError::InvalidLayerName, &[blank]),
    ] {
        assert_refused(&mut editor, &operation, error, reasons);
    }
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"locked":true}}"#);
    let delete = |image: &str| format!(r#"{{"op":"delete_image","image":"{image}"}}"#);
    let locked = ["an image cannot be deleted while a layer is locked (\"Body\")", "unlock it first"];
    assert_refused(&mut editor, &delete("image-2"), EditorError::LayerLocked, &locked);
    for _ in 2..64 {
        apply(&mut editor, &add("name", "Moon".into()));
    }
    assert_refused(&mut editor, &add("name", "Moon".into()), EditorError::ResourceLimit, &["at most 64 images", "delete one first"]);
    let mut one = one_image();
    apply(&mut one, &delete("image-1"));
    assert!(one.project().images().is_empty(), "the last image can be deleted");
    for operation in [
        r#"{"op":"delete_range","name":"walk"}"#,
        r##"{"op":"set_color","index":1,"rgba":"#0000FFFF"}"##,
        r##"{"op":"add_color","rgba":"#0000FFFF"}"##,
        r#"{"op":"delete_color","index":1}"#,
    ] {
        assert_refused(&mut one, operation, EditorError::InvalidInput, &["the project has no image", "add_image"]);
    }
    for read in [r#"{"op":"preview_image"}"#, r#"{"op":"preview_image","frame":"all"}"#, r#"{"op":"check_console","console":"nes"}"#] {
        let error = one.read(serde_json::from_str(read).expect("read")).expect_err("no image");
        assert_eq!(error.error, EditorError::InvalidInput, "{read}");
        assert!(error.message.contains("the project has no image") && error.message.contains("add_image"), "{read}: {}", error.message);
    }
}
