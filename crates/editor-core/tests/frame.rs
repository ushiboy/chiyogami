#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/project.rs"]
mod project;

use editor_core::{Added, ChangeSet, Direction, Edit, Editor, EditorError, FrameEdit, NewFrame, Operation, Project, Rejection};
use ids::{known_ids, known_project};
use serde_json::{Value, json};

const COLORS: [[u8; 4]; 4] = [[0; 4], [255; 4], [128; 4], [64; 4]];
const TWO_LAYERS: &str = r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#;
const SECOND: &str = r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#;
const COPY: &str = r#"{"op":"add_frame","after":"frame-1","duplicate":true,"id":"frame-2"}"#;
const DELETE_FIRST: &str = r#"{"op":"delete_frame","frame":"frame-1"}"#;
const FLIPPED_COPY_OF_FIRST: Edit = Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::FlippedCopy });
const LARGEST_JSON: usize = 16 * 1024 * 1024;

fn update(name: &str, property: &str, value: usize) -> String {
    json!({"op": "update_frame", "frame": known_ids(name), "change": {property: value}}).to_string()
}

fn set_range(name: &str, from: &str, to: &str) -> String {
    json!({"op": "set_range", "name": name, "from": known_ids(from), "to": known_ids(to)}).to_string()
}

fn change_range(previous: &str, name: &str, from: &str, to: &str) -> String {
    json!({"op": "set_range", "previous_name": previous, "name": name, "from": known_ids(from), "to": known_ids(to)}).to_string()
}

fn delete_range(name: &str) -> String {
    json!({"op": "delete_range", "name": name}).to_string()
}

fn ranges(editor: &Editor) -> Vec<[String; 3]> {
    let list = image(editor)["ranges"].take();
    let text = |value: &Value| value.as_str().expect("a string").to_owned();
    list.as_array().expect("ranges").iter().map(|range| ["name", "from", "to"].map(|key| text(&range[key]))).collect()
}

fn range(name: &str, from: &str, to: &str) -> [String; 3] {
    [name.to_owned(), known_ids(from), known_ids(to)]
}

fn with_names_filling_the_file(editor: &Editor) -> Editor {
    let mut document: Value = serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON");
    for path in ["/name", "/images/0/layers/0/name"] {
        let taken = Project::from_json(document.to_string()).expect("within the limit").to_json().expect("save").len();
        let name = document.pointer_mut(path).expect("a name");
        let length = name.as_str().expect("text").len();
        *name = "x".repeat(300.min(length + LARGEST_JSON - taken)).into();
    }
    let full = Project::from_json(document.to_string()).expect("exactly at the limit");
    assert_eq!(full.to_json().expect("save").len(), LARGEST_JSON);
    Editor::new(full)
}

fn editor(width: u32, height: u32) -> Editor {
    Editor::new(known_project(&project::project_with_image("Walk", width, height, &COLORS)))
}

fn answer(editor: &mut Editor, json: &str) -> Result<ChangeSet, Rejection> {
    serde_json::from_str::<Operation>(&known_ids(json)).expect("a well-formed operation").apply(editor)
}

fn apply(editor: &mut Editor, json: &str) -> ChangeSet {
    answer(editor, json).expect(json)
}

fn image(editor: &Editor) -> Value {
    let mut document: Value = serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON");
    document["images"][0].take()
}

fn frames(editor: &Editor) -> Vec<(String, u64, Vec<String>)> {
    let text = |value: &Value| value.as_str().expect("a string").to_owned();
    let cels = |frame: &Value| frame["cels"].as_array().expect("cels").iter().map(|cel| text(&cel["pixels"])).collect();
    image(editor)["frames"]
        .as_array()
        .expect("frames")
        .iter()
        .map(|frame| (text(&frame["id"]), frame["duration_ms"].as_u64().expect("a duration"), cels(frame)))
        .collect()
}

fn frame(name: &str, duration_ms: u64, cels: &[&str]) -> (String, u64, Vec<String>) {
    (known_ids(name), duration_ms, cels.iter().map(|&pixels| pixels.to_owned()).collect())
}

fn changed(editor: &Editor, change: impl FnOnce(&mut Value)) -> Editor {
    let mut document: Value = serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON");
    change(&mut document["images"][0]);
    Editor::new(Project::from_json(document.to_string()).expect("a valid change"))
}

fn assert_refused(editor: &mut Editor, json: &str, error: EditorError, reasons: &[&str]) {
    let before = (editor.project().clone(), editor.change_set());
    assert!(before.1.can_undo && before.1.can_redo, "both directions of the history are in use");
    let rejection = answer(editor, json).expect_err(json);
    assert_eq!(rejection.error, error, "{json}: {}", rejection.message);
    for reason in reasons {
        assert!(rejection.message.contains(&known_ids(reason)), "{reason} is missing: {}", rejection.message);
    }
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{json} changes nothing");
    editor.step(Direction::Redo).expect("the redo still works");
    editor.step(Direction::Undo).expect("and so does the undo");
    assert_eq!(editor.project(), &before.0, "{json} leaves the history as it was");
}

fn leave_an_undo_and_a_redo(editor: &mut Editor) {
    for rgba in ["#11111111", "#22222222"] {
        apply(editor, &json!({"op":"add_color","rgba":rgba}).to_string());
    }
    editor.step(Direction::Undo).expect("leave a redo");
}

#[test]
fn req_017_an_added_frame_is_empty_and_follows_the_given_one() {
    let mut editor = editor(2, 1);
    apply(&mut editor, TWO_LAYERS);
    apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":2}"#);
    let mut editor = changed(&editor, |image| image["frames"][0]["duration_ms"] = 80.into());
    let change = apply(&mut editor, SECOND);
    let added = frames(&editor);
    assert_eq!(added, [frame("frame-1", 80, &["0000", "0202"]), frame("frame-2", 100, &["0000", "0000"])]);
    assert_eq!(json!(change.added), json!({"frame_id": known_ids("frame-2")}), "the answer names the new frame");
    let Some(Added::FrameId(between)) = apply(&mut editor, r#"{"op":"add_frame","after":"frame-1"}"#).added else { panic!("a new ID") };
    assert_eq!(editor.project().images()[0].frame_ids().nth(1), Some(between), "a chosen ID for the frame directly after the first");
    editor.step(Direction::Undo).expect("take back the third frame");
    assert_eq!(frames(&editor), added);
    editor.step(Direction::Undo).expect("take back the second frame");
    assert_eq!(frames(&editor), added[..1]);
    editor.step(Direction::Redo).expect("add it again");
    assert_eq!(frames(&editor), added, "with the same ID");
}

#[test]
fn req_017_a_duplicate_copies_every_layer_and_stays_independent_after_undo_and_redo() {
    let mut editor = editor(2, 1);
    apply(&mut editor, TWO_LAYERS);
    apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#);
    apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-2","at":[0,0],"color":2}"#);
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-1","change":{"locked":true}}"#);
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"visible":false}}"#);
    let mut editor = changed(&editor, |image| image["frames"][0]["duration_ms"] = 80.into());
    apply(&mut editor, COPY);
    let copied = [frame("frame-1", 80, &["0101", "0202"]), frame("frame-2", 80, &["0101", "0202"])];
    assert_eq!(frames(&editor), copied, "the time and the pixels of the locked and the hidden layer");
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"visible":true}}"#);
    let point = |name: &str| format!(r#"{{"op":"draw_line","frame":"{name}","layer":"layer-2","from":[0,0],"to":[0,0],"color":3}}"#);
    apply(&mut editor, &point("frame-2"));
    let drawn = [frame("frame-1", 80, &["0101", "0202"]), frame("frame-2", 80, &["0101", "0302"])];
    assert_eq!(frames(&editor), drawn, "only the copy changes");
    for _ in 0..3 {
        editor.step(Direction::Undo).expect("back to one frame");
    }
    assert_eq!(frames(&editor), drawn[..1]);
    for _ in 0..3 {
        editor.step(Direction::Redo).expect("forward again");
    }
    assert_eq!(frames(&editor), drawn);
    editor.step(Direction::Undo).expect("the copy as it was made");
    apply(&mut editor, &point("frame-1"));
    assert_eq!(frames(&editor), [frame("frame-1", 80, &["0101", "0302"]), copied[1].clone()], "only the original changes");
}

#[test]
fn req_017_an_added_frame_is_shown_for_the_time_it_is_given_in_place_of_the_usual_or_copied_one() {
    let mut start = editor(2, 1);
    apply(&mut start, r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#);
    let start = changed(&start, |image| image["frames"][0]["duration_ms"] = 80.into());
    for (rest, duration_ms, pixels) in [
        (r#""duration_ms":null"#, 100, "0000"),
        (r#""duration_ms":1"#, 1, "0000"),
        (r#""duration_ms":60000"#, 60_000, "0000"),
        (r#""duplicate":true,"duration_ms":null"#, 80, "0101"),
        (r#""duplicate":true,"duration_ms":250"#, 250, "0101"),
        (r#""duplicate":true,"duration_ms":80"#, 80, "0101"),
    ] {
        let mut editor = Editor::new(start.project().clone());
        let change = apply(&mut editor, &format!(r#"{{"op":"add_frame","after":"frame-1","id":"frame-2",{rest}}}"#));
        assert_eq!(change.revision, 1, "{rest}: one change");
        let added = [frame("frame-1", 80, &["0101"]), frame("frame-2", duration_ms, &[pixels])];
        assert_eq!(frames(&editor), added, "{rest}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(frames(&editor), added[..1], "{rest}: one undo takes the frame and its time back");
        editor.step(Direction::Redo).expect("one redo");
        assert_eq!(frames(&editor), added, "{rest}: with its time");
    }
}

#[test]
fn req_017_a_frame_with_a_time_out_of_range_is_not_added() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    leave_an_undo_and_a_redo(&mut editor);
    for (duplicate, duration_ms) in [(false, 0), (false, 60_001), (true, 0), (true, 60_001)] {
        let operation = json!({"op": "add_frame", "after": known_ids("frame-1"), "duplicate": duplicate, "duration_ms": duration_ms}).to_string();
        assert_refused(&mut editor, &operation, EditorError::InvalidInput, &["duration", "1 to 60000"]);
    }
    for duration_ms in [json!(-1), json!(1.5), json!("80")] {
        let operation = json!({"op": "add_frame", "after": known_ids("frame-1"), "duration_ms": duration_ms}).to_string();
        assert!(serde_json::from_str::<Operation>(&operation).is_err(), "{duration_ms}");
    }
}

#[test]
fn req_017_history_restores_every_cel_across_mixed_frame_layer_and_pixel_edits() {
    let mut editor = editor(2, 1);
    let mut states = vec![editor.project().clone()];
    for operation in [
        r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[0,0],"color":1}"#,
        COPY,
        r#"{"op":"draw_line","frame":"frame-2","layer":"layer-1","from":[1,0],"to":[1,0],"color":2}"#,
        TWO_LAYERS,
        r#"{"op":"flood_fill","frame":"frame-1","layer":"layer-2","at":[0,0],"color":3}"#,
        r#"{"op":"add_frame","after":"frame-1"}"#,
        r#"{"op":"update_layer","layer":"layer-2","change":{"position":0}}"#,
        DELETE_FIRST,
        r#"{"op":"delete_layer","layer":"layer-1"}"#,
        r#"{"op":"add_frame","after":"frame-2","duplicate":true}"#,
        &update("frame-2", "position", 2),
        r#"{"op":"flood_fill","frame":"frame-2","layer":"layer-2","at":[0,0],"color":1}"#,
        &update("frame-2", "duration_ms", 80),
        &update("frame-2", "position", 1),
    ] {
        apply(&mut editor, operation);
        states.push(editor.project().clone());
    }
    for state in states.iter().rev().skip(1) {
        editor.step(Direction::Undo).expect("undo");
        assert_eq!(editor.project(), state);
    }
    for state in &states[1..] {
        editor.step(Direction::Redo).expect("redo");
        assert_eq!(editor.project(), state);
    }
}

#[test]
fn req_017_every_drawing_operation_changes_only_the_frame_it_names() {
    let mut base = editor(3, 3);
    apply(&mut base, SECOND);
    let draw = |editor: &mut Editor, frame: &str, name: &str, fields: &str| {
        apply(editor, &format!(r#"{{"op":"{name}","frame":"{frame}","layer":"layer-1",{fields}}}"#));
    };
    draw(&mut base, "frame-1", "flood_fill", r#""at":[0,0],"color":1"#);
    draw(&mut base, "frame-2", "draw_line", r#""from":[0,0],"to":[0,0],"color":2"#);
    for (name, fields, expected) in [
        ("set_pixels", r#""x":0,"y":0,"rows":["..03"]"#, "020300000000000000"),
        ("draw_line", r#""from":[2,0],"to":[2,2],"color":3"#, "020003000003000003"),
        ("draw_rectangle", r#""from":[0,0],"to":[2,2],"color":3"#, "030303030003030303"),
        ("draw_rectangle", r#""from":[0,0],"to":[2,2],"color":3,"filled":true"#, "030303030303030303"),
        ("flood_fill", r#""at":[2,2],"color":3"#, "020303030303030303"),
        ("copy_region", r#""x":0,"y":0,"width":1,"height":1,"to":[1,1]"#, "020000000200000000"),
    ] {
        let mut editor = Editor::new(base.project().clone());
        draw(&mut editor, "frame-2", name, fields);
        assert_eq!(frames(&editor), [frame("frame-1", 100, &["010101010101010101"]), frame("frame-2", 100, &[expected])], "{name} {fields}");
    }
}

#[test]
fn req_017_frames_added_or_deleted_inside_a_range_keep_its_ends() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    let ranges = json!([{"name": "walk", "from": known_ids("frame-1"), "to": known_ids("frame-2")}]);
    let mut editor = changed(&editor, |image| image["ranges"] = ranges.clone());
    let between = apply(&mut editor, r#"{"op":"add_frame","after":"frame-1"}"#).added.expect("a frame between the ends");
    apply(&mut editor, r#"{"op":"add_frame","after":"frame-2","duplicate":true}"#);
    assert_eq!(image(&editor)["ranges"], ranges, "neither addition moves an end or copies the range");
    apply(&mut editor, &json!({"op": "delete_frame", "frame": json!(between)["frame_id"]}).to_string());
    assert_eq!(image(&editor)["ranges"], ranges);
    let saved = editor.project().to_json().expect("save");
    assert_eq!(Project::from_json(&saved).as_ref(), Ok(editor.project()), "it opens again");
}

#[test]
fn req_017_a_refused_deletion_says_what_to_fix_and_changes_nothing() {
    let mut single = editor(1, 1);
    leave_an_undo_and_a_redo(&mut single);
    assert_refused(&mut single, DELETE_FIRST, EditorError::LastFrame, &["only frame"]);

    let mut editor = editor(1, 1);
    apply(&mut editor, TWO_LAYERS);
    apply(&mut editor, SECOND);
    let mut locked = changed(&editor, |image| {
        image["layers"][0]["locked"] = true.into();
        image["layers"][1]["visible"] = false.into();
    });
    leave_an_undo_and_a_redo(&mut locked);
    assert_refused(&mut locked, DELETE_FIRST, EditorError::LayerLocked, &["(\"Layer 1\")", "unlock"]);

    let mut ranged = changed(&editor, |image| {
        let (first, second) = (known_ids("frame-1"), known_ids("frame-2"));
        image["ranges"] = json!([
            {"name": "both", "from": first, "to": second}, {"name": "start", "from": first, "to": first}, {"name": "end", "from": second, "to": second},
        ]);
    });
    leave_an_undo_and_a_redo(&mut ranged);
    assert_refused(&mut ranged, DELETE_FIRST, EditorError::InvalidReference, &["(\"both\", \"start\")", "range"]);
}

#[test]
fn req_017_a_flipped_copy_mirrors_every_layer_about_the_middle_of_the_image_in_one_step() {
    for (width, drawn, flipped) in [
        (3, ["010203000001", "000102030000"], ["030201010000", "020100000003"]),
        (4, ["0102030000000001", "0001020303000000"], ["0003020101000000", "0302010000000003"]),
        (1, ["0102", "0300"], ["0102", "0300"]),
    ] {
        let mut editor = editor(width, 2);
        apply(&mut editor, TWO_LAYERS);
        apply(&mut editor, SECOND);
        apply(&mut editor, r#"{"op":"update_layer","layer":"layer-1","change":{"locked":true}}"#);
        apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"visible":false}}"#);
        let mut editor = changed(&editor, |image| {
            image["frames"][0]["duration_ms"] = 80.into();
            for (layer, pixels) in drawn.iter().enumerate() {
                image["frames"][0]["cels"][layer]["pixels"] = (*pixels).into();
            }
        });
        let before = editor.project().clone();
        editor.apply(0, FLIPPED_COPY_OF_FIRST).expect("a flipped copy");
        let [first, copy, last] = frames(&editor).try_into().expect("three frames");
        assert_eq!(first, frame("frame-1", 80, &drawn), "the source stays");
        assert_eq!((copy.1, copy.2.as_slice()), (80, flipped.map(str::to_owned).as_slice()), "{width} pixels wide");
        assert_eq!(last.0, known_ids("frame-2"), "the copy follows its source");
        let after = editor.project().clone();
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(editor.project(), &before);
        editor.step(Direction::Redo).expect("one redo");
        assert_eq!(editor.project(), &after);
    }
}

#[test]
fn req_017_an_unknown_frame_or_a_repeated_id_is_refused_and_named() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    leave_an_undo_and_a_redo(&mut editor);
    for (operation, reasons) in [
        (r#"{"op":"add_frame","after":"layer-9"}"#, ["no frame has the ID", "\"layer-9\""]),
        (r#"{"op":"delete_frame","frame":"layer-9"}"#, ["no frame has the ID", "\"layer-9\""]),
        (r#"{"op":"add_frame","after":"frame-2","id":"frame-1"}"#, ["a frame already has the ID", "\"frame-1\""]),
        (r#"{"op":"add_frame","after":"frame-2","id":"frame-1","duplicate":true}"#, ["a frame already has the ID", "\"frame-1\""]),
    ] {
        assert_refused(&mut editor, operation, EditorError::InvalidReference, &reasons);
    }
}

#[test]
fn req_017_a_257th_frame_and_one_that_cannot_be_saved_are_refused_before_committing() {
    let mut most = editor(1, 1);
    for _ in 1..256 {
        apply(&mut most, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    let mut largest = editor(1024, 1024);
    for _ in 1..7 {
        apply(&mut largest, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    for (editor, reasons) in [(&mut most, ["at most 256 frames", "delete one first"]), (&mut largest, ["another frame", "16 MiB"])] {
        leave_an_undo_and_a_redo(editor);
        for duplicate in [false, true] {
            let operation = json!({"op": "add_frame", "after": known_ids("frame-1"), "duplicate": duplicate}).to_string();
            assert_refused(editor, &operation, EditorError::ResourceLimit, &reasons);
        }
        let before = (editor.project().clone(), editor.change_set());
        let rejection = editor.apply_with_reason(0, FLIPPED_COPY_OF_FIRST).expect_err("a flipped copy");
        assert_eq!(rejection.error, EditorError::ResourceLimit);
        assert!(reasons.iter().all(|reason| rejection.message.contains(reason)), "{}", rejection.message);
        assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1));
    }
}

#[test]
fn req_005_an_undone_frame_edit_reports_no_single_changed_frame() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    for direction in [Direction::Undo, Direction::Redo] {
        assert_eq!(editor.step(direction).expect("a step").2, None);
    }
}

#[test]
fn req_017_a_drawn_frame_comes_back_after_a_reorder_and_a_deletion_are_undone() {
    let mut editor = editor(2, 1);
    apply(&mut editor, SECOND);
    let start = editor.project().clone();
    apply(&mut editor, r#"{"op":"draw_line","frame":"frame-1","layer":"layer-1","from":[0,0],"to":[0,0],"color":1}"#);
    apply(&mut editor, &update("frame-1", "position", 1));
    assert_eq!(frames(&editor), [frame("frame-2", 100, &["0000"]), frame("frame-1", 100, &["0100"])], "the picture moves with its frame");
    apply(&mut editor, r#"{"op":"delete_frame","frame":"frame-2"}"#);
    let end = editor.project().clone();
    assert_eq!(frames(&editor), [frame("frame-1", 100, &["0100"])]);
    for _ in 0..3 {
        editor.step(Direction::Undo).expect("undo");
    }
    assert_eq!(editor.project(), &start);
    for _ in 0..3 {
        editor.step(Direction::Redo).expect("redo");
    }
    assert_eq!(editor.project(), &end);
}

#[test]
fn req_017_a_frame_keeps_its_time_and_every_cel_wherever_it_moves() {
    let mut editor = editor(1, 1);
    apply(&mut editor, TWO_LAYERS);
    apply(&mut editor, SECOND);
    apply(&mut editor, &json!({"op": "add_frame", "after": known_ids("frame-2"), "id": known_ids("layer-9")}).to_string());
    apply(&mut editor, r#"{"op":"flood_fill","frame":"frame-1","layer":"layer-2","at":[0,0],"color":2}"#);
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-1","change":{"locked":true}}"#);
    let change = apply(&mut editor, &update("frame-1", "duration_ms", 60_000));
    assert_eq!(change.added, None);
    let [first, second, third] = [frame("frame-1", 60_000, &["00", "02"]), frame("frame-2", 100, &["00", "00"]), frame("layer-9", 100, &["00", "00"])];
    for (name, position, expected) in [
        ("frame-1", 1, [&second, &first, &third]),
        ("frame-1", 2, [&second, &third, &first]),
        ("frame-1", 0, [&first, &second, &third]),
        ("layer-9", 0, [&third, &first, &second]),
    ] {
        let before = editor.project().clone();
        apply(&mut editor, &update(name, "position", position));
        assert_eq!(frames(&editor).iter().collect::<Vec<_>>(), expected, "{name} to {position}, with a locked layer");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(editor.project(), &before);
        editor.step(Direction::Redo).expect("one redo");
    }
}

#[test]
fn req_017_one_edit_gives_frames_in_a_row_one_time_and_one_undo_gives_each_its_own_back() {
    let times = |editor: &Editor| editor.project().images()[0].durations_ms().collect::<Vec<_>>();
    let mut editor = editor(1, 1);
    for _ in 1..4 {
        apply(&mut editor, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    let time = |first, through, duration_ms| Edit::Frame(first, FrameEdit::Duration { through, duration_ms });
    editor.apply(0, time(2, 2, 80)).expect("one frame");
    editor.apply(0, time(1, 3, 250)).expect("three frames");
    assert_eq!(times(&editor), [100, 250, 250, 250]);
    editor.step(Direction::Undo).expect("one undo");
    assert_eq!(times(&editor), [100, 100, 80, 100]);
    editor.step(Direction::Redo).expect("one redo");
    assert_eq!(times(&editor), [100, 250, 250, 250]);
    editor.step(Direction::Undo).expect("leave a redo");
    let before = (editor.project().clone(), editor.change_set());
    editor.apply(0, time(0, 1, 100)).expect("the time they have");
    for (edit, error) in [
        (time(2, 1, 90), EditorError::InvalidReference),
        (time(2, 4, 90), EditorError::InvalidReference),
        (time(4, 4, 90), EditorError::InvalidReference),
        (time(0, 3, 0), EditorError::InvalidInput),
    ] {
        assert_eq!(editor.apply(0, edit), Err(error));
    }
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1));
}

#[test]
fn req_017_the_same_position_or_time_is_no_change_and_keeps_the_redo() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    leave_an_undo_and_a_redo(&mut editor);
    let before = (editor.project().clone(), editor.change_set());
    for operation in [update("frame-2", "position", 1), update("frame-2", "duration_ms", 100)] {
        apply(&mut editor, &operation);
        assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "{operation}");
    }
}

#[test]
fn req_017_a_refused_move_or_time_says_what_is_allowed_and_changes_nothing() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    leave_an_undo_and_a_redo(&mut editor);
    for (operation, error, reasons) in [
        (update("frame-1", "position", 2), EditorError::InvalidReference, ["position 2", "0 (first) to 1 (last)"]),
        (update("frame-1", "duration_ms", 0), EditorError::InvalidInput, ["duration", "1 to 60000"]),
        (update("frame-1", "duration_ms", 60_001), EditorError::InvalidInput, ["duration", "1 to 60000"]),
        (update("layer-9", "position", 0), EditorError::InvalidReference, ["no frame has the ID", "\"layer-9\""]),
    ] {
        assert_refused(&mut editor, &operation, error, &reasons);
    }
}

#[test]
fn req_017_a_time_with_more_digits_than_the_file_has_room_for_is_refused() {
    let mut largest = editor(1023, 911);
    for _ in 1..9 {
        apply(&mut largest, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    apply(&mut largest, &update("frame-1", "duration_ms", 99));
    let mut editor = with_names_filling_the_file(&largest);
    for duration_ms in [98, 97] {
        apply(&mut editor, &update("frame-1", "duration_ms", duration_ms));
    }
    editor.step(Direction::Undo).expect("leave a redo");
    assert_refused(&mut editor, &update("frame-1", "duration_ms", 100), EditorError::ResourceLimit, &["16 MiB"]);
}

#[test]
fn req_017_a_move_keeps_the_frames_of_every_range_or_names_the_ranges_in_the_way() {
    let mut base = editor(1, 1);
    for _ in 1..4 {
        apply(&mut base, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    let ids: Vec<_> = base.project().images()[0].frame_ids().collect();
    let spans: Vec<_> = (0..4).flat_map(|first| (first..4).map(move |last| (first, last))).collect();
    let pairs = spans.iter().flat_map(|&a| spans.iter().map(move |&b| [a, b]));
    let (mut moved, mut refused) = (0, 0);
    for pair in pairs {
        let project = changed(&base, |image| {
            let range = |(name, (first, last)): (&str, (usize, usize))| json!({"name": name, "from": ids[first], "to": ids[last]});
            image["ranges"] = ["one", "two"].into_iter().zip(pair).map(range).collect();
        });
        let project = project.project().clone();
        for (index, to) in (0..4).flat_map(|index| (0..4).map(move |to| (index, to))).filter(|(index, to)| index != to) {
            let case = format!("ranges {pair:?}, {index} to {to}");
            let mut editor = Editor::new(project.clone());
            let blocked = pair.map(|(first, last)| first != last && (index == first || index == last) && !(first..=last).contains(&to));
            let result = answer(&mut editor, &json!({"op": "update_frame", "frame": ids[index], "change": {"position": to}}).to_string());
            if blocked.contains(&true) {
                refused += 1;
                let rejection = result.expect_err(&case);
                assert_eq!(rejection.error, EditorError::InvalidReference, "{case}");
                assert_eq!(["\"one\"", "\"two\""].map(|name| rejection.message.contains(name)), blocked, "{case}: {}", rejection.message);
                assert_eq!(editor.project(), &project, "{case}");
                continue;
            }
            moved += 1;
            result.expect(&case);
            let order: Vec<_> = editor.project().images()[0].frame_ids().collect();
            assert_eq!(order[to], ids[index], "{case}");
            for (number, (first, last)) in pair.into_iter().enumerate() {
                let mut members: Vec<_> = (first..=last).map(|member| ids[member]).collect();
                let place = |id| order.iter().position(|&other| other == id).expect("a kept frame");
                if members.contains(&ids[index]) {
                    if first != last && !(first..=last).contains(&to) {
                        members.retain(|&member| member != ids[index]);
                    }
                } else if place(ids[first]) < to && to < place(ids[last]) {
                    members.push(ids[index]);
                }
                members.sort_by_key(|&member| place(member));
                let range = &image(&editor)["ranges"][number];
                assert_eq!([&range["from"], &range["to"]], [&json!(members[0]), &json!(members[members.len() - 1])], "{case}: the ends");
                assert_eq!(place(members[members.len() - 1]) - place(members[0]) + 1, members.len(), "{case}: nothing else is inside");
            }
            let after = editor.project().clone();
            assert_eq!(Project::from_json(after.to_json().expect("save")).as_ref(), Ok(&after), "{case}: it opens again");
            editor.step(Direction::Undo).expect("undo");
            assert_eq!(editor.project(), &project, "{case}: undone");
            editor.step(Direction::Redo).expect("redo");
            assert_eq!(editor.project(), &after, "{case}: redone");
        }
    }
    assert!(moved > 100 && refused > 100, "{moved} moves and {refused} refusals");
}

#[test]
fn req_017_a_range_is_added_changed_and_deleted_in_one_undo_step_each() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    let mut states = vec![editor.project().clone()];
    for (operation, expected) in [
        (set_range("walk", "frame-1", "frame-2"), vec![range("walk", "frame-1", "frame-2")]),
        (set_range("stand", "frame-2", "frame-2"), vec![range("walk", "frame-1", "frame-2"), range("stand", "frame-2", "frame-2")]),
        (change_range("walk", "歩き", "frame-1", "frame-1"), vec![range("歩き", "frame-1", "frame-1"), range("stand", "frame-2", "frame-2")]),
        (change_range("stand", "stand", "frame-1", "frame-2"), vec![range("歩き", "frame-1", "frame-1"), range("stand", "frame-1", "frame-2")]),
        (delete_range("歩き"), vec![range("stand", "frame-1", "frame-2")]),
        (set_range("歩き", "frame-2", "frame-2"), vec![range("stand", "frame-1", "frame-2"), range("歩き", "frame-2", "frame-2")]),
    ] {
        assert_eq!(apply(&mut editor, &operation).added, None, "{operation}");
        assert_eq!(ranges(&editor), expected, "{operation}");
        assert_eq!(Project::from_json(editor.project().to_json().expect("save")).as_ref(), Ok(editor.project()), "it opens again");
        states.push(editor.project().clone());
    }
    for state in states.iter().rev().skip(1) {
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(editor.project(), state);
    }
    for state in &states[1..] {
        editor.step(Direction::Redo).expect("one redo");
        assert_eq!(editor.project(), state);
    }
}

#[test]
fn req_017_setting_a_range_to_the_same_values_is_no_change_and_keeps_the_redo() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    apply(&mut editor, &set_range("walk", "frame-1", "frame-2"));
    leave_an_undo_and_a_redo(&mut editor);
    let before = (editor.project().clone(), editor.change_set());
    apply(&mut editor, &change_range("walk", "walk", "frame-1", "frame-2"));
    assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1));
}

#[test]
fn req_017_a_refused_range_says_what_to_fix_and_changes_nothing() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    apply(&mut editor, &set_range("walk", "frame-1", "frame-2"));
    apply(&mut editor, &set_range("stand", "frame-1", "frame-1"));
    leave_an_undo_and_a_redo(&mut editor);
    let long = "x".repeat(301);
    for (name, from, to, error, reasons) in [
        ("walk", "frame-2", "frame-2", EditorError::InvalidInput, ["already has the name \"walk\"", "change that range"]),
        (" \u{3000}", "frame-1", "frame-2", EditorError::InvalidLayerName, ["range name", "non-whitespace"]),
        (&long, "frame-1", "frame-2", EditorError::NameTooLong, ["too long", "300"]),
        ("run", "frame-2", "frame-1", EditorError::InvalidReference, ["starts after it ends", "swap"]),
        ("run", "layer-9", "frame-2", EditorError::InvalidReference, ["no frame has the ID", "\"layer-9\""]),
        ("run", "frame-1", "layer-9", EditorError::InvalidReference, ["no frame has the ID", "\"layer-9\""]),
    ] {
        assert_refused(&mut editor, &set_range(name, from, to), error, &reasons);
        assert_refused(&mut editor, &change_range("stand", name, from, to), error, &reasons);
    }
    for operation in [delete_range("run"), change_range("run", "jump", "frame-1", "frame-2")] {
        assert_refused(&mut editor, &operation, EditorError::InvalidReference, &["no range has the name \"run\"", "get_project"]);
    }
}

#[test]
fn req_017_a_refusal_shows_where_each_name_begins_and_ends() {
    let mut editor = editor(1, 1);
    let name = "歩く\" and\n\"stand";
    let quoted = r#""歩く\" and\n\"stand""#;
    leave_an_undo_and_a_redo(&mut editor);
    assert_refused(&mut editor, &delete_range(name), EditorError::InvalidReference, &[&format!("name {quoted};")]);
    apply(&mut editor, SECOND);
    apply(&mut editor, &set_range(name, "frame-1", "frame-1"));
    leave_an_undo_and_a_redo(&mut editor);
    assert_refused(&mut editor, &set_range(name, "frame-1", "frame-1"), EditorError::InvalidInput, &[&format!("name {quoted};")]);
    assert_refused(&mut editor, DELETE_FIRST, EditorError::InvalidReference, &[&format!("({quoted})")]);
    let mut editor = changed(&editor, |image| {
        image["layers"][0]["name"] = name.into();
        image["layers"][0]["locked"] = true.into();
    });
    leave_an_undo_and_a_redo(&mut editor);
    assert_refused(&mut editor, DELETE_FIRST, EditorError::LayerLocked, &[&format!("({quoted})")]);
}

#[test]
fn req_017_a_65th_range_is_refused_while_the_64_can_still_be_changed() {
    let mut editor = editor(1, 1);
    for number in 1..=64 {
        apply(&mut editor, &set_range(&format!("range {number}"), "frame-1", "frame-1"));
    }
    leave_an_undo_and_a_redo(&mut editor);
    assert_refused(&mut editor, &set_range("one more", "frame-1", "frame-1"), EditorError::ResourceLimit, &["64 named ranges", "delete"]);
    apply(&mut editor, &change_range("range 64", "last", "frame-1", "frame-1"));
    assert_eq!(ranges(&editor)[63], range("last", "frame-1", "frame-1"));
}

#[test]
fn req_017_a_range_the_file_has_no_room_for_is_refused() {
    let mut largest = editor(1023, 911);
    for _ in 1..9 {
        apply(&mut largest, r#"{"op":"add_frame","after":"frame-1"}"#);
    }
    apply(&mut largest, &set_range("walk", "frame-1", "frame-1"));
    let mut editor = with_names_filling_the_file(&largest);
    for name in ["walx", "waly"] {
        apply(&mut editor, &change_range(if name == "walx" { "walk" } else { "walx" }, name, "frame-1", "frame-1"));
    }
    editor.step(Direction::Undo).expect("leave a redo");
    for operation in [change_range("walx", "walks", "frame-1", "frame-1"), set_range("run", "frame-1", "frame-1")] {
        assert_refused(&mut editor, &operation, EditorError::ResourceLimit, &["16 MiB"]);
    }
}

#[test]
fn req_017_changing_or_deleting_a_range_frees_the_frame_it_ended_at() {
    let mut editor = editor(1, 1);
    apply(&mut editor, SECOND);
    apply(&mut editor, &set_range("walk", "frame-1", "frame-2"));
    for fix in [change_range("walk", "walk", "frame-2", "frame-2"), delete_range("walk")] {
        assert_eq!(answer(&mut editor, DELETE_FIRST).expect_err("an end").error, EditorError::InvalidReference);
        apply(&mut editor, &fix);
        apply(&mut editor, DELETE_FIRST);
        for _ in 0..2 {
            editor.step(Direction::Undo).expect("undo");
        }
    }
}

#[test]
fn req_017_a_range_can_be_set_exactly_when_a_file_with_it_can_be_opened() {
    let mut base = editor(1, 1);
    apply(&mut base, SECOND);
    apply(&mut base, &json!({"op": "add_frame", "after": known_ids("frame-2"), "id": known_ids("layer-9")}).to_string());
    apply(&mut base, &set_range("walk", "frame-1", "frame-2"));
    let ends = ["frame-1", "frame-2", "layer-9", "layer-1"];
    let long = "x".repeat(301);
    let mut accepted = 0;
    for name in ["walk", "Walk", "", "\t\u{3000}", "歩く", &long, &long[1..]] {
        for (from, to) in ends.iter().flat_map(|from| ends.iter().map(move |to| (from, to))) {
            let mut editor = Editor::new(base.project().clone());
            let edited = answer(&mut editor, &set_range(name, from, to)).map(|_| editor.project().clone()).map_err(|_| ());
            let mut document: Value = serde_json::from_str(&base.project().to_json().expect("save")).expect("JSON");
            let added = json!({"name": name, "from": known_ids(from), "to": known_ids(to)});
            document["images"][0]["ranges"].as_array_mut().expect("ranges").push(added);
            accepted += usize::from(edited.is_ok());
            assert_eq!(edited, Project::from_json(document.to_string()).map_err(|_| ()), "{name:?} from {from} to {to}");
        }
    }
    assert_eq!(accepted, 18, "three usable names with the six ordered pairs of known frames");
}
