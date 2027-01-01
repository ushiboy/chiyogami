#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/patch.rs"]
mod patching;
#[path = "common/png.rs"]
mod picture;
#[path = "common/project.rs"]
mod project;
#[path = "common/room.rs"]
mod room;

use editor_core::{ChangeSet, Direction, Editor, EditorError, LayerEdit, MapEdit, Operation, Read, Reading, Rejection};
use ids::{known_ids, known_project};
use patching::apply_patch;
use picture::decode;
use room::editor_with_json_room;
use serde_json::{Value, json};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const DARK: [u8; 4] = [0x99, 0x99, 0x99, 255];
const LIGHT: [u8; 4] = [0xCC, 0xCC, 0xCC, 255];
const TOWN: [&str; 4] = [
    r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["0101020200","0101020200","0100020102"]}"#,
    r#"{"op":"set_tile_size","image":"image-1","tile_size":[2,1]}"#,
    r##"{"op":"add_image","name":"Hero","width":3,"height":3,"palette":["#00000000"],"id":"image-2","layer_id":"layer-2"}"##,
    r#"{"op":"add_map","name":"Village","width":4,"height":3,"tile_size":[2,1],"id":"map-1","layer_id":"layer-3"}"#,
];

fn one_image() -> Editor {
    Editor::new(known_project(&project::project_with_image("Star", 5, 3, &[[0; 4], RED, BLUE])))
}

fn town() -> Editor {
    let mut editor = one_image();
    for operation in TOWN {
        apply(&mut editor, operation);
    }
    editor
}

fn answer(editor: &mut Editor, json: &str) -> Result<ChangeSet, Rejection> {
    let operation: Operation = serde_json::from_str(&known_ids(json)).map_err(Rejection::from)?;
    operation.apply(editor)
}

fn apply(editor: &mut Editor, json: &str) -> ChangeSet {
    answer(editor, json).expect(json)
}

fn assert_refused(editor: &mut Editor, json: &str, error: EditorError, parts: &[&str]) -> String {
    let before = (editor.project().clone(), editor.change_set());
    let rejection = answer(editor, json).expect_err(json);
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{json} changes nothing");
    assert_says(json, rejection, error, parts)
}

fn assert_says(call: &str, rejection: Rejection, error: EditorError, parts: &[&str]) -> String {
    assert_eq!(rejection.error, error, "{call}: {}", rejection.message);
    for part in parts {
        assert!(rejection.message.contains(&known_ids(part)), "{call}: {part} is missing: {}", rejection.message);
    }
    rejection.message
}

fn read(editor: &Editor, json: &str) -> Result<Reading, Rejection> {
    let read: Read = serde_json::from_str(&known_ids(json)).map_err(Rejection::from)?;
    editor.read(read)
}

fn tiles(editor: &Editor) -> Value {
    let reading = read(editor, r#"{"op":"get_tiles","layer":"layer-3","x":0,"y":0,"width":4,"height":3}"#).expect("the tiles of the map");
    serde_json::to_value(reading).expect("JSON")["rows"].clone()
}

fn place(rows: &str, rest: &str) -> String {
    format!(r#"{{"op":"set_tiles","layer":"layer-3","rows":{rows},{rest}}}"#)
}

fn copy(rest: &str) -> String {
    format!(r#"{{"op":"copy_region","layer":"layer-3","x":0,"y":0,"width":2,"height":2,{rest}}}"#)
}

fn project(editor: &Editor) -> Value {
    serde_json::to_value(read(editor, r#"{"op":"get_project"}"#).expect("the project")).expect("JSON")
}

#[test]
fn req_019_a_project_lists_the_tiles_of_its_images_and_its_maps_only_when_it_has_them() {
    let mut editor = one_image();
    let keys = |value: &Value| value.as_object().expect("an object").keys().cloned().collect::<Vec<_>>();
    let before = project(&editor);
    assert_eq!(keys(&before), ["can_redo", "can_undo", "images", "name", "revision"], "no maps");
    assert_eq!(keys(&before["images"][0]), ["frames", "height", "id", "layers", "name", "palette", "ranges", "width"], "no tiles");

    let changes = TOWN.map(|operation| apply(&mut editor, operation));
    let added = json!({"map_id": known_ids("map-1"), "layer_id": known_ids("layer-3")});
    assert_eq!(serde_json::to_value(changes[3].added).expect("JSON"), added, "the IDs to go on with");
    assert!(!changes[1].can_undo && !changes[3].can_undo, "neither is an undo step");
    let after = project(&editor);
    assert_eq!(after["images"][0]["tiles"], json!({"first": 1, "columns": 2, "count": 6, "tile_size": [2, 1]}), "the numbers to place");
    assert_eq!(after["images"][1].get("tiles"), None, "an image without tiles");
    let layer = json!({"id": known_ids("layer-3"), "name": "Layer 1", "visible": true, "locked": false});
    let map = json!({"id": known_ids("map-1"), "name": "Village", "width": 4, "height": 3, "tile_size": [2, 1], "layers": [layer]});
    assert_eq!(after["maps"], json!([map]), "every fact but the tiles on it");

    apply(&mut editor, r#"{"op":"rename_map","map":"map-1","name":"Harbor"}"#);
    assert_eq!(project(&editor)["maps"][0]["name"], "Harbor");
    apply(&mut editor, r#"{"op":"delete_map","map":"map-1"}"#);
    apply(&mut editor, r#"{"op":"set_tile_size","image":"image-1","tile_size":null}"#);
    let left = project(&editor);
    assert_eq!((left.get("maps"), left["images"][0].get("tiles")), (None, None));
}

#[test]
fn req_020_set_tiles_places_erases_keeps_and_repeats_as_one_undo_step() {
    let mut editor = town();
    apply(&mut editor, &place("[[1,2],[3,4]]", r#""x":1,"y":1"#));
    assert_eq!(tiles(&editor), json!([[0, 0, 0, 0], [0, 1, 2, 0], [0, 3, 4, 0]]), "a block");
    apply(&mut editor, &place("[[0,null,6]]", r#""x":1,"y":2"#));
    assert_eq!(tiles(&editor), json!([[0, 0, 0, 0], [0, 1, 2, 0], [0, 0, 4, 6]]), "0 erases and null keeps");
    let change = apply(&mut editor, &place("[[5,null],[0,6]]", r#""x":0,"y":0,"width":3,"height":3"#));
    assert_eq!(tiles(&editor), json!([[5, 0, 5, 0], [0, 6, 0, 0], [5, 0, 5, 6]]), "repeated from its top left, and cut off");
    assert!(change.can_undo);
    editor.step(Direction::Undo).expect("one step");
    assert_eq!(tiles(&editor), json!([[0, 0, 0, 0], [0, 1, 2, 0], [0, 0, 4, 6]]), "one undo takes the whole call back");
    apply(&mut editor, &place("[[1,2],[3,4]]", r#""x":0,"y":0,"width":4"#));
    assert_eq!(tiles(&editor), json!([[1, 2, 1, 2], [3, 4, 3, 4], [0, 0, 4, 6]]), "an omitted height is that of the rows");
    apply(&mut editor, &place("[[1,2],[3,4]]", r#""x":3,"y":0,"width":1,"height":1"#));
    assert_eq!(tiles(&editor)[0], json!([1, 2, 1, 1]), "a smaller area takes the top left of the rows");
}

#[test]
fn req_020_the_rows_of_get_tiles_go_back_into_set_tiles_as_they_are() {
    let mut editor = town();
    apply(&mut editor, &place("[[1,2,3,4],[0,6,0,5]]", r#""x":0,"y":0"#));
    let before = tiles(&editor);
    apply(&mut editor, &place("[[0]]", r#""x":0,"y":0,"width":4,"height":3"#));
    apply(&mut editor, &place(&before.to_string(), r#""x":0,"y":0"#));
    assert_eq!(tiles(&editor), before);
    let part = read(&editor, r#"{"op":"get_tiles","layer":"layer-3","x":1,"y":1,"width":2,"height":2}"#).expect("a part");
    let revision = editor.revision_token();
    assert_eq!(serde_json::to_string(&part).expect("JSON"), format!(r#"{{"revision":"{revision}","rows":[[6,0],[0,0]]}}"#), "only the area asked for");
}

#[test]
fn req_020_set_tiles_says_which_tile_does_not_fit_and_changes_none() {
    let mut editor = town();
    apply(&mut editor, r#"{"op":"set_tile_size","image":"image-2","tile_size":[1,1]}"#);
    for (rows, rest, parts) in [
        ("[[1,2],[3,99]]", r#""x":1,"y":0"#, ["tile 99", "[2, 1]"]),
        ("[[7,2],[3,99]]", r#""x":1,"y":0"#, ["tile 7", "[1, 0]"]),
        ("[[1,2,8]]", r#""x":0,"y":2,"width":4"#, ["tile 8", "[2, 2]"]),
    ] {
        let message = assert_refused(&mut editor, &place(rows, rest), EditorError::InvalidReference, &parts);
        for part in ["2 × 1 pixels", "get_project or validate", "0", "null"] {
            assert!(message.contains(part), "{part} is missing: {message}");
        }
    }
    apply(&mut editor, &place("[[1,8]]", r#""x":0,"y":0,"width":1"#));
    assert_eq!(tiles(&editor)[0], json!([1, 0, 0, 0]), "a tile that is cut off is not placed");
}

#[test]
fn req_019_set_tile_size_takes_the_same_size_while_in_use_and_without_a_size_makes_no_tiles() {
    let mut editor = town();
    apply(&mut editor, &place("[[1]]", r#""x":0,"y":0"#));
    apply(&mut editor, r#"{"op":"set_tile_size","image":"image-1","tile_size":[2,1]}"#);
    let without_size = |image: &str| format!(r#"{{"op":"set_tile_size","image":"{image}"}}"#);
    assert_refused(&mut editor, &without_size("image-1"), EditorError::InvalidReference, &["is used on map"]);
    apply(&mut editor, r#"{"op":"set_tile_size","image":"image-2","tile_size":[1,1]}"#);
    apply(&mut editor, &without_size("image-2"));
    assert_eq!(editor.project().images()[1].tiles(), None);
}

#[test]
fn req_020_refused_tiles_name_the_map_and_what_to_do_next() {
    let mut editor = town();
    let one = |rest: &str| place("[[1]]", rest);
    for rest in [r#""x":4,"y":0"#, r#""x":0,"y":3"#, r#""x":2,"y":0,"width":3"#, r#""x":4294967295,"y":4294967295"#] {
        let message = assert_refused(&mut editor, &one(rest), EditorError::OutsideImage, &["outside the map", "4 × 3 tiles"]);
        assert!(!message.contains("image") && !message.contains("pixel"), "{message}");
    }
    for (rows, parts) in [("[]", ["rows", "at least one tile"]), ("[[]]", ["rows", "at least one tile"]), ("[[1,2],[3]]", ["rows[1]", "rows[0]"])] {
        assert_refused(&mut editor, &place(rows, r#""x":0,"y":0"#), EditorError::InvalidInput, &parts);
    }
    for (change, back, error, parts) in [
        (r#"{"locked":true}"#, r#"{"locked":false}"#, EditorError::LayerLocked, ["locked", "\"locked\": false"]),
        (r#"{"visible":false}"#, r#"{"visible":true}"#, EditorError::LayerHidden, ["hidden", "\"visible\": true"]),
    ] {
        let update = |change: &str| format!(r#"{{"op":"update_layer","layer":"layer-3","change":{change}}}"#);
        apply(&mut editor, &update(change));
        assert_refused(&mut editor, &one(r#""x":0,"y":0"#), error, &parts);
        apply(&mut editor, &update(back));
    }
}

#[test]
fn req_004_and_020_copy_region_copies_or_moves_tiles_and_keeps_those_under_empty_cells_in_one_undo_step() {
    let before = json!([[1, 0, 3, 3], [2, 4, 3, 3], [0, 0, 0, 0]]);
    for (rest, expected) in [
        (r#""to":[2,0]"#, json!([[1, 0, 1, 3], [2, 4, 2, 4], [0, 0, 0, 0]])),
        (r#""to":[2,0],"transform":null,"erase_source":true"#, json!([[0, 0, 1, 3], [0, 0, 2, 4], [0, 0, 0, 0]])),
        (r#""to":[1,1],"erase_source":true"#, json!([[0, 0, 3, 3], [0, 1, 3, 3], [0, 2, 4, 0]])),
        (r#""to":[-1,1]"#, json!([[1, 0, 3, 3], [2, 4, 3, 3], [4, 0, 0, 0]])),
        (r#""to":[3,2]"#, json!([[1, 0, 3, 3], [2, 4, 3, 3], [0, 0, 0, 1]])),
    ] {
        let mut editor = town();
        apply(&mut editor, &place(&before.to_string(), r#""x":0,"y":0"#));
        let start = editor.revision();
        assert_eq!(apply(&mut editor, &copy(rest)).revision, start + 1, "one revision for {rest}");
        assert_eq!(tiles(&editor), expected, "{rest}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(tiles(&editor), before, "{rest} is taken back at once");
        editor.step(Direction::Redo).expect("one redo");
        assert_eq!(tiles(&editor), expected, "{rest} is made again");
    }
}

#[test]
fn req_004_and_020_copy_region_refuses_what_a_map_cannot_take_and_changes_nothing() {
    let mut editor = town();
    apply(&mut editor, &place("[[1,2],[3,4]]", r#""x":0,"y":0"#));
    for unfit in [r#""transform":"flip_x""#, r#""frame":"frame-1""#, r#""transform":"rotate_right","frame":"frame-1""#] {
        let parts = ["flipped or rotated", "no frames", "leave out transform and frame"];
        assert_refused(&mut editor, &copy(&format!(r#""to":[2,0],{unfit}"#)), EditorError::InvalidInput, &parts);
    }
    for (side, beyond) in [
        (r#""x":0"#, r#""x":3"#),
        (r#""y":0"#, r#""y":2"#),
        (r#""width":2"#, r#""width":5"#),
        (r#""width":2"#, r#""width":1025"#),
        (r#""height":2"#, r#""height":1025"#),
    ] {
        let outside = copy(r#""to":[0,0]"#).replace(side, beyond);
        assert_refused(&mut editor, &outside, EditorError::OutsideImage, &["outside the map", "4 × 3 tiles"]);
    }
    assert_refused(&mut editor, &copy(r#""to":[0,0]"#).replace(r#""width":2"#, r#""width":0"#), EditorError::InvalidDimensions, &[]);
    for (change, error, part) in
        [(r#"{"locked":true}"#, EditorError::LayerLocked, "\"locked\": false"), (r#"{"locked":false}"#, EditorError::LayerHidden, "\"visible\": true")]
    {
        apply(&mut editor, r#"{"op":"update_layer","layer":"layer-3","change":{"visible":false}}"#);
        apply(&mut editor, &format!(r#"{{"op":"update_layer","layer":"layer-3","change":{change}}}"#));
        assert_refused(&mut editor, &copy(r#""to":[2,0]"#), error, &[part]);
    }
}

#[test]
fn req_028_set_tiles_and_get_tiles_take_up_to_10_000_tiles() {
    let mut editor = one_image();
    apply(&mut editor, TOWN[1]);
    apply(&mut editor, r#"{"op":"add_map","name":"World","width":137,"height":100,"tile_size":[2,1],"id":"map-1","layer_id":"layer-3"}"#);
    apply(&mut editor, &place("[[1]]", r#""x":37,"y":0,"width":100,"height":100"#));
    let read_area = |editor: &Editor, area: &str| read(editor, &format!(r#"{{"op":"get_tiles","layer":"layer-3","x":0,"y":0,{area}}}"#));
    read_area(&editor, r#""width":100,"height":100"#).expect("exactly 10,000 tiles");
    let limit = ["10000 tiles", "smaller", "split it into several calls"];
    for area in [r#""width":137,"height":73"#, r#""width":1025,"height":1"#] {
        assert_refused(&mut editor, &place("[[1]]", &format!(r#""x":0,"y":0,{area}"#)), EditorError::ResourceLimit, &limit);
        assert_says(area, read_area(&editor, area).expect_err("too many"), EditorError::ResourceLimit, &limit);
    }
    let outside = read(&editor, r#"{"op":"get_tiles","layer":"layer-3","x":137,"y":0,"width":1,"height":1}"#).expect_err("outside");
    assert_says("get_tiles", outside, EditorError::OutsideImage, &["outside the map", "137 × 100 tiles"]);
}

#[test]
fn req_020_the_tools_for_layers_work_on_a_map_by_the_id_of_the_layer() {
    let mut editor = town();
    let images = editor.project().images().to_vec();
    let added = apply(&mut editor, r#"{"op":"add_layer","above":"layer-3","id":"layer-4"}"#).added;
    assert_eq!(serde_json::to_value(added).expect("JSON"), json!({"layer_id": known_ids("layer-4")}));
    for change in [r#"{"name":"Roofs"}"#, r#"{"position":0}"#, r#"{"visible":false}"#] {
        apply(&mut editor, &format!(r#"{{"op":"update_layer","layer":"layer-4","change":{change}}}"#));
    }
    let names = |editor: &Editor| editor.project().maps()[0].layers().iter().map(|layer| (layer.name.clone(), layer.visible)).collect::<Vec<_>>();
    assert_eq!(names(&editor), [("Roofs".into(), false), ("Layer 1".into(), true)]);
    let refusals = [
        (r#"{"op":"add_layer","above":"layer-4","id":"layer-1"}"#, EditorError::InvalidReference, "already has the ID \"layer-1\""),
        (r#"{"op":"update_layer","layer":"layer-4","change":{"position":2}}"#, EditorError::InvalidReference, "use 0 (bottom) to 1 (top)"),
        (r#"{"op":"update_layer","layer":"layer-4","change":{"name":" "}}"#, EditorError::InvalidLayerName, "name"),
    ];
    for (operation, error, part) in refusals {
        assert_refused(&mut editor, operation, error, &[part]);
    }
    apply(&mut editor, r#"{"op":"delete_layer","layer":"layer-4"}"#);
    assert_eq!(names(&editor), [("Layer 1".into(), true)]);
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-3","name":"Sky"}"#);
    assert_eq!(names(&editor), [("Layer 1".into(), true), ("Sky".into(), true)], "named as it is added");
    assert_refused(&mut editor, r#"{"op":"add_layer","above":"layer-3","name":" "}"#, EditorError::InvalidLayerName, &["name"]);
    editor.step(Direction::Undo).expect("one undo");
    assert_eq!(names(&editor), [("Layer 1".into(), true)], "one undo takes the layer and its name back");
    assert_refused(&mut editor, r#"{"op":"delete_layer","layer":"layer-3"}"#, EditorError::LastLayer, &["last layer"]);
    assert_eq!(editor.project().images(), images, "the images stay");
    for _ in 1..16 {
        apply(&mut editor, r#"{"op":"add_layer","above":"layer-3"}"#);
    }
    assert_refused(&mut editor, r#"{"op":"add_layer","above":"layer-3"}"#, EditorError::ResourceLimit, &["at most 16 layers", "delete one"]);
}

#[test]
fn req_020_a_layer_of_the_other_kind_is_refused_with_the_tools_that_fit() {
    let mut editor = town();
    for operation in [r#"{"op":"set_pixels","layer":"layer-3","x":0,"y":0,"rows":["01"]}"#, r#"{"op":"flood_fill","layer":"layer-3","at":[0,0],"color":1}"#] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &["\"layer-3\" is on a map", "set_tiles", "get_tiles"]);
    }
    let on_image = r#"{"op":"set_tiles","layer":"layer-1","x":0,"y":0,"rows":[[1]]}"#;
    assert_refused(&mut editor, on_image, EditorError::InvalidReference, &["\"layer-1\" is in an image", "set_pixels", "get_pixels"]);
    for (operation, part) in [
        (r#"{"op":"set_tiles","layer":"layer-9","x":0,"y":0,"rows":[[1]]}"#, "no layer has the ID \"layer-9\""),
        (r#"{"op":"rename_map","map":"image-1","name":"Harbor"}"#, "no map has the ID \"image-1\""),
        (r#"{"op":"delete_map","map":"layer-9"}"#, "no map has the ID \"layer-9\""),
        (r#"{"op":"set_tile_size","image":"map-1","tile_size":[1,1]}"#, "no image has the ID \"map-1\""),
    ] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &[part, "get_project"]);
    }
    let area = r#""x":0,"y":0,"width":1,"height":1"#;
    for (tool, layer, part) in [("get_pixels", "layer-3", "get_tiles"), ("get_tiles", "layer-1", "get_pixels")] {
        let refusal = read(&editor, &format!(r#"{{"op":"{tool}","layer":"{layer}",{area}}}"#)).expect_err(tool);
        assert_says(tool, refusal, EditorError::InvalidReference, &[part]);
    }
}

#[test]
fn req_019_an_image_whose_tiles_are_on_a_map_keeps_them() {
    let mut editor = town();
    apply(&mut editor, &place("[[1,2]]", r#""x":1,"y":2"#));
    for operation in [r#"{"op":"delete_image","image":"image-1"}"#, r#"{"op":"set_tile_size","image":"image-1","tile_size":[1,1]}"#] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &["Village", "Layer 1", "1, 2", "2 cells"]);
    }
}

fn preview(editor: &Editor, rest: &str) -> (Value, u32, Vec<[u8; 4]>) {
    let reading = read(editor, &format!(r#"{{"op":"preview_image",{rest}}}"#)).expect("a preview");
    let answer = serde_json::to_value(&reading).expect("JSON");
    let Reading::Image { png, .. } = reading else { panic!("an image") };
    let (width, _, pixels) = decode(&png);
    (answer, width, pixels)
}

#[test]
fn req_016_a_preview_of_a_map_shows_its_visible_layers_over_the_checkerboard() {
    let mut editor = town();
    apply(&mut editor, &place("[[1,2],[0,4]]", r#""x":0,"y":0"#));
    let whole = [
        [RED, RED, BLUE, BLUE, DARK, LIGHT, DARK, LIGHT],
        [LIGHT, DARK, BLUE, BLUE, LIGHT, DARK, LIGHT, DARK],
        [DARK, LIGHT, DARK, LIGHT, DARK, LIGHT, DARK, LIGHT],
    ];
    let (answer, width, pixels) = preview(&editor, r#""map":"map-1","scale":1"#);
    assert_eq!((width, pixels), (8, whole.concat()), "tiles of 2 × 1 pixels");
    let revision = editor.revision_token();
    assert_eq!(answer, json!({"revision": revision, "x": 0, "y": 0, "width": 4, "height": 3, "scale": 1}), "the area in tiles");
    let (answer, _, part) = preview(&editor, r#""map":"map-1","scale":1,"x":1,"y":1,"width":2"#);
    assert_eq!(part, [&whole[1][2..6], &whole[2][2..6]].concat(), "x, y and width count tiles, and the pattern stays where it is");
    assert_eq!(json!([answer["x"], answer["y"], answer["width"], answer["height"]]), json!([1, 1, 2, 2]));
    let (_, width, enlarged) = preview(&editor, r#""map":"map-1","scale":2,"x":1,"y":0,"width":2,"height":1"#);
    assert_eq!((width, &enlarged[..8]), (8, &[BLUE, BLUE, BLUE, BLUE, DARK, LIGHT, DARK, LIGHT][..]), "two grays in every transparent pixel");
    assert_eq!(preview(&editor, r#""map":"map-1""#).0["scale"], 128, "the largest that fits, 1024 pixels wide");
    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::Visible(false))).expect("hide it");
    assert_eq!(preview(&editor, r#""map":"map-1","scale":1,"height":1"#).2, [DARK, LIGHT].repeat(4), "nothing is visible");
}

#[test]
fn req_016_a_preview_of_a_map_is_refused_with_the_tiles_that_fit() {
    let mut editor = town();
    apply(&mut editor, r#"{"op":"add_map","name":"World","width":256,"height":300,"tile_size":[16,8],"id":"map-2","layer_id":"layer-4"}"#);
    let refused = |rest: &str, error: EditorError, parts: &[&str]| {
        assert_says(rest, read(&editor, &format!(r#"{{"op":"preview_image",{rest}}}"#)).expect_err(rest), error, parts)
    };
    for both in [r#""map":"map-1","image":"image-1""#, r#""map":"map-1","frame":"frame-1""#, r#""map":"map-1","frame":"all""#] {
        refused(both, EditorError::InvalidInput, &["map", "image", "frame", "not both"]);
    }
    refused(r#""map":"map-2","scale":1"#, EditorError::ResourceLimit, &["1024 pixels", "64 × 128 tiles", "omit scale"]);
    refused(r#""map":"map-2","width":64,"height":129,"scale":1"#, EditorError::ResourceLimit, &["1024 pixels", "64 × 128 tiles", "omit scale"]);
    refused(r#""map":"map-2","width":32,"height":1,"scale":3"#, EditorError::ResourceLimit, &["scale up to 2", "at scale 1 at most 64 × 128 tiles"]);
    let message = refused(r#""map":"map-1","x":4"#, EditorError::OutsideImage, &["outside the map", "4 × 3 tiles"]);
    assert!(!message.contains("image"), "{message}");
    refused(r#""map":"image-1""#, EditorError::InvalidReference, &["no map has the ID \"image-1\""]);
    let (answer, width, _) = preview(&editor, r#""map":"map-2","width":64,"height":128"#);
    assert_eq!((&answer["scale"], width), (&json!(1), 1024), "exactly as much as fits");
}

#[test]
fn req_016_a_map_too_large_for_a_preview_is_shrunk_by_the_smallest_whole_number_that_fits() {
    let mut editor = town();
    apply(&mut editor, r#"{"op":"add_map","name":"World","width":256,"height":512,"tile_size":[16,8],"id":"map-2","layer_id":"layer-4"}"#);
    for (area, scale, size) in [
        (r#""width":64,"height":1"#, json!(1), (1024, 8)),
        (r#""width":65,"height":1"#, json!(0.5), (520, 4)),
        (r#""x":128,"width":128,"height":1"#, json!(0.5), (1024, 4)),
        (r#""width":129,"height":1"#, json!(0.33), (688, 3)),
        (r#""width":192,"height":1"#, json!(0.33), (1024, 3)),
        (r#""width":193,"height":1"#, json!(0.25), (772, 2)),
        (r#""width":1,"height":129"#, json!(0.5), (8, 516)),
        (r#""scale":null"#, json!(0.25), (1024, 1024)),
    ] {
        let (answer, width, pixels) = preview(&editor, &format!(r#""map":"map-2",{area}"#));
        assert_eq!((&answer["scale"], (width, pixels.len() as u32 / width)), (&scale, size), "{area}");
    }
    let (answer, ..) = preview(&editor, r#""map":"map-2","x":100,"y":2,"width":130,"height":3"#);
    let revision = editor.revision_token();
    assert_eq!(answer, json!({"revision": revision, "x": 100, "y": 2, "width": 130, "height": 3, "scale": 0.33}), "the area stays in tiles");
}

#[test]
fn req_016_a_shrunk_map_averages_its_pixels_by_opacity_before_the_checkerboard() {
    let mut editor = one_image();
    for operation in [
        r##"{"op":"add_color","image":"image-1","rgba":"#00FF0055"}"##,
        r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["0101020200","0101020200","0100020302"]}"#,
        TOWN[1],
        r#"{"op":"add_map","name":"World","width":1024,"height":3,"tile_size":[2,1],"id":"map-1","layer_id":"layer-3"}"#,
        &place("[[1,5,0,0,6],[2,0,0,0,0],[1,5,0,0,0]]", r#""x":0,"y":0"#),
    ] {
        apply(&mut editor, operation);
    }
    let (_, width, pixels) = preview(&editor, r#""map":"map-1""#);
    assert_eq!((width, pixels.len()), (1024, 2048), "the last row is made of the one row of pixels left");
    assert_eq!(
        pixels[..5],
        [[128, 0, 128, 255], [217, 153, 153, 255], DARK, LIGHT, [102, 123, 166, 255]],
        "red and blue, a quarter of red, nothing twice, and blue three times as strong as green"
    );
    assert_eq!(pixels[1024..1028], [RED, [204, 76, 76, 255], LIGHT, DARK], "red, half of red and nothing twice");
    let (_, _, part) = preview(&editor, r#""map":"map-1","x":1,"width":600"#);
    assert_eq!(part[..2], [[179, 115, 115, 255], LIGHT], "an area starts at its own corner");
}

#[test]
fn req_016_the_last_column_of_a_shrunk_map_averages_only_the_pixels_there_are() {
    let mut editor = one_image();
    for operation in [
        r##"{"op":"add_image","name":"Wall","width":3,"height":1,"palette":["#00000000","#FF0000FF","#0000FFFF"],"id":"image-2","layer_id":"layer-2"}"##,
        r#"{"op":"set_pixels","layer":"layer-2","x":0,"y":0,"rows":["010102"]}"#,
        r#"{"op":"set_tile_size","image":"image-2","tile_size":[3,1]}"#,
        r#"{"op":"add_map","name":"World","width":401,"height":1,"tile_size":[3,1],"id":"map-1","layer_id":"layer-3"}"#,
        &place("[[1]]", r#""x":400,"y":0"#),
    ] {
        apply(&mut editor, operation);
    }
    let (_, width, pixels) = preview(&editor, r#""map":"map-1""#);
    assert_eq!((width, &pixels[600..]), (602, &[RED, BLUE][..]), "1,203 pixels in pairs");
}

#[test]
fn req_028_placed_and_copied_tiles_and_added_maps_count_toward_a_patch() {
    let start = apply_patch(one_image().project().clone(), patch(&[TOWN[1], TOWN[3]])).expect("a map");
    let add = r#"{"op":"add_map","name":"World","width":1024,"height":1024,"tile_size":[2,1],"id":"map-2"}"#;
    let delete = r#"{"op":"delete_map","map":"map-2"}"#;
    let kept = place("[[null]]", r#""x":0,"y":0,"width":4,"height":3"#);
    let start_over = |operations: &[&str]| apply_patch(start.project().clone(), patch(operations));
    let operations = [add, delete].repeat(8);
    start_over(&operations).expect("exactly 8,388,608 visits");
    for more in [kept, copy(r#""to":[2,0]"#)] {
        let refusal = start_over(&[operations.as_slice(), &[&more]].concat()).err().expect("more visits, though nothing changes");
        assert_eq!((refusal.operation, refusal.error), (Some(16), EditorError::ResourceLimit), "{more}");
    }
    let half = r#"{"op":"copy_region","layer":"layer-4","x":0,"y":0,"width":512,"height":1024,"to":[512,0]}"#;
    let world = add.replace("}", r#","layer_id":"layer-4"}"#);
    let within = [[add, delete].repeat(6), vec![&world, half]].concat();
    start_over(&within).expect("a copy visits its source and its destination");
    let refusal = start_over(&[within.as_slice(), &[&copy(r#""to":[2,0]"#)]].concat()).err().expect("no visit is left");
    assert_eq!((refusal.operation, refusal.error), (Some(14), EditorError::ResourceLimit));
}

#[test]
fn req_020_tiles_a_layer_or_a_name_over_the_file_size_say_so() {
    let mut editor = editor_with_json_room(2_000);
    let image = editor.project().images()[0].id();
    let call = |editor: &mut Editor, text: &str| answer(editor, &text.replace("IMAGE", &image.to_string()));
    call(&mut editor, r#"{"op":"set_tile_size","image":"IMAGE","tile_size":[1,1]}"#).expect("tiles");
    call(&mut editor, r#"{"op":"add_map","name":"Village","width":10,"height":50,"tile_size":[1,1],"id":"map-1","layer_id":"layer-3"}"#).expect("a map");
    let limit = ["16 MiB limit of its file"];
    let block = place("[[900000]]", r#""x":0,"y":0,"width":10,"height":50"#);
    assert_refused(&mut editor, &block, EditorError::ResourceLimit, &limit);
    assert_refused(&mut editor, r#"{"op":"add_layer","above":"layer-3"}"#, EditorError::ResourceLimit, &limit);
    apply(&mut editor, &place("[[900000]]", r#""x":0,"y":0,"width":10,"height":10"#));
    let copied = r#"{"op":"copy_region","layer":"layer-3","x":0,"y":0,"width":10,"height":10,"to":[0,10]}"#;
    assert_refused(&mut editor, copied, EditorError::ResourceLimit, &limit);
    let long = format!(r#"{{"op":"update_layer","layer":"layer-3","change":{{"name":"{}"}}}}"#, r"\u0001".repeat(300));
    assert_refused(&mut editor, &long, EditorError::ResourceLimit, &limit);
}

fn patch(operations: &[&str]) -> String {
    known_ids(&format!(r#"{{"operations":[{}]}}"#, operations.join(",")))
}
