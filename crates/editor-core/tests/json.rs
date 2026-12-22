#![cfg(test)]

use editor_core::{Command, Editor, EditorError, Project};
use serde_json::{Value, json};

fn example() -> &'static str {
    let (_, block) = include_str!("../../../docs/file-format.md").split_once("```json\n").expect("the JSON example");
    block.split_once("\n```").expect("the end of the example").0
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

fn modified(path: &str, value: Value) -> String {
    let mut document = parse(example());
    *document.pointer_mut(path).expect("an existing field") = value;
    document.to_string()
}

#[test]
fn the_documented_json_v1_example_round_trips_without_losing_data() {
    let project = Project::from_json(example()).expect("load the documented example");
    assert_eq!(project.pixels(), [2, 0, 1, 1, 2, 0], "the example's row-major indices");
    assert_eq!(project.colors(), [[0; 4], [51, 68, 85, 255], [170, 187, 204, 128]], "all RGBA bytes");
    let json = project.to_json().expect("save the example");
    assert_eq!(parse(&json), parse(example()), "every field agrees with the published format");
    assert_eq!(Project::from_json(&json).expect("load again"), project, "the entire project survives");
}

#[test]
fn json_colors_require_a_hash_and_exactly_eight_hex_digits() {
    for color in ["#123", "#012345678", "#+1234567", "12345678", "#112233GG", "#🌟1234"] {
        let json = modified("/palettes/0/colors/1", json!(color));
        assert!(Project::from_json(&json).is_err(), "{color} is not #RRGGBBAA");
    }
}

#[test]
fn loading_json_rejects_unsupported_schema_versions() {
    for version in [0, 2] {
        let json = modified("/schema_version", json!(version));
        assert_eq!(Project::from_json(&json), Err(EditorError::UnsupportedFormat), "version {version} is unsupported");
    }
}

#[test]
fn loading_json_rejects_unknown_fields_at_every_level() {
    for path in ["", "/palettes/0", "/images/0", "/images/0/layers/0", "/images/0/frames/0", "/images/0/frames/0/cels/0"] {
        let mut document = parse(example());
        document.pointer_mut(path).expect("an object in the example")["unexpected"] = json!(0);
        assert!(Project::from_json(&document.to_string()).is_err(), "unexpected field at {path}");
    }
}

#[test]
fn loading_json_rejects_palettes_outside_the_project_rules() {
    for colors in [json!(["#00000001", "#11223344", "#FFFFFFFF"]), json!([]), json!(vec!["#00000000"; 257])] {
        let json = modified("/palettes/0/colors", colors);
        assert!(Project::from_json(&json).is_err(), "the same palette rules apply on load and creation");
    }
}

#[test]
fn loading_json_rejects_zero_or_oversized_image_dimensions() {
    for (path, dimension, expected) in [
        ("/images/0/width", 1025, EditorError::ResourceLimit),
        ("/images/0/height", u32::MAX, EditorError::ResourceLimit),
        ("/images/0/width", 0, EditorError::InvalidDimensions),
    ] {
        assert_eq!(Project::from_json(&modified(path, json!(dimension))), Err(expected), "invalid {path}");
    }
}

#[test]
fn loading_json_rejects_pixel_arrays_that_do_not_match_the_image_size() {
    for pixels in [json!(vec![0; 5]), json!(vec![0; 7])] {
        let json = modified("/images/0/frames/0/cels/0/pixels", pixels);
        assert!(Project::from_json(&json).is_err(), "exactly six pixels are required");
    }
}

#[test]
fn loading_json_rejects_an_index_outside_the_image_palette() {
    let json = modified("/images/0/frames/0/cels/0/pixels/5", json!(3));
    assert_eq!(Project::from_json(&json), Err(EditorError::IndexOutsidePalette), "index 3 has no entry");
}

#[test]
fn loading_json_rejects_dangling_palette_and_layer_references() {
    for path in ["/images/0/palette_id", "/images/0/frames/0/cels/0/layer_id"] {
        assert!(Project::from_json(&modified(path, json!("missing"))).is_err(), "dangling {path}");
    }
}

#[test]
fn oversized_json_is_rejected_before_parsing() {
    let mut text = example().to_owned();
    text.push_str(&" ".repeat(16 * 1024 * 1024 - text.len()));
    Project::from_json(&text).expect("exactly 16 MiB is allowed");
    text.push('!');
    assert_eq!(Project::from_json(&text), Err(EditorError::ResourceLimit), "the byte limit precedes the trailing syntax error");
}

#[test]
fn json_objects_cannot_be_replaced_by_positional_arrays() {
    let document = parse(example());
    let array = json!([1, "project-1", "星", document["palettes"], document["images"]]);
    assert!(Project::from_json(&array.to_string()).is_err(), "project keys are mandatory");
    let layer = modified("/images/0/layers/0", json!(["layer-1"]));
    assert!(Project::from_json(&layer).is_err(), "nested objects also require keys");
}

#[test]
fn loading_json_rejects_duplicate_ids_and_missing_or_extra_objects() {
    let document = parse(example());
    for path in ["/palettes", "/images", "/images/0/layers", "/images/0/frames", "/images/0/frames/0/cels"] {
        let entry = &document.pointer(path).expect("a collection")[0];
        for invalid in [json!([]), json!([entry, entry])] {
            assert!(Project::from_json(&modified(path, invalid)).is_err(), "{path} requires exactly one entry");
        }
    }
}

#[test]
fn a_failed_json_load_leaves_the_active_project_revision_and_history_intact() {
    let mut editor = Editor::new(Project::from_json(example()).expect("a project"));
    editor.apply(&[Command::Point { x: 0, y: 0, color: 0 }]).expect("an edit to undo");
    editor.apply(&[Command::Point { x: 0, y: 1, color: 0 }]).expect("an edit to redo");
    editor.undo().expect("leave both history directions available");
    let before = editor.project().clone();
    let revision = editor.revision();

    let broken = modified("/images/0/palette_id", json!("missing"));
    for input in ["{", "{}", &broken] {
        let replacement = Project::from_json(input).map(Editor::new);
        assert!(replacement.is_err(), "invalid JSON cannot produce a replacement editor");
    }
    assert_eq!(editor.project(), &before, "the active project is intact");
    assert_eq!(editor.revision(), revision, "loading did not consume a revision");
    editor.redo().expect("redo remains available");
    assert_eq!(editor.project().pixels(), [0, 0, 1, 0, 2, 0], "redo restores the second edit");
    editor.undo().expect("undo the second edit");
    editor.undo().expect("the first edit is still in history");
    assert_eq!(editor.project().pixels(), [2, 0, 1, 1, 2, 0], "the original pixels are recoverable");
}

#[test]
fn loading_json_preserves_existing_string_ids_and_references() {
    let custom = example()
        .replace("palette-1", "sky")
        .replace("layer-1", "星空")
        .replace("frame-1", "frame-91")
        .replace("image-1", "image-7")
        .replace("project-1", "night");
    let project = Project::from_json(&custom).expect("non-default IDs");
    let saved = parse(&project.to_json().expect("save the project"));
    assert_eq!(saved, parse(&custom), "no ID was reassigned");
}

#[test]
fn json_v1_requires_one_integer_schema_version() {
    for text in [
        example().replace("\"schema_version\": 1,", ""),
        example().replace("\"schema_version\": 1,", "\"schema_version\": 1, \"schema_version\": 1,"),
        modified("/schema_version", json!("1")),
        modified("/schema_version", json!(1.0)),
    ] {
        assert!(Project::from_json(&text).is_err(), "missing, duplicate or non-integer version");
    }
}

#[test]
fn saving_json_cannot_produce_a_document_too_large_to_reload() {
    let name = "\0".repeat(3 * 1024 * 1024);
    let project = Project::new(&name, 1, 1, &[[0; 4]]).expect("a valid single pixel image");
    assert!(matches!(project.to_json(), Err(EditorError::ResourceLimit)), "escaped bytes count toward the JSON limit");
}

#[test]
fn a_json_round_trip_preserves_the_edited_projects_logical_data() {
    let project = Project::new("星 \"A\"", 3, 2, &[[1, 2, 3, 0], [4, 5, 6, 128]]).expect("a valid project");
    let mut editor = Editor::new(project);
    editor.apply(&[Command::Point { x: 2, y: 1, color: 1 }]).expect("an edit with history");

    let json = editor.project().to_json().expect("serialize the project");
    let restored = Project::from_json(&json).expect("read the saved project");
    assert_eq!(&restored, editor.project(), "all logical data survives");
    assert_eq!(restored.to_json().expect("serialize again"), json, "the encoding is deterministic");
    assert!(!json.contains("revision") && !json.contains("history"), "editor state stays out of the project file");
}
