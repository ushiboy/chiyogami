#![cfg(test)]

use editor_core::{Command, Edit, Editor, EditorError, LayerEdit, Project};
use serde_json::{Value, json};

fn documented_example(version: usize) -> &'static str {
    let block = include_str!("../../../docs/file-format.md").split("```json\n").nth(version).expect("the JSON example");
    block.split_once("\n```").expect("the end of the example").0
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

fn modified(path: &str, value: Value) -> String {
    let mut document = parse(documented_example(2));
    *document.pointer_mut(path).expect("an existing field") = value;
    document.to_string()
}

#[test]
fn req_006_rejects_a_version_one_project_as_unsupported() {
    assert_eq!(Project::from_json(documented_example(1)), Err(EditorError::UnsupportedFormat), "the P1 example is no longer supported");
}

#[test]
fn req_006_the_documented_json_v2_example_round_trips_without_losing_data() {
    let project = Project::from_json(documented_example(2)).expect("load the documented example");
    assert_eq!(project.pixels(0).expect("first layer"), [2, 0, 1, 1, 2, 0], "the example's row-major indices");
    assert_eq!(project.colors(), [[0; 4], [51, 68, 85, 255], [170, 187, 204, 128]], "all RGBA bytes");
    let json = project.to_json().expect("save the example");
    let compact = concat!(
        r#"{"schema_version":2,"id":"project-1","name":"星","#,
        r##""palettes":[{"id":"palette-1","colors":["#00000000","#334455FF","#AABBCC80"]}],"##,
        r#""images":[{"id":"image-1","width":3,"height":2,"palette_id":"palette-1","layers":[{"id":"layer-1","name":"Layer 1","visible":true,"locked":false}],"#,
        r#""frames":[{"id":"frame-1","cels":[{"layer_id":"layer-1","pixels":"020001010200"}]}]}]}"#,
    );
    assert_eq!(json, compact, "the documented order and compact encoding are stable");
    assert_eq!(parse(&json), parse(documented_example(2)), "every field agrees with the published format");
    assert_eq!(Project::from_json(&json).expect("load again"), project, "the entire project survives");
}

#[test]
fn req_006_rejects_blank_layer_names_in_v2() {
    for name in ["", " \t　"] {
        let json = modified("/images/0/layers/0/name", json!(name));
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidJson), "a layer name needs non-whitespace text");
    }
}

#[test]
fn json_colors_require_a_hash_and_exactly_eight_hex_digits() {
    for color in ["#123", "#012345678", "#+1234567", "12345678", "#112233GG", "#🌟1234"] {
        let json = modified("/palettes/0/colors/1", json!(color));
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidJson), "{color} is not #RRGGBBAA");
    }
}

#[test]
fn loading_json_rejects_unsupported_schema_versions() {
    for version in [0, 3, 99_999_999_999_i128, i128::from(u64::MAX), -1] {
        let json = modified("/schema_version", json!(version));
        assert_eq!(Project::from_json(&json), Err(EditorError::UnsupportedFormat), "version {version} is unsupported");
    }
}

#[test]
fn a_new_schema_version_takes_precedence_over_unknown_fields() {
    let mut document = parse(documented_example(2));
    document["schema_version"] = json!(3);
    document["new_field"] = json!(true);
    assert_eq!(Project::from_json(&document.to_string()), Err(EditorError::UnsupportedFormat), "v3 need not conform to v2");
}

#[test]
fn loading_json_rejects_unknown_fields_at_every_level() {
    for path in ["", "/palettes/0", "/images/0", "/images/0/layers/0", "/images/0/frames/0", "/images/0/frames/0/cels/0"] {
        let mut document = parse(documented_example(2));
        document.pointer_mut(path).expect("an object in the example")["unexpected"] = json!(0);
        assert_eq!(Project::from_json(&document.to_string()), Err(EditorError::InvalidJson), "unexpected field at {path}");
    }
}

#[test]
fn loading_json_rejects_palettes_outside_the_project_rules() {
    for colors in [json!(["#00000001", "#11223344", "#FFFFFFFF"]), json!([])] {
        let json = modified("/palettes/0/colors", colors);
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidPalette), "the same palette rules apply on load and creation");
    }
    let json = modified("/palettes/0/colors", json!(vec!["#00000000"; 257]));
    assert_eq!(Project::from_json(&json), Err(EditorError::ResourceLimit), "257 entries exceed the palette limit");
}

#[test]
fn req_027_loading_more_pixels_than_the_largest_image_reports_the_resource_limit() {
    let json = modified("/images/0/frames/0/cels/0/pixels", json!("00".repeat(1024 * 1024 + 1)));
    assert_eq!(Project::from_json(&json), Err(EditorError::ResourceLimit), "the pixel limit precedes the length mismatch");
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
fn req_006_rejects_pixel_strings_that_do_not_match_the_image_size() {
    for pixels in [json!(""), json!("00".repeat(5)), json!("00".repeat(7))] {
        let json = modified("/images/0/frames/0/cels/0/pixels", pixels);
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidDimensions), "exactly six pixels are required");
    }
}

#[test]
fn req_006_requires_two_ascii_hex_digits_per_pixel() {
    for pixels in [json!([2, 0, 1, 1, 2, 0]), json!("02000101020"), json!("02000101020G"), json!("0200010102é"), json!("0200010102+0")] {
        let json = modified("/images/0/frames/0/cels/0/pixels", pixels);
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidJson), "invalid pixel encoding");
    }
}

#[test]
fn req_006_loading_json_rejects_an_index_outside_the_image_palette() {
    let json = modified("/images/0/frames/0/cels/0/pixels", json!("020001010203"));
    assert_eq!(Project::from_json(&json), Err(EditorError::IndexOutsidePalette), "index 3 has no entry");
}

#[test]
fn loading_json_rejects_dangling_palette_and_layer_references() {
    for path in ["/images/0/palette_id", "/images/0/frames/0/cels/0/layer_id"] {
        assert_eq!(Project::from_json(&modified(path, json!("missing"))), Err(EditorError::InvalidReference), "dangling {path}");
    }
}

#[test]
fn oversized_json_is_rejected_before_parsing() {
    let mut text = documented_example(2).to_owned();
    text.push_str(&" ".repeat(16 * 1024 * 1024 - text.len()));
    Project::from_json(&text).expect("exactly 16 MiB is allowed");
    text.push('!');
    assert_eq!(Project::from_json(&text), Err(EditorError::ResourceLimit), "the byte limit precedes the trailing syntax error");
}

#[test]
fn json_objects_cannot_be_replaced_by_positional_arrays() {
    let document = parse(documented_example(2));
    let array = json!([2, "project-1", "星", document["palettes"], document["images"]]);
    assert_eq!(Project::from_json(&array.to_string()), Err(EditorError::InvalidJson), "project keys are mandatory");
    let layer = modified("/images/0/layers/0", json!(["layer-1", "Layer 1", true, false]));
    assert_eq!(Project::from_json(&layer), Err(EditorError::InvalidJson), "nested objects also require keys");
}

#[test]
fn loading_json_rejects_duplicate_ids_and_missing_or_extra_objects() {
    let document = parse(documented_example(2));
    for path in ["/palettes", "/images", "/images/0/layers", "/images/0/frames", "/images/0/frames/0/cels"] {
        let entry = &document.pointer(path).expect("a collection")[0];
        for invalid in [json!([]), json!([entry, entry])] {
            assert_eq!(Project::from_json(&modified(path, invalid)), Err(EditorError::InvalidJson), "{path} requires exactly one entry");
        }
    }
}

#[test]
fn req_027_a_failed_json_load_leaves_the_active_project_revision_and_history_intact() {
    let mut editor = Editor::new(Project::from_json(documented_example(2)).expect("a project"));
    editor.apply(Edit::Draw(0, &[Command::point((0, 0), 0)])).expect("an edit to undo");
    editor.apply(Edit::Draw(0, &[Command::point((0, 1), 0)])).expect("an edit to redo");
    editor.undo().expect("leave both history directions available");
    let before = editor.project().clone();
    let revision = editor.revision();

    let oversized = " ".repeat(16 * 1024 * 1024 + 1);
    let broken = modified("/images/0/palette_id", json!("missing"));
    for (input, error) in [
        (oversized.as_str(), EditorError::ResourceLimit),
        ("{", EditorError::InvalidJson),
        ("{}", EditorError::InvalidJson),
        (broken.as_str(), EditorError::InvalidReference),
    ] {
        let replacement = Project::from_json(input).map(Editor::new);
        assert_eq!(replacement.err(), Some(error), "invalid JSON cannot produce a replacement editor");
    }
    assert_eq!(editor.project(), &before, "the active project is intact");
    assert_eq!(editor.revision(), revision, "loading did not consume a revision");
    editor.redo().expect("redo remains available");
    assert_eq!(editor.project().pixels(0).expect("first layer"), [0, 0, 1, 0, 2, 0], "redo restores the second edit");
    editor.undo().expect("undo the second edit");
    editor.undo().expect("the first edit is still in history");
    assert_eq!(editor.project().pixels(0).expect("first layer"), [2, 0, 1, 1, 2, 0], "the original pixels are recoverable");
}

#[test]
fn loading_json_preserves_existing_string_ids_and_references() {
    let custom = documented_example(2)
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
fn req_006_json_v2_requires_one_integer_schema_version() {
    for text in [
        documented_example(2).replace("\"schema_version\": 2,", ""),
        documented_example(2).replace("\"schema_version\": 2,", "\"schema_version\": 2, \"schema_version\": 2,"),
        modified("/schema_version", json!("1")),
        modified("/schema_version", json!(1.0)),
    ] {
        assert_eq!(Project::from_json(&text), Err(EditorError::InvalidJson), "missing, duplicate or non-integer version");
    }
}

#[test]
fn req_027_a_name_alone_cannot_use_the_entire_json_budget() {
    let mut name = "星".repeat(16 * 1024 * 1024 / 3);
    name.push('x');
    assert_eq!(Project::new(&name, 1, 1, &[[0; 4]]).err(), Some(EditorError::ResourceLimit), "the document also needs space for the image");
    name.push('x');
    assert_eq!(Project::new(&name, 1, 1, &[[0; 4]]).err(), Some(EditorError::ResourceLimit), "one extra byte is rejected before copying");
}

#[test]
fn req_027_accepts_a_project_at_the_json_limit_but_rejects_one_more_byte_at_creation() {
    let create = |name: &str| Project::new(name, 1, 1, &[[0; 4]; 256]);
    let overhead = create("").expect("a small project").to_json().expect("empty name").len();
    let mut name = "x".repeat(16 * 1024 * 1024 - overhead);
    let project = create(&name).expect("the exact limit is allowed");
    let json = project.to_json().expect("exactly 16 MiB");
    assert_eq!(json.len(), 16 * 1024 * 1024, "the document fills the byte budget");
    assert_eq!(Project::from_json(&json).as_ref(), Ok(&project), "the entire document reloads");
    let mut editor = Editor::new(project);
    editor.apply(Edit::Draw(0, &[Command::point((0, 0), 255)])).expect("an edit at the limit");
    let edited = editor.project().to_json().expect("the edited image still fits");
    assert_eq!(edited.len(), json.len(), "pixel changes preserve size");
    assert!(edited.contains(r#""pixels":"FF""#), "the highest index uses two uppercase digits");
    assert_eq!(Project::from_json(&edited).as_ref(), Ok(editor.project()), "the edited image reloads");
    name.push('x');
    assert_eq!(create(&name).err(), Some(EditorError::ResourceLimit), "one extra byte cannot be saved");
}

#[test]
fn req_027_rejects_a_new_project_whose_escaped_json_exceeds_the_limit() {
    let name = "\0".repeat(3 * 1024 * 1024);
    assert_eq!(Project::new(&name, 1, 1, &[[0; 4]]).err(), Some(EditorError::ResourceLimit), "escaped bytes count toward the JSON limit");
}

#[test]
fn a_json_round_trip_preserves_the_edited_projects_logical_data() {
    let project = Project::new("星 \"A\"", 3, 2, &[[1, 2, 3, 0], [4, 5, 6, 128]]).expect("a valid project");
    let mut editor = Editor::new(project);
    editor.apply(Edit::Draw(0, &[Command::point((2, 1), 1)])).expect("an edit with history");

    let json = editor.project().to_json().expect("serialize the project");
    let restored = Project::from_json(&json).expect("read the saved project");
    assert_eq!(&restored, editor.project(), "all logical data survives");
    assert_eq!(restored.to_json().expect("serialize again"), json, "the encoding is deterministic");
    assert!(!json.contains("revision") && !json.contains("history"), "editor state stays out of the project file");
}

#[test]
fn req_010_pairs_each_layer_with_its_cel_by_id_instead_of_array_position() {
    let mut doc = parse(documented_example(2));
    let image = &mut doc["images"][0];
    image["layers"].as_array_mut().expect("layers").push(json!({"id":"sky","name":"Layer 1","visible":false,"locked":true}));
    let cels = image["frames"][0]["cels"].as_array_mut().expect("cels");
    cels.push(json!({"layer_id":"sky","pixels":"010101010101"}));
    let expected = doc.clone();
    doc["images"][0]["frames"][0]["cels"].as_array_mut().expect("cels").reverse();
    let project = Project::from_json(&doc.to_string()).expect("out-of-order cels");
    assert_eq!(parse(&project.to_json().expect("save")), expected, "cel order follows layers");
    for (path, value, error) in [
        ("/images/0/layers/1/id", json!("layer-1"), EditorError::InvalidJson),
        ("/images/0/frames/0/cels/1/layer_id", json!("sky"), EditorError::InvalidReference),
        ("/images/0/frames/0/cels/0/layer_id", json!("missing"), EditorError::InvalidReference),
        ("/images/0/frames/0/cels/0/pixels", json!("00"), EditorError::InvalidDimensions),
        ("/images/0/frames/0/cels/0/pixels", json!("000000000003"), EditorError::IndexOutsidePalette),
    ] {
        let mut invalid = doc.clone();
        *invalid.pointer_mut(path).expect("existing field") = value;
        assert_eq!(Project::from_json(&invalid.to_string()), Err(error), "bad {path}");
    }
    for path in ["/images/0/layers", "/images/0/frames/0/cels"] {
        let mut invalid = doc.clone();
        invalid.pointer_mut(path).expect("array").as_array_mut().expect("list").pop();
        assert_eq!(Project::from_json(&invalid.to_string()), Err(EditorError::InvalidJson), "unpaired {path}");
        *invalid.pointer_mut(path).expect("array") = json!(vec![doc.pointer(path).expect("list")[0].clone(); 17]);
        assert_eq!(Project::from_json(&invalid.to_string()), Err(EditorError::ResourceLimit), "too many {path}");
    }
}

#[test]
fn req_010_reserves_only_exact_generated_ids_and_keeps_them_reserved_after_deletion() {
    let custom = documented_example(2).replace("layer-1", "layer-01");
    let mut editor = Editor::new(Project::from_json(&custom).expect("custom ID"));
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("first generated ID");
    let mut saved = parse(&editor.project().to_json().expect("save"));
    assert_eq!(saved["images"][0]["layers"][1]["id"], "layer-1", "a different string does not reserve layer-1");
    saved["images"][0]["layers"][1]["id"] = json!("layer-2");
    saved["images"][0]["frames"][0]["cels"][1]["layer_id"] = json!("layer-2");
    let mut editor = Editor::new(Project::from_json(&saved.to_string()).expect("load reserved ID"));
    editor.apply(Edit::Layer(1, LayerEdit::Delete)).expect("delete reserved ID");
    for _ in 0..2 {
        editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add");
    }
    assert_eq!(parse(&editor.project().to_json().expect("save"))["images"][0]["layers"][1]["id"], "layer-3", "deleted ID stays reserved");
}
