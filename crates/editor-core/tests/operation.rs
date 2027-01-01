#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/patch.rs"]
mod patching;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, ChangeSet, Direction, Editor, EditorError, Operation, Project, Rejection};
use ids::{known_ids, known_project};
use patching::apply_patch;
use serde_json::json;

const COLORS: [[u8; 4]; 4] = [[0; 4], [255; 4], [128; 4], [64; 4]];

fn editor(width: u32, height: u32) -> Editor {
    Editor::new(known_project(&project::project_with_image("Star", width, height, &COLORS)))
}

fn parse(json: &str) -> Result<Operation, serde_json::Error> {
    serde_json::from_str(&known_ids(json))
}

fn answer(editor: &mut Editor, json: &str) -> Result<ChangeSet, Rejection> {
    parse(json).expect("a well-formed operation").apply(editor)
}

fn apply(editor: &mut Editor, json: &str) -> Result<ChangeSet, EditorError> {
    answer(editor, json).map_err(|rejection| rejection.error)
}

fn pixels(editor: &Editor) -> &[u8] {
    editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer")
}

#[test]
fn req_012_set_pixels_writes_a_block_that_one_undo_removes() {
    let mut editor = editor(4, 3);
    let change = apply(&mut editor, r#"{"op":"set_pixels","layer":"layer-1","x":1,"y":1,"rows":["0102","0301"]}"#).expect("a block");
    assert_eq!(pixels(&editor), [0, 0, 0, 0, 0, 1, 2, 0, 0, 3, 1, 0], "rows start at x, y");
    assert_eq!((change.revision, change.can_undo), (1, true), "one revision for the whole block");
    editor.step(Direction::Undo).expect("one undo");
    assert_eq!(pixels(&editor), [0; 12], "the whole block is gone");
}

#[test]
fn req_012_set_pixels_erases_with_00_and_keeps_pixels_under_two_dots() {
    let mut editor = editor(4, 1);
    apply(&mut editor, r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["01010101"]}"#).expect("a base row");
    apply(&mut editor, r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["00..02.."]}"#).expect("a sparse row");
    assert_eq!(pixels(&editor), [0, 1, 2, 1], "00 erases and .. keeps");
    editor.step(Direction::Undo).expect("one undo");
    assert_eq!(pixels(&editor), [1; 4], "the base row is back");
}

#[test]
fn req_028_set_pixels_counts_kept_pixels_toward_the_batch_limit() {
    let mut editor = editor(100, 137);
    for (width, height, expected) in [(100, 100, Ok(1)), (73, 137, Err(EditorError::ResourceLimit))] {
        let mut rows = vec!["..".repeat(width); height];
        rows[0].replace_range(..2, "01");
        let json = format!(r#"{{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":{rows:?}}}"#);
        assert_eq!(apply(&mut editor, &json).map(|change| change.revision), expected, "{width}×{height} pixels");
    }
    assert_eq!(editor.revision(), 1, "the refused block changes nothing");
}

#[test]
fn req_027_a_block_of_pixels_that_is_refused_says_what_fits() {
    let mut editor = editor(137, 101);
    let limit = "at most 10000 pixels fit in one call, and at most 1024 on each side; use a smaller area, or split it into several calls";
    let outside = "a part of the area is outside the image, which is 137 × 101 pixels; x and y count from 0";
    for (x, y, width, height, error, message) in [
        (0, 0, 137, 73, EditorError::ResourceLimit, limit),
        (0, 0, 1025, 1, EditorError::ResourceLimit, limit),
        (0, 0, 1, 1025, EditorError::ResourceLimit, limit),
        (136, 0, 2, 1, EditorError::OutsideImage, outside),
        (0, 101, 1, 1, EditorError::OutsideImage, outside),
        (u32::MAX, u32::MAX, 2, 2, EditorError::OutsideImage, outside),
        (1, 0, 137, 73, EditorError::OutsideImage, outside),
    ] {
        let rows = vec!["01".repeat(width); height];
        let refusal = answer(&mut editor, &format!(r#"{{"op":"set_pixels","layer":"layer-1","x":{x},"y":{y},"rows":{rows:?}}}"#)).expect_err("too much");
        assert_eq!((refusal.error, refusal.message.as_str()), (error, message), "{width}×{height} pixels at [{x}, {y}]");
    }
    assert_eq!(editor.revision(), 0, "nothing is written");
}

#[test]
fn req_027_set_pixels_refuses_a_block_reaching_outside_even_with_kept_pixels() {
    let mut editor = editor(2, 2);
    for (x, y, rows) in [(1, 0, r#"["01.."]"#), (0, 1, r#"["01",".."]"#), (u32::MAX, 0, r#"["0101"]"#), (0, u32::MAX, r#"["01","01"]"#)] {
        let json = format!(r#"{{"op":"set_pixels","layer":"layer-1","x":{x},"y":{y},"rows":{rows}}}"#);
        assert_eq!(apply(&mut editor, &json), Err(EditorError::OutsideImage), "{json}");
        assert_eq!((pixels(&editor), editor.revision()), ([0; 4].as_slice(), 0), "nothing is written");
    }
}

#[test]
fn req_012_a_mistake_in_rows_names_the_row_and_what_is_wrong_with_it() {
    for (rows, reason) in [
        ("[]", "rows needs at least one pixel"),
        (r#"[""]"#, "rows needs at least one pixel"),
        (r#"["",""]"#, "rows needs at least one pixel"),
        (r#"["010101","010101","0101"]"#, "rows[2] is 4 characters long but rows[0] is 6; every row needs the same number of pixels, two characters each"),
        (r#"["01","010"]"#, "rows[1] is 3 characters long but rows[0] is 2; every row needs the same number of pixels, two characters each"),
        (r#"["0101","01é1"]"#, r#"rows[1] has "é" as pixel 1, counting from 0; write two hex digits, or .. to keep the pixel"#),
        (r#"["0101","010G"]"#, r#"rows[1] has "0G" as pixel 1, counting from 0; write two hex digits, or .. to keep the pixel"#),
        (r#"["0"]"#, r#"rows[0] has "0" as pixel 0, counting from 0; write two hex digits, or .. to keep the pixel"#),
    ] {
        let operation = format!(r#"{{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":{rows}}}"#);
        let project = project::project_with_image("Star", 3, 3, &[[0; 4], [9, 9, 9, 255]]);
        let refusal = apply_patch(project, known_ids(&format!(r#"{{"operations":[{operation}]}}"#))).err().expect("a mistake");
        assert_eq!((refusal.error, refusal.operation), (EditorError::InvalidInput, Some(0)), "{rows}");
        assert!(refusal.message.starts_with(reason), "{rows}: {}", refusal.message);
    }
}

#[test]
fn req_027_refuses_rows_that_are_not_equally_long_lists_of_two_hex_digits() {
    for rows in [r#"["0"]"#, r#"["0G"]"#, r#"["+1"]"#, r#"["0."]"#, r#"["é"]"#, r#"["0101","01"]"#, r#"["01","0101"]"#, "[1]"] {
        let json = format!(r#"{{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":{rows}}}"#);
        assert!(parse(&json).is_err(), "{rows} is refused");
    }
}

#[test]
fn req_012_each_shape_draws_its_pixels_as_one_undo_step() {
    for (shape, expected) in [
        (r#""op":"draw_line","from":[3,2],"to":[1,0],"color":2"#, [1, 2, 1, 1, 1, 1, 2, 1, 1, 1, 1, 2]),
        (r#""op":"draw_rectangle","from":[2,2],"to":[0,0],"color":2"#, [2, 2, 2, 1, 2, 1, 2, 1, 2, 2, 2, 1]),
        (r#""op":"flood_fill","at":[3,1],"color":0"#, [0; 12]),
    ] {
        let mut editor = editor(4, 3);
        apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#).expect("a base color");
        let change = apply(&mut editor, &format!(r#"{{"layer":"layer-1",{shape}}}"#)).expect("a shape");
        assert_eq!(pixels(&editor), expected, "{shape}");
        assert_eq!(change.revision, 2, "one revision for {shape}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(pixels(&editor), [1; 12], "one undo removes {shape}");
    }
}

#[test]
fn req_012_refuses_unknown_missing_and_mistyped_arguments() {
    for json in [
        r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[1,1],"color":1,"width":2}"#,
        r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"color":1}"#,
        r#"{"op":"draw_line","layer":"layer-1","from":[0,0,0],"to":[1,1],"color":1}"#,
        r#"{"op":"draw_line","layer":"layer-1","from":[-1,0],"to":[1,1],"color":1}"#,
        r#"{"op":"draw_line","layer":"layer-1","from":[0,0],"to":[1,1],"color":256}"#,
        r#"{"op":"draw_circle","layer":"layer-1"}"#,
        r#"{"op":{"draw_circle":null},"layer":"layer-1"}"#,
        r#"{"op":"copy_region","layer":"layer-1","x":0,"y":0,"width":1,"height":1,"to":[0,0],"transform":{"flip_x":null}}"#,
        r#"{"op":"copy_region","layer":"layer-1","x":0,"y":0,"width":1,"height":1,"to":[0,0],"transform":"flip"}"#,
        r#"{"layer":"layer-1"}"#,
    ] {
        assert!(parse(json).is_err(), "{json} is refused");
    }
}

#[test]
fn req_012_a_filled_rectangle_covers_its_inside_in_either_corner_order_and_erases_with_zero() {
    let mut editor = editor(4, 3);
    for (from, to, color, expected) in [([2, 2], [0, 0], 2, [2, 2, 2, 0, 2, 2, 2, 0, 2, 2, 2, 0]), ([1, 0], [3, 1], 0, [2, 0, 0, 0, 2, 0, 0, 0, 2, 2, 2, 0])] {
        let before = pixels(&editor).to_vec();
        apply(&mut editor, &format!(r#"{{"op":"draw_rectangle","layer":"layer-1","from":{from:?},"to":{to:?},"color":{color},"filled":true}}"#))
            .expect("a filled rectangle");
        assert_eq!(pixels(&editor), expected, "{from:?} to {to:?}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(pixels(&editor), before, "one undo restores the image");
        editor.step(Direction::Redo).expect("one redo");
    }
}

#[test]
fn req_027_a_filled_rectangle_refuses_corners_outside_and_missing_colors() {
    let mut editor = editor(2, 2);
    for (to, color, error) in [
        ([2, 1], 1, EditorError::OutsideImage),
        ([1, 2], 1, EditorError::OutsideImage),
        ([u32::MAX, u32::MAX], 1, EditorError::ResourceLimit),
        ([1, 1], 4, EditorError::IndexOutsidePalette),
    ] {
        let json = format!(r#"{{"op":"draw_rectangle","layer":"layer-1","from":[0,0],"to":{to:?},"color":{color},"filled":true}}"#);
        assert_eq!(apply(&mut editor, &json), Err(error), "{json}");
        assert_eq!((pixels(&editor), editor.revision()), ([0; 4].as_slice(), 0), "nothing is written");
    }
}

#[test]
fn req_012_copy_region_flips_in_place_as_one_undo_step() {
    for (transform, expected) in [("flip_x", [2, 1, 3, 0, 3, 3]), ("flip_y", [3, 0, 3, 1, 2, 3]), ("rotate_right", [3, 1, 3, 0, 2, 3])] {
        let mut editor = editor(3, 2);
        apply(&mut editor, r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["010203","030003"]}"#).expect("a pattern");
        let change = apply(
            &mut editor,
            &format!(r#"{{"op":"copy_region","layer":"layer-1","x":0,"y":0,"width":2,"height":2,"to":[0,0],"transform":"{transform}","erase_source":true}}"#),
        )
        .expect("an in-place transform");
        assert_eq!(pixels(&editor), expected, "{transform}");
        assert_eq!(change.revision, 2, "one revision for {transform}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(pixels(&editor), [1, 2, 3, 3, 0, 3], "one undo restores the original");
    }
}

#[test]
fn req_012_copy_region_keeps_pixels_under_zero_and_clips_at_the_edges() {
    for (options, expected) in [
        (r#""to":[2,0]"#, [1, 0, 1, 3, 2]),
        (r#""to":[2,0],"transform":null,"erase_source":true"#, [0, 0, 1, 3, 2]),
        (r#""to":[2,0],"transform":"flip_x""#, [1, 0, 3, 1, 2]),
        (r#""to":[-1,0],"transform":"flip_x""#, [1, 0, 3, 3, 2]),
        (r#""to":[4,0]"#, [1, 0, 3, 3, 1]),
    ] {
        let mut editor = editor(5, 1);
        apply(&mut editor, r#"{"op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["0100030302"]}"#).expect("a pattern");
        apply(&mut editor, &format!(r#"{{"op":"copy_region","layer":"layer-1","x":0,"y":0,"width":2,"height":1,{options}}}"#)).expect("a copy");
        assert_eq!(pixels(&editor), expected, "{options}");
    }
}

#[test]
fn req_012_copy_region_says_the_size_of_the_image_when_the_source_reaches_outside_it() {
    let mut editor = editor(5, 1);
    let outside = "a part of the area is outside the image, which is 5 × 1 pixels; x and y count from 0";
    for (x, y, width, height, error, message) in [
        (4, 0, 2, 1, EditorError::OutsideImage, Some(outside)),
        (0, 1, 1, 1, EditorError::OutsideImage, Some(outside)),
        (0, 0, 1024, 1, EditorError::OutsideImage, Some(outside)),
        (0, 0, 1025, 1, EditorError::OutsideImage, Some(outside)),
        (0, 0, 1, 1025, EditorError::OutsideImage, Some(outside)),
        (u32::MAX, u32::MAX, u32::MAX, u32::MAX, EditorError::OutsideImage, Some(outside)),
        (0, 0, 0, 1, EditorError::InvalidDimensions, None),
        (9, 0, 1, 0, EditorError::InvalidDimensions, None),
        (0, 0, 0, 1025, EditorError::ResourceLimit, None),
    ] {
        let json = format!(r#"{{"op":"copy_region","layer":"layer-1","x":{x},"y":{y},"width":{width},"height":{height},"to":[0,0]}}"#);
        let refusal = answer(&mut editor, &json).expect_err("a source that does not fit");
        assert_eq!(refusal.error, error, "{json}");
        assert!(message.is_none_or(|message| refusal.message == message), "{json}: {}", refusal.message);
    }
    assert_eq!((pixels(&editor), editor.revision()), ([0; 5].as_slice(), 0), "nothing is written");
}

fn layers(editor: &Editor) -> Vec<String> {
    editor.project().images()[0].layers().iter().map(|layer| format!("{} {} {}", layer.name, layer.visible, layer.locked)).collect()
}

#[test]
fn req_012_each_layer_operation_is_one_undo_step() {
    const BOTTOM: &str = "Layer 1 true false";
    const TOP: &str = "Layer 2 true false";
    for (operation, expected) in [
        (r#""op":"add_layer","above":"layer-1""#, vec![BOTTOM, "Layer 3 true false", TOP]),
        (r#""op":"delete_layer","layer":"layer-1""#, vec![TOP]),
        (r#""op":"update_layer","layer":"layer-1","change":{"name":"Line art"}"#, vec!["Line art true false", TOP]),
        (r#""op":"update_layer","layer":"layer-1","change":{"visible":false}"#, vec!["Layer 1 false false", TOP]),
        (r#""op":"update_layer","layer":"layer-1","change":{"locked":true}"#, vec!["Layer 1 true true", TOP]),
        (r#""op":"update_layer","layer":"layer-1","change":{"position":1}"#, vec![TOP, BOTTOM]),
    ] {
        let mut editor = editor(1, 1);
        apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a second layer");
        let change = apply(&mut editor, &format!("{{{operation}}}")).expect("a layer operation");
        assert_eq!(layers(&editor), expected, "{operation}");
        assert_eq!(change.revision, 2, "one revision for {operation}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(layers(&editor), [BOTTOM, TOP], "one undo reverts {operation}");
    }
}

#[test]
fn req_012_a_layer_keeps_its_id_as_the_target_after_the_order_changes() {
    let mut editor = editor(1, 1);
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a second layer");
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-1","change":{"position":1}}"#).expect("the first layer moves up");
    apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#).expect("a fill by ID");
    assert_eq!(
        [0, 1].map(|position| editor.project().images()[0].pixels(CelPosition { frame: 0, layer: position })),
        [Some(&[0][..]), Some(&[1][..])],
        "the moved layer is painted"
    );
}

#[test]
fn req_012_update_layer_refuses_two_changes_at_once() {
    for change in [r#"{"visible":false,"locked":true}"#, "{}", r#"{"opacity":1}"#, r#"{"name":1}"#, r#""visible""#] {
        let json = format!(r#"{{"op":"update_layer","layer":"layer-1","change":{change}}}"#);
        let error = parse(&json).expect_err(change).to_string();
        assert!(error.contains("change takes exactly one property"), "{change}: {error}");
    }
}

#[test]
fn req_012_each_color_operation_is_one_undo_step() {
    for (operation, expected) in [
        (r##""op":"set_color","index":3,"rgba":"#12abEF80""##, vec![COLORS[0], COLORS[1], COLORS[2], [0x12, 0xAB, 0xEF, 0x80]]),
        (r#""op":"delete_color","index":1"#, vec![COLORS[0], COLORS[2], COLORS[3]]),
        (r##""op":"add_color","rgba":"#00000000""##, [&COLORS[..], &[[0; 4]]].concat()),
    ] {
        let mut editor = editor(1, 1);
        let change = apply(&mut editor, &format!("{{{operation}}}")).expect("a color operation");
        assert_eq!(editor.project().images()[0].colors(), expected, "{operation}");
        assert_eq!(change.revision, 1, "one revision for {operation}");
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(editor.project().images()[0].colors(), COLORS, "one undo reverts {operation}");
    }
}

#[test]
fn req_027_refuses_colors_that_are_not_written_as_rrggbbaa() {
    for rgba in ["12345678", "#123456", "#1234567", "#123456789", "#+1234567", "#1234567G", "#é23456"] {
        assert!(parse(&format!(r#"{{"op":"add_color","rgba":"{rgba}"}}"#)).is_err(), "{rgba} is refused");
    }
}

#[test]
fn req_028_a_refused_operation_leaves_the_project_history_and_revision_as_they_were() {
    let mut editor = editor(2, 1);
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a second layer");
    apply(&mut editor, r#"{"op":"update_layer","layer":"layer-2","change":{"locked":true}}"#).expect("a locked layer");
    apply(&mut editor, r#"{"op":"flood_fill","layer":"layer-1","at":[0,0],"color":1}"#).expect("a fill");
    editor.step(Direction::Undo).expect("a redo is available");
    let before = editor.project().clone();
    let state = editor.change_set();
    let too_long = format!(r#""op":"add_layer","above":"layer-1","name":"{}""#, "a".repeat(301));
    for (operation, error) in [
        (too_long.as_str(), EditorError::NameTooLong),
        (r#""op":"add_layer","above":"layer-1","name":"""#, EditorError::InvalidLayerName),
        (r#""op":"add_layer","above":"layer-1","name":" ""#, EditorError::InvalidLayerName),
        (r#""op":"set_pixels","layer":"layer-2","x":0,"y":0,"rows":["01"]"#, EditorError::LayerLocked),
        (r#""op":"set_pixels","layer":"layer-1","x":0,"y":0,"rows":["0104"]"#, EditorError::IndexOutsidePalette),
        (r#""op":"draw_line","layer":"layer-1","from":[0,0],"to":[2,0],"color":1"#, EditorError::OutsideImage),
        (r#""op":"draw_rectangle","layer":"layer-2","from":[0,0],"to":[1,0],"color":1,"filled":true"#, EditorError::LayerLocked),
        (r#""op":"flood_fill","layer":"layer-9","at":[0,0],"color":1"#, EditorError::InvalidReference),
        (r#""op":"copy_region","layer":"layer-1","x":1,"y":0,"width":2,"height":1,"to":[0,0]"#, EditorError::OutsideImage),
        (r#""op":"copy_region","layer":"layer-2","x":0,"y":0,"width":1,"height":1,"to":[1,0],"erase_source":true"#, EditorError::LayerLocked),
        (r#""op":"add_layer","above":"layer-9""#, EditorError::InvalidReference),
        (r#""op":"delete_layer","layer":"layer-2""#, EditorError::LayerLocked),
        (r#""op":"update_layer","layer":"layer-1","change":{"name":" "}"#, EditorError::InvalidLayerName),
        (r#""op":"update_layer","layer":"layer-1","change":{"position":2}"#, EditorError::InvalidReference),
        (r##""op":"set_color","index":0,"rgba":"#00000000""##, EditorError::InvalidPalette),
        (r##""op":"set_color","index":4,"rgba":"#00000000""##, EditorError::IndexOutsidePalette),
        (r#""op":"delete_color","index":0"#, EditorError::InvalidPalette),
        (r#""op":"delete_color","index":4"#, EditorError::IndexOutsidePalette),
    ] {
        assert_eq!(apply(&mut editor, &format!("{{{operation}}}")), Err(error), "{operation}");
        assert_eq!(editor.project(), &before, "the project after {operation}");
        assert_eq!(editor.change_set(), state, "the revision and history after {operation}");
    }
    editor.step(Direction::Redo).expect("the redo survives");
    assert_eq!(pixels(&editor), [1, 1], "the redo restores the fill");
}

#[test]
fn req_012_an_unknown_layer_id_is_named_in_the_message() {
    for operation in [r#"{"op":"add_layer","above":"layer-9"}"#, r#"{"op":"flood_fill","layer":"layer-9","at":[0,0],"color":1}"#] {
        let rejection = answer(&mut editor(1, 1), operation).expect_err("there is no such layer");
        assert_eq!((rejection.operation, rejection.error), (None, EditorError::InvalidReference), "a single operation has no number");
        assert_eq!(
            rejection.message,
            known_ids(r#"no layer has the ID "layer-9"; use a layer ID from get_project or validate"#),
            "the caller learns which argument to fix"
        );
    }
}

#[test]
fn req_012_a_layer_position_out_of_range_is_refused_with_the_usable_range() {
    let move_to = |editor: &mut Editor, position: usize| {
        let text = format!(r#"{{"op":"update_layer","layer":"layer-1","change":{{"position":{position}}}}}"#);
        answer(editor, &text).map(|_| ()).map_err(|rejection| (rejection.error, rejection.message))
    };
    let refused = |text: &str| Err((EditorError::InvalidReference, text.to_owned()));
    let mut editor = editor(1, 1);
    assert_eq!(move_to(&mut editor, 1), refused("position 1 is out of range; use 0 (bottom) to 0 (top)"), "one layer");
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a second layer");
    assert_eq!(move_to(&mut editor, 2), refused("position 2 is out of range; use 0 (bottom) to 1 (top)"), "one past the top");
    assert_eq!(move_to(&mut editor, 1), Ok(()), "the top itself");
}

#[test]
fn req_012_an_added_layer_takes_the_id_it_is_given_or_a_new_uuid() {
    let mut editor = editor(1, 1);
    let ids = |editor: &Editor| editor.project().images()[0].layers().iter().map(|layer| serde_json::to_value(layer.id).expect("an ID")).collect::<Vec<_>>();
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a chosen ID");
    for omitted in [r#"{"op":"add_layer","above":"layer-2"}"#, r#"{"op":"add_layer","above":"layer-2","id":null}"#] {
        apply(&mut editor, omitted).expect("an ID of its own");
    }
    let ids = ids(&editor);
    assert_eq!(ids[..2], [known_ids("layer-1"), known_ids("layer-2")], "the given ID");
    for id in &ids[2..] {
        let id = id.as_str().expect("a string");
        assert_eq!((id.len(), id.as_bytes()[14], ids.iter().filter(|other| *other == id).count()), (36, b'4', 1), "{id} is a new random UUID");
    }
}

#[test]
fn req_010_an_added_layer_takes_the_name_it_is_given_or_the_next_number() {
    let longest = "あ".repeat(100);
    for (name, expected) in
        [(json!(null), "Layer 2"), (json!("Sky"), "Sky"), (json!(" Sky "), " Sky "), (json!("Layer 1"), "Layer 1"), (json!(longest), longest.as_str())]
    {
        let mut editor = editor(1, 1);
        let change = apply(&mut editor, &json!({"op": "add_layer", "above": known_ids("layer-1"), "name": name}).to_string()).expect("a named layer");
        assert_eq!(change.revision, 1, "{name}: one change");
        let named = ["Layer 1 true false".to_owned(), format!("{expected} true false")];
        assert_eq!(layers(&editor), named);
        editor.step(Direction::Undo).expect("one undo");
        assert_eq!(layers(&editor), named[..1], "{name}: one undo takes the layer and its name back");
        editor.step(Direction::Redo).expect("one redo");
        assert_eq!(layers(&editor), named, "{name}: with its name");
    }
}

#[test]
fn req_012_adding_a_layer_with_an_id_in_use_is_refused_with_the_way_out() {
    let mut editor = editor(1, 1);
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#).expect("a second layer");
    apply(&mut editor, r#"{"op":"add_layer","above":"layer-2"}"#).expect("a third layer");
    editor.step(Direction::Undo).expect("a redo is available");
    let before = (editor.project().clone(), editor.change_set());
    for (taken, written) in [("layer-1", known_ids("layer-1")), ("layer-2", known_ids("layer-2").replace('-', "").to_uppercase())] {
        let rejection = answer(&mut editor, &format!(r#"{{"op":"add_layer","above":"layer-1","id":"{written}"}}"#)).expect_err(taken);
        assert_eq!(rejection.error, EditorError::InvalidReference, "the same kind as other unusable IDs");
        assert_eq!(rejection.message, known_ids(&format!(r#"a layer already has the ID "{taken}"; leave id out or use a new UUID"#)), "what to do next");
        assert_eq!((editor.project().clone(), editor.change_set()), before, "nothing changes for {written}");
    }
    editor.step(Direction::Redo).expect("the redo survives");
}

#[test]
fn req_005_the_id_of_a_deleted_or_undone_layer_can_be_used_again_without_ever_being_there_twice() {
    const ADD: &str = r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#;
    let mut editor = editor(1, 1);
    apply(&mut editor, ADD).expect("add");
    editor.step(Direction::Undo).expect("take it back");
    apply(&mut editor, ADD).expect("the undone layer is gone for good");
    apply(&mut editor, r#"{"op":"delete_layer","layer":"layer-2"}"#).expect("delete");
    apply(&mut editor, ADD).expect("the deleted layer waits in the history");
    let layers = |editor: &Editor| editor.project().images()[0].layers().len();
    for (steps, direction) in [([1, 2, 1], Direction::Undo), ([2, 1, 2], Direction::Redo)] {
        for expected in steps {
            editor.step(direction).expect("a step");
            assert_eq!(layers(&editor), expected, "one layer of that ID comes or goes with each step");
            assert_eq!(Project::from_json(editor.project().to_json().expect("save")).as_ref(), Ok(editor.project()), "loading refuses equal IDs");
        }
    }
}

#[test]
fn req_012_refuses_ids_that_are_not_uuids() {
    for operation in
        [r#""op":"delete_layer","layer":"sky""#, r#""op":"add_layer","above":"layer-1","id":"Layer 2""#, r#""op":"add_layer","above":"layer-1","id":"""#]
    {
        let error = parse(&format!("{{{operation}}}")).expect_err(operation).to_string();
        assert!(error.contains("UUID"), "{operation}: {error}");
    }
}

#[test]
fn req_031_a_color_in_use_is_kept_and_the_refusal_names_the_layers_and_the_first_frame() {
    let mut editor = editor(2, 1);
    for operation in [
        r#"{"op":"add_frame","after":"frame-1","id":"frame-2"}"#,
        r#"{"op":"add_layer","above":"layer-1","id":"layer-2"}"#,
        r#"{"op":"add_layer","above":"layer-2","id":"layer-3"}"#,
        r#"{"op":"draw_line","frame":"frame-2","layer":"layer-1","from":[0,0],"to":[0,0],"color":1}"#,
        r#"{"op":"draw_line","frame":"frame-2","layer":"layer-2","from":[1,0],"to":[1,0],"color":1}"#,
        r#"{"op":"update_layer","layer":"layer-1","change":{"locked":true}}"#,
        r#"{"op":"update_layer","layer":"layer-2","change":{"visible":false}}"#,
    ] {
        apply(&mut editor, operation).expect(operation);
    }
    let before = (editor.project().clone(), editor.change_set());
    let rejection = answer(&mut editor, r#"{"op":"delete_color","index":1}"#).expect_err("two layers use it");
    assert_eq!(rejection.error, EditorError::InvalidReference, "as for a frame or an image in use");
    assert_eq!(rejection.message, r#"color 1 is used on "Layer 1", "Layer 2", first in frame 2 of 2; repaint those pixels before deleting it"#);
    assert_eq!((editor.project().clone(), editor.change_set()), before, "nothing changes");
}
