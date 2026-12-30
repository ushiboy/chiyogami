#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/project.rs"]
mod project;

use editor_core::{CelPosition, Command, Direction, Edit, Editor, EditorError, FrameEdit, LayerEdit, NewFrame, Project, Rect};
use ids::{known_ids, known_project};
use serde_json::{Value, json};

const IDS_BEFORE_UUIDS: [&str; 5] = ["project-1", "image-1", "frame-1", "frame-2", "layer-1"];

fn documented_example() -> &'static str {
    let block = include_str!("../../../docs/file-format.md").split("```json\n").nth(1).expect("the JSON example");
    block.split_once("\n```").expect("the end of the example").0
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

fn modified(path: &str, value: Value) -> String {
    let mut document = parse(documented_example());
    *document.pointer_mut(path).expect("an existing field") = value;
    document.to_string()
}

fn two_images() -> Value {
    let mut document = parse(documented_example());
    let second = json!({
        "id": "image-2", "name": "Twinkle", "width": 1, "height": 4, "palette": ["#FFFFFF00", "#FF0000FF"],
        "layers": [
            {"id": "layer-2", "name": "Layer 1", "visible": true, "locked": false},
            {"id": "layer-3", "name": "影", "visible": false, "locked": true},
        ],
        "frames": [{"id": "frame-3", "duration_ms": 250, "cels": [
            {"layer_id": "layer-2", "pixels": "00010001"},
            {"layer_id": "layer-3", "pixels": "01010101"},
        ]}],
        "ranges": [{"name": "twinkle", "from": "frame-3", "to": "frame-3"}], "tiles": null,
    });
    document["images"].as_array_mut().expect("images").push(parse(&known_ids(&second.to_string())));
    document
}

fn many_images(count: usize) -> String {
    let mut document = parse(documented_example());
    let mut image = document["images"][0].take();
    image["frames"].as_array_mut().expect("frames").truncate(1);
    (image["ranges"], image["tiles"], document["maps"]) = (json!([]), Value::Null, json!([]));
    let id = |kind: &str, number: usize| format!("00000000-0000-4000-{kind}-{number:012}");
    let numbered = |number| {
        let mut image = image.clone();
        image["id"] = json!(id("8000", number));
        image["layers"][0]["id"] = json!(id("9000", number));
        image["frames"][0]["id"] = json!(id("a000", number));
        image["frames"][0]["cels"][0]["layer_id"] = json!(id("9000", number));
        image
    };
    document["images"] = (0..count).map(numbered).collect();
    document.to_string()
}

#[test]
fn req_006_the_documented_json_v5_example_round_trips_without_losing_data() {
    let project = Project::from_json(documented_example()).expect("load the documented example");
    assert_eq!(project.images()[0].pixels(CelPosition::FIRST).expect("first layer"), [2, 0, 1, 1, 2, 0], "the example's row-major indices");
    assert_eq!(project.images()[0].colors(), [[0; 4], [51, 68, 85, 255], [170, 187, 204, 128]], "all RGBA bytes");
    let json = project.to_json().expect("save the example");
    let compact = known_ids(concat!(
        r#"{"schema_version":5,"id":"project-1","name":"星","#,
        r##""images":[{"id":"image-1","name":"Twinkle","width":3,"height":2,"palette":["#00000000","#334455FF","#AABBCC80"],"##,
        r#""layers":[{"id":"layer-1","name":"Layer 1","visible":true,"locked":false}],"#,
        "\"frames\":[\n",
        r#"{"id":"frame-1","duration_ms":120,"cels":[{"layer_id":"layer-1","pixels":"020001010200"}]},"#,
        "\n",
        r#"{"id":"frame-2","duration_ms":80,"cels":[{"layer_id":"layer-1","pixels":"000200010102"}]}"#,
        "\n",
        r#"],"ranges":[{"name":"twinkle","from":"frame-1","to":"frame-2"}],"tiles":{"first":1,"width":1,"height":2}}],"#,
        r#""maps":[{"id":"map-1","name":"Sky","width":3,"height":2,"tile_width":1,"tile_height":2,"#,
        r#""layers":[{"id":"layer-4","name":"Layer 1","visible":true,"locked":false}],"cells":[{"layer_id":"layer-4","rows":["#,
        "\n[1,0,3],\n[2,2,0]\n]}]}]}",
    ));
    assert_eq!(json, compact, "the documented order is stable and only the frames and the rows of a map start new lines");
    assert_eq!(parse(&json), parse(documented_example()), "every field agrees with the published format");
    assert_eq!(Project::from_json(&json).expect("load again"), project, "the entire project survives");
}

#[test]
fn req_006_rejects_blank_image_layer_and_map_names() {
    for path in ["/images/0/name", "/images/0/layers/0/name", "/maps/0/name", "/maps/0/layers/0/name"] {
        for name in ["", " \t　"] {
            assert_eq!(Project::from_json(modified(path, json!(name))), Err(EditorError::InvalidJson), "{path} needs non-whitespace text");
        }
    }
}

#[test]
fn json_colors_require_a_hash_and_exactly_eight_hex_digits() {
    for color in ["#123", "#012345678", "#+1234567", "12345678", "#112233GG", "#🌟1234"] {
        let json = modified("/images/0/palette/1", json!(color));
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidJson), "{color} is not #RRGGBBAA");
    }
}

#[test]
fn req_006_rejects_every_schema_version_but_five_and_names_the_one_it_reads() {
    for version in [0, 1, 2, 3, 4, 6, 99_999_999_999_i128, i128::from(u64::MAX), -1] {
        let json = modified("/schema_version", json!(version));
        assert_eq!(Project::from_json(&json), Err(EditorError::UnsupportedFormat), "version {version} is unsupported");
    }
    assert!(EditorError::UnsupportedFormat.to_string().contains("schema_version 5"), "the user learns why an older file is refused");
}

#[test]
fn a_new_schema_version_takes_precedence_over_unknown_fields() {
    let mut document = parse(documented_example());
    document["schema_version"] = json!(6);
    document["new_field"] = json!(true);
    assert_eq!(Project::from_json(document.to_string()), Err(EditorError::UnsupportedFormat), "a later version need not conform to this one");
}

#[test]
fn loading_json_rejects_unknown_fields_at_every_level() {
    for path in [
        "",
        "/images/0",
        "/images/0/layers/0",
        "/images/0/frames/0",
        "/images/0/frames/0/cels/0",
        "/images/0/ranges/0",
        "/images/0/tiles",
        "/maps/0",
        "/maps/0/layers/0",
        "/maps/0/cells/0",
    ] {
        let mut document = parse(documented_example());
        document.pointer_mut(path).expect("an object in the example")["unexpected"] = json!(0);
        assert_eq!(Project::from_json(document.to_string()), Err(EditorError::InvalidJson), "unexpected field at {path}");
    }
}

#[test]
fn loading_json_rejects_palettes_outside_the_project_rules() {
    for colors in [json!(["#00000001", "#11223344", "#FFFFFFFF"]), json!([])] {
        let json = modified("/images/0/palette", colors);
        assert_eq!(Project::from_json(&json), Err(EditorError::InvalidPalette), "the same palette rules apply on load and creation");
    }
    let json = modified("/images/0/palette", json!(vec!["#00000000"; 257]));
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
        assert_eq!(Project::from_json(modified(path, json!(dimension))), Err(expected), "invalid {path}");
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
fn loading_json_rejects_dangling_layer_references() {
    let json = modified("/images/0/frames/0/cels/0/layer_id", json!(known_ids("layer-9")));
    assert_eq!(Project::from_json(json), Err(EditorError::InvalidReference), "no layer has that ID");
}

#[test]
fn oversized_json_is_rejected_before_parsing() {
    let mut text = documented_example().to_owned();
    text.push_str(&" ".repeat(16 * 1024 * 1024 - text.len()));
    Project::from_json(&text).expect("exactly 16 MiB is allowed");
    text.push('!');
    assert_eq!(Project::from_json(&text), Err(EditorError::ResourceLimit), "the byte limit precedes the trailing syntax error");
}

#[test]
fn json_objects_cannot_be_replaced_by_positional_arrays() {
    let document = parse(documented_example());
    let array = json!([5, document["id"], "星", document["images"], document["maps"]]);
    assert_eq!(Project::from_json(array.to_string()), Err(EditorError::InvalidJson), "project keys are mandatory");
    let layer = modified("/images/0/layers/0", json!([known_ids("layer-1"), "Layer 1", true, false]));
    assert_eq!(Project::from_json(&layer), Err(EditorError::InvalidJson), "nested objects also require keys");
}

#[test]
fn req_006_an_empty_project_with_no_images_round_trips_through_json_v5() {
    let project = Project::new("Empty").expect("an empty project");
    let json = project.to_json().expect("serialize");
    let parsed = parse(&json);
    assert_eq!(parsed["schema_version"], 5);
    assert_eq!(parsed["name"], "Empty");
    assert_eq!(parsed["images"], json!([]));
    assert_eq!(parsed["maps"], json!([]));
    assert_eq!(Project::from_json(&json), Ok(project), "an empty project round-trips through JSON v5");
}

#[test]
fn req_006_a_zero_image_project_with_a_map_loads_only_when_every_cell_is_empty() {
    let mut document = parse(documented_example());
    document["images"] = json!([]);
    document["maps"][0]["cells"][0]["rows"] = json!([[0, 0, 0], [0, 0, 0]]);
    let loaded = Project::from_json(document.to_string()).expect("an empty map loads with zero images");
    assert!(loaded.images().is_empty() && loaded.maps().len() == 1);
    assert_eq!(Project::from_json(loaded.to_json().expect("save")), Ok(loaded), "round-trips with zero images and an empty map");

    document["maps"][0]["cells"][0]["rows"] = json!([[1, 0, 0], [0, 0, 0]]);
    assert_eq!(Project::from_json(document.to_string()), Err(EditorError::InvalidReference), "a non-zero tile with no images is dangling");
}

#[test]
fn loading_json_rejects_duplicate_ids_and_missing_or_extra_objects() {
    let document = parse(documented_example());
    for path in ["/images/0/layers", "/images/0/frames", "/images/0/frames/0/cels", "/maps/0/layers", "/maps/0/cells"] {
        let entry = &document.pointer(path).expect("a collection")[0];
        for invalid in [json!([]), json!([entry, entry])] {
            assert_eq!(Project::from_json(modified(path, invalid)), Err(EditorError::InvalidJson), "{path} is refused empty and with a repeated entry");
        }
    }
    let image = &document["images"][0];
    assert_eq!(Project::from_json(modified("/images", json!([image, image]))), Err(EditorError::InvalidJson), "/images is refused with a repeated entry");
}

#[test]
fn req_027_a_failed_json_load_leaves_the_active_project_revision_and_history_intact() {
    let mut editor = Editor::new(Project::from_json(documented_example()).expect("a project"));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 0)])).expect("an edit to undo");
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 1), 0)])).expect("an edit to redo");
    editor.step(Direction::Undo).expect("leave both history directions available");
    let before = editor.project().clone();
    let revision = editor.revision();

    let oversized = " ".repeat(16 * 1024 * 1024 + 1);
    let broken = modified("/images/0/frames/0/cels/0/layer_id", json!(known_ids("layer-9")));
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
    editor.step(Direction::Redo).expect("redo remains available");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [0, 0, 1, 0, 2, 0], "redo restores the second edit");
    editor.step(Direction::Undo).expect("undo the second edit");
    editor.step(Direction::Undo).expect("the first edit is still in history");
    assert_eq!(editor.project().images()[0].pixels(CelPosition::FIRST).expect("first layer"), [2, 0, 1, 1, 2, 0], "the original pixels are recoverable");
}

#[test]
fn loading_json_keeps_the_ids_and_writes_them_in_one_spelling() {
    let id = "e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4";
    let any_version = "00000000-0000-0000-0000-000000000000";
    for (written, saved) in [(id, id), (any_version, any_version), (&id.to_uppercase(), id), (&id.replace('-', ""), id)] {
        let load = |id: &str| Project::from_json(documented_example().replace(&known_ids("layer-1"), id)).expect("a UUID");
        assert_eq!(parse(&load(written).to_json().expect("save")), parse(&load(saved).to_json().expect("save")), "{written}");
        assert!(load(written).to_json().expect("save").contains(saved), "{written} is not reassigned");
    }
}

#[test]
fn req_006_refuses_ids_that_are_not_uuids() {
    for path in [
        "/id",
        "/images/0/id",
        "/images/0/layers/0/id",
        "/images/0/frames/0/id",
        "/images/0/frames/0/cels/0/layer_id",
        "/images/0/ranges/0/from",
        "/images/0/ranges/0/to",
        "/maps/0/id",
        "/maps/0/layers/0/id",
        "/maps/0/cells/0/layer_id",
    ] {
        for id in [json!("layer-1"), json!(""), json!("x".repeat(3_000_000)), json!(1)] {
            assert_eq!(Project::from_json(modified(path, id)), Err(EditorError::InvalidJson), "{path}");
        }
    }
    let old = IDS_BEFORE_UUIDS.iter().fold(documented_example().to_owned(), |text, name| text.replace(&known_ids(name), name));
    assert_eq!(Project::from_json(old), Err(EditorError::InvalidJson), "a file with the numbered IDs of earlier builds");
}

#[test]
fn req_006_json_v5_requires_one_integer_schema_version() {
    for text in [
        documented_example().replace("\"schema_version\": 5,", ""),
        documented_example().replace("\"schema_version\": 5,", "\"schema_version\": 5, \"schema_version\": 5,"),
        modified("/schema_version", json!("1")),
        modified("/schema_version", json!(1.0)),
    ] {
        assert_eq!(Project::from_json(&text), Err(EditorError::InvalidJson), "missing, duplicate or non-integer version");
    }
}

#[test]
fn req_027_project_image_and_layer_names_hold_300_utf8_bytes_and_one_more_is_refused_everywhere() {
    for longest in ["x".repeat(300), "星".repeat(100), "\0".repeat(300)] {
        let mut editor = Editor::new(project::project_with_image(&longest, 1, 1, &[[0; 4]]));
        editor.apply(0, Edit::Layer(0, LayerEdit::Rename(&longest))).expect("the longest layer name");
        let json = editor.project().to_json().expect("save");
        assert_eq!(Project::from_json(&json).as_ref(), Ok(editor.project()), "both names reload");

        let long = longest + "x";
        assert_eq!(Project::new(&long), Err(EditorError::NameTooLong), "creation");
        let before = editor.change_set();
        assert_eq!(editor.apply(0, Edit::Layer(0, LayerEdit::Rename(&long))), Err(EditorError::NameTooLong), "renaming");
        assert_eq!(editor.change_set(), before, "a refused name is not an edit");
        for path in ["/name", "/images/0/name", "/images/0/layers/0/name", "/maps/0/name", "/maps/0/layers/0/name"] {
            assert_eq!(Project::from_json(modified(path, json!(long))), Err(EditorError::NameTooLong), "loading {path}");
        }
    }
    assert!(EditorError::NameTooLong.to_string().contains("name is too long"), "the user learns which input to shorten");
}

#[test]
fn req_027_a_document_that_fills_the_json_budget_stays_editable_and_reloads() {
    let mut editor = Editor::new(known_project(&project::project_with_image("Star", 1004, 928, &[[0; 4]; 256])));
    for _ in 1..9 {
        editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("nine layers of 931,712 pixels");
    }
    let room = 16 * 1024 * 1024 - editor.project().to_json().expect("measure").len() + "Layer 1".len();
    let name = "\0".repeat(room / r"\u0000".len()) + &"x".repeat(room % r"\u0000".len());
    editor.apply(0, Edit::Layer(0, LayerEdit::Rename(&name))).expect("exactly 16 MiB is allowed");
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 255)])).expect("an edit at the limit");
    let edited = editor.project().to_json().expect("the edited image still fits");
    assert_eq!(edited.len(), 16 * 1024 * 1024, "pixel changes preserve size");
    assert!(edited.contains(r#""pixels":"FF00"#), "the highest index uses two uppercase digits");
    assert_eq!(Project::from_json(&edited).as_ref(), Ok(editor.project()), "the edited image reloads");
}

#[test]
fn a_json_round_trip_preserves_the_edited_projects_logical_data() {
    let project = project::project_with_image("星 \"A\"", 3, 2, &[[1, 2, 3, 0], [4, 5, 6, 128]]);
    let mut editor = Editor::new(project);
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((2, 1), 1)])).expect("an edit with history");

    let json = editor.project().to_json().expect("serialize the project");
    let restored = Project::from_json(&json).expect("read the saved project");
    assert_eq!(&restored, editor.project(), "all logical data survives");
    assert_eq!(restored.to_json().expect("serialize again"), json, "the encoding is deterministic");
    assert!(!json.contains("revision") && !json.contains("history"), "editor state stays out of the project file");
}

#[test]
fn req_010_pairs_each_layer_with_its_cel_by_id_instead_of_array_position() {
    let mut doc = parse(documented_example());
    let image = &mut doc["images"][0];
    image["layers"].as_array_mut().expect("layers").push(json!({"id":known_ids("layer-2"),"name":"Layer 1","visible":false,"locked":true}));
    for (frame, pixels) in ["010101010101", "020202020202"].into_iter().enumerate() {
        let cels = image["frames"][frame]["cels"].as_array_mut().expect("cels");
        cels.push(json!({"layer_id":known_ids("layer-2"),"pixels":pixels}));
    }
    let expected = doc.clone();
    doc["images"][0]["frames"][1]["cels"].as_array_mut().expect("cels").reverse();
    let project = Project::from_json(doc.to_string()).expect("out-of-order cels");
    assert_eq!(parse(&project.to_json().expect("save")), expected, "cel order follows layers");
    for (path, value, error) in [
        ("/images/0/layers/1/id", json!(known_ids("layer-1")), EditorError::InvalidJson),
        ("/images/0/frames/1/cels/1/layer_id", json!(known_ids("layer-2")), EditorError::InvalidReference),
        ("/images/0/frames/1/cels/0/layer_id", json!(known_ids("layer-9")), EditorError::InvalidReference),
        ("/images/0/frames/1/cels/0/pixels", json!("00"), EditorError::InvalidDimensions),
        ("/images/0/frames/1/cels/0/pixels", json!("000000000003"), EditorError::IndexOutsidePalette),
    ] {
        let mut invalid = doc.clone();
        *invalid.pointer_mut(path).expect("existing field") = value;
        assert_eq!(Project::from_json(invalid.to_string()), Err(error), "bad {path}");
    }
    for path in ["/images/0/layers", "/images/0/frames/1/cels"] {
        let mut invalid = doc.clone();
        invalid.pointer_mut(path).expect("array").as_array_mut().expect("list").pop();
        assert_eq!(Project::from_json(invalid.to_string()), Err(EditorError::InvalidJson), "unpaired {path}");
        *invalid.pointer_mut(path).expect("array") = json!(vec![doc.pointer(path).expect("list")[0].clone(); 17]);
        assert_eq!(Project::from_json(invalid.to_string()), Err(EditorError::ResourceLimit), "too many {path}");
    }
}

#[test]
fn req_006_json_bytes_are_checked_for_size_then_utf8_then_version() {
    let old = modified("/schema_version", json!(1));
    let broken = [old.as_bytes(), b"\xFF"].concat();
    let unread = documented_example().replacen("\"schema_version\": 5,", "\"schema_version\": 1, \"note\": \"?\",", 1).into_bytes();
    let unread: Vec<u8> = unread.into_iter().map(|byte| if byte == b'?' { 0xFF } else { byte }).collect();
    let oversized = [broken.as_slice(), &vec![b' '; 16 * 1024 * 1024]].concat();
    for (bytes, error) in [
        (old.as_bytes(), EditorError::UnsupportedFormat),
        (broken.as_slice(), EditorError::InvalidJson),
        (unread.as_slice(), EditorError::InvalidJson),
        (oversized.as_slice(), EditorError::ResourceLimit),
        (b"\xEF\xBB\xBF{}".as_slice(), EditorError::InvalidJson),
        (b"".as_slice(), EditorError::InvalidJson),
    ] {
        assert_eq!(Project::from_json(bytes), Err(error), "{} bytes", bytes.len());
    }
    assert!(Project::from_json(documented_example().as_bytes()).is_ok(), "valid bytes load");
}

#[test]
fn req_017_loading_frames_checks_their_number_ids_and_durations() {
    let document = parse(documented_example());
    let frame = &document["images"][0]["frames"][0];
    let frames = |count: u64| {
        let frames: Vec<_> = (0..count)
            .map(|number| {
                let mut frame = frame.clone();
                frame["id"] = json!(format!("00000000-0000-4000-8000-{number:012}"));
                frame
            })
            .collect();
        let mut document = document.clone();
        document["images"][0]["frames"] = json!(frames);
        document["images"][0]["ranges"] = json!([]);
        document.to_string()
    };
    let most = Project::from_json(frames(256)).expect("256 frames");
    assert_eq!(most.images()[0].frame_ids().len(), 256, "every frame is kept");
    assert_eq!(Project::from_json(most.to_json().expect("save")), Ok(most), "all of them survive a round trip");
    assert_eq!(Project::from_json(frames(257)), Err(EditorError::ResourceLimit), "one frame too many");
    let repeated = modified("/images/0/frames/1/id", json!(known_ids("frame-1")));
    assert_eq!(Project::from_json(repeated), Err(EditorError::InvalidJson), "two frames share an ID");
    for duration in [1, 60_000] {
        let json = modified("/images/0/frames/1/duration_ms", json!(duration));
        assert_eq!(parse(&Project::from_json(&json).expect("a duration at the edge").to_json().expect("save")), parse(&json), "{duration} ms");
    }
    for duration in [0, 60_001, u32::MAX] {
        assert_eq!(Project::from_json(modified("/images/0/frames/1/duration_ms", json!(duration))), Err(EditorError::InvalidInput), "{duration} ms");
    }
    for duration in [json!(-1), json!(1.5), json!("100"), Value::Null] {
        assert_eq!(Project::from_json(modified("/images/0/frames/1/duration_ms", duration.clone())), Err(EditorError::InvalidJson), "{duration}");
    }
}

#[test]
fn req_017_ranges_may_overlap_or_hold_one_frame_but_need_their_own_names_and_frames_in_order() {
    let [first, second] = ["frame-1", "frame-2"].map(known_ids);
    let range = |name: &str, from: &str, to: &str| json!({"name": name, "from": from, "to": to});
    let load = |ranges: Value| Project::from_json(modified("/images/0/ranges", ranges));
    for ranges in [json!([]), json!([range("歩く", &first, &second), range("stand", &first, &first), range("all", &first, &second)])] {
        let saved = load(ranges.clone()).expect("valid ranges").to_json().expect("save");
        assert_eq!(parse(&saved)["images"][0]["ranges"], ranges, "ranges keep their order");
    }
    let numbered = |count: usize| json!((0..count).map(|number| range(&format!("range {number}"), &first, &second)).collect::<Vec<_>>());
    assert!(load(numbered(64)).is_ok(), "64 ranges");
    for (ranges, error) in [
        (numbered(65), EditorError::ResourceLimit),
        (json!([range("walk", &first, &first), range("walk", &second, &second)]), EditorError::InvalidJson),
        (json!([range(" ", &first, &second)]), EditorError::InvalidJson),
        (json!([range(&"x".repeat(301), &first, &second)]), EditorError::NameTooLong),
        (json!([range("walk", &known_ids("layer-1"), &second)]), EditorError::InvalidReference),
        (json!([range("walk", &first, &known_ids("layer-9"))]), EditorError::InvalidReference),
        (json!([range("walk", &second, &first)]), EditorError::InvalidReference),
    ] {
        assert_eq!(load(ranges.clone()), Err(error), "{ranges}");
    }
}

#[test]
fn req_006_a_v5_project_needs_every_key() {
    for (object, key) in [
        ("/images/0/frames/0", "duration_ms"),
        ("/images/0", "ranges"),
        ("/images/0", "name"),
        ("/images/0", "palette"),
        ("/images/0", "tiles"),
        ("", "maps"),
        ("/maps/0", "tile_width"),
        ("/maps/0/cells/0", "rows"),
    ] {
        let mut document = parse(documented_example());
        document.pointer_mut(object).and_then(Value::as_object_mut).expect("an object").remove(key);
        assert_eq!(Project::from_json(document.to_string()), Err(EditorError::InvalidJson), "{key} is mandatory");
    }
}

#[test]
fn req_006_a_project_of_several_images_round_trips_in_order_with_every_field() {
    let document = two_images();
    let project = Project::from_json(document.to_string()).expect("two images");
    let saved = project.to_json().expect("save");
    assert_eq!(parse(&saved), document, "every field of both images and their order survive");
    assert_eq!(Project::from_json(&saved), Ok(project), "the whole project survives");
    let mut swapped = document;
    swapped["images"].as_array_mut().expect("images").reverse();
    let reopened = Project::from_json(swapped.to_string()).expect("the other order");
    assert_eq!(parse(&reopened.to_json().expect("save")), swapped, "the order is the file's, not one of our own");
}

#[test]
fn req_006_each_image_keeps_its_own_size_colors_and_pixels() {
    let mut editor = Editor::new(Project::from_json(two_images().to_string()).expect("two images"));
    let rows = |editor: &Editor, image, (width, height)| editor.rgba(image, 0, Rect { x: 0, y: 0, width, height }).expect("a composite");
    let [clear, blue, pale] = [[0, 0, 0, 0], [51, 68, 85, 255], [170, 187, 204, 128]];
    let first = [pale, clear, blue, blue, pale, clear].concat();
    let [white, red] = [[255, 255, 255, 0], [255, 0, 0, 255]];
    assert_eq!(rows(&editor, 0, (3, 2)), first, "the first image by its own palette");
    assert_eq!(rows(&editor, 1, (1, 4)), [white, red, white, red].concat(), "the second image by its own palette");
    editor.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("draw on the second image");
    assert_eq!(rows(&editor, 0, (3, 2)), first, "drawing on one image leaves the other");
    let mut expected = two_images();
    expected["images"][1]["frames"][0]["cels"][0]["pixels"] = json!("01010001");
    assert_eq!(parse(&editor.project().to_json().expect("save")), expected, "only the drawn pixel differs in the file");
}

#[test]
fn req_006_ids_repeated_in_another_image_are_refused() {
    for (path, id) in
        [("/images/1/id", "image-1"), ("/images/1/layers/1/id", "layer-1"), ("/images/1/frames/0/id", "frame-1"), ("/maps/0/layers/0/id", "layer-3")]
    {
        let text = two_images().to_string();
        let taken = two_images().pointer(path).and_then(Value::as_str).expect("an ID").to_owned();
        assert!(Project::from_json(&text).is_ok(), "the IDs differ before the change");
        assert_eq!(Project::from_json(text.replace(&taken, &known_ids(id))), Err(EditorError::InvalidJson), "{path} repeats {id}");
    }
    let shared = two_images().to_string().replace(&known_ids("layer-3"), &known_ids("image-1"));
    assert!(Project::from_json(shared).is_ok(), "only IDs of the same kind are compared");
}

#[test]
fn req_006_an_added_layer_or_frame_cannot_take_an_id_from_another_image() {
    let mut editor = Editor::new(Project::from_json(two_images().to_string()).expect("two images"));
    let before = editor.project().clone();
    let layer = before.images()[0].layers()[0].id;
    let frame = before.images()[0].frame_ids().next();
    for edit in [
        Edit::Layer(0, LayerEdit::AddAbove { id: Some(layer), name: None }),
        Edit::Frame(0, FrameEdit::AddAfter { id: frame, duration_ms: None, content: NewFrame::Copy }),
    ] {
        assert_eq!(editor.apply(1, edit), Err(EditorError::InvalidReference), "the saved project could not be opened again");
    }
    assert_eq!(editor.project(), &before, "nothing was added");
}

#[test]
fn req_006_a_cel_or_range_cannot_refer_to_another_image() {
    for (path, id) in [("/images/1/frames/0/cels/0/layer_id", "layer-1"), ("/images/1/ranges/0/to", "frame-1")] {
        let mut document = two_images();
        *document.pointer_mut(path).expect("a reference") = json!(known_ids(id));
        assert_eq!(Project::from_json(document.to_string()), Err(EditorError::InvalidReference), "{path} points at the first image");
    }
}

#[test]
fn req_027_every_image_is_checked_when_loading() {
    for (path, value, error) in [
        ("/images/1/width", json!(1025), EditorError::ResourceLimit),
        ("/images/1/height", json!(3), EditorError::InvalidDimensions),
        ("/images/1/name", json!(" "), EditorError::InvalidJson),
        ("/images/1/name", json!("x".repeat(301)), EditorError::NameTooLong),
        ("/images/1/palette", json!(["#FFFFFFFF", "#FF0000FF"]), EditorError::InvalidPalette),
        ("/images/1/palette", json!(vec!["#FFFFFF00"; 257]), EditorError::ResourceLimit),
        ("/images/1/layers/0/name", json!(""), EditorError::InvalidJson),
        ("/images/1/frames/0/duration_ms", json!(0), EditorError::InvalidInput),
        ("/images/1/frames/0/cels/0/pixels", json!("00010002"), EditorError::IndexOutsidePalette),
        ("/images/1/frames", json!([]), EditorError::InvalidJson),
    ] {
        let mut document = two_images();
        *document.pointer_mut(path).expect("an existing field") = value;
        assert_eq!(Project::from_json(document.to_string()), Err(error), "{path}");
    }
}

#[test]
fn req_027_a_project_holds_zero_to_64_images() {
    let empty = Project::from_json(many_images(0)).expect("0 images");
    assert_eq!(parse(&empty.to_json().expect("save")), parse(&many_images(0)), "empty images round-trip");
    let most = Project::from_json(many_images(64)).expect("64 images");
    assert_eq!(parse(&most.to_json().expect("save")), parse(&many_images(64)), "every image is kept in order");
    assert_eq!(Project::from_json(many_images(65)), Err(EditorError::ResourceLimit), "one image too many");
}

#[test]
fn req_027_the_json_budget_covers_all_images_together() {
    let mut document = two_images();
    let pixels = "00".repeat(1004 * 928);
    for (number, (image, layers)) in document["images"].as_array_mut().expect("images").iter_mut().zip([4, 5]).enumerate() {
        (image["width"], image["height"], image["ranges"]) = (json!(1004), json!(928), json!([]));
        image["frames"].as_array_mut().expect("frames").truncate(1);
        let ids: Vec<_> = (0..layers).map(|layer| format!("00000000-0000-4000-800{number}-{layer:012}")).collect();
        image["layers"] = ids.iter().map(|id| json!({"id": id, "name": "Layer", "visible": true, "locked": false})).collect();
        image["frames"][0]["cels"] = ids.iter().map(|id| json!({"layer_id": id, "pixels": pixels})).collect();
    }
    let project = Project::from_json(document.to_string()).expect("either image is about half the budget");
    let mut room = 16 * 1024 * 1024 - project.to_json().expect("measure").len();
    let mut editor = Editor::new(project);
    let mut last = (0, String::new());
    for layer in 0..4 {
        let added = room.min(289 * r"\u0000".len());
        let name = "\0".repeat(added / r"\u0000".len()) + &"x".repeat("Layer".len() + added % r"\u0000".len());
        editor.apply(0, Edit::Layer(layer, LayerEdit::Rename(&name))).expect("up to 16 MiB in total is allowed");
        room -= added;
        if added > 0 {
            last = (layer, name);
        }
    }
    let filled = editor.project().to_json().expect("save");
    assert_eq!((room, filled.len()), (0, 16 * 1024 * 1024), "the project fills the budget exactly");
    assert_eq!(Project::from_json(&filled).as_ref(), Ok(editor.project()), "it reloads");
    let before = editor.project().clone();
    assert_eq!(editor.apply(1, Edit::Layer(0, LayerEdit::Rename("Layers"))), Err(EditorError::ResourceLimit), "one byte more in the other image");
    assert_eq!(editor.project(), &before, "the refused edit changes nothing");
    editor.apply(1, Edit::Layer(0, LayerEdit::Rename("Laye"))).expect("a shorter name leaves one byte");
    editor.apply(0, Edit::Layer(last.0, LayerEdit::Rename(&(last.1 + "x")))).expect("the byte can be used in the other image");
}

#[test]
fn req_006_and_req_024_an_imported_png_gives_the_project_and_its_image_the_file_name() {
    let project = project::project_with_image("Star", 1, 1, &[[0; 4]]);
    let png = project.images()[0].to_png(0).expect("a PNG");
    let imported = Project::from_png("Moon", &png).expect("an imported PNG").0;
    let saved = parse(&imported.to_json().expect("save"));
    assert_eq!((&saved["name"], &saved["images"][0]["name"]), (&"Moon".into(), &"Moon".into()));
}

#[test]
fn req_020_loading_a_map_checks_its_size_rows_and_layers() {
    let rows = |rows: Value| ("/maps/0/cells/0/rows", rows);
    let long = vec![0; 1025];
    for ((path, value), error) in [
        (("/maps/0/width", json!(0)), EditorError::InvalidDimensions),
        (("/maps/0/height", json!(1025)), EditorError::ResourceLimit),
        (("/maps/0/tile_width", json!(0)), EditorError::InvalidDimensions),
        (("/maps/0/tile_height", json!(1025)), EditorError::ResourceLimit),
        (rows(json!([[1, 0, 3]])), EditorError::InvalidDimensions),
        (rows(json!([[1, 0, 3], [2, 2]])), EditorError::InvalidDimensions),
        (rows(json!([[1, 0, 3], [2, 2, 0], []])), EditorError::InvalidDimensions),
        (rows(json!([long, [2, 2, 0]])), EditorError::InvalidDimensions),
        (rows(json!([[1, 0, 3], [2, 2, -1]])), EditorError::InvalidJson),
        (rows(json!([[1, 0, 3], [2, 2, null]])), EditorError::InvalidJson),
        (("/maps/0/cells/0/layer_id", json!(known_ids("layer-1"))), EditorError::InvalidReference),
        (("/maps/0/layers", json!(vec![parse(documented_example())["maps"][0]["layers"][0].clone(); 17])), EditorError::ResourceLimit),
    ] {
        assert_eq!(Project::from_json(modified(path, value.clone())), Err(error), "{path} = {value}");
    }
    let wide = |width: u32| {
        let mut document = parse(documented_example());
        let map = &mut document["maps"][0];
        (map["width"], map["height"], map["tile_width"]) = (json!(width), json!(1), json!(16));
        map["cells"][0]["rows"] = json!([vec![0; width as usize]]);
        Project::from_json(document.to_string()).map(|project| project.maps()[0].rect().width)
    };
    assert_eq!([256, 257].map(wide), [Ok(256), Err(EditorError::ResourceLimit)], "4096 pixels are the limit");
    let maps = |count: usize| {
        let mut map = parse(documented_example())["maps"][0].take();
        let numbered = |number: usize| {
            let layer = json!(format!("00000000-0000-4000-9000-{number:012}"));
            (map["id"], map["layers"][0]["id"], map["cells"][0]["layer_id"]) = (json!(format!("00000000-0000-4000-8000-{number:012}")), layer.clone(), layer);
            map.clone()
        };
        modified("/maps", (0..count).map(numbered).collect())
    };
    for count in [0, 64] {
        assert_eq!(parse(&Project::from_json(maps(count)).expect("a number of maps at the edge").to_json().expect("save")), parse(&maps(count)));
    }
    assert_eq!(Project::from_json(maps(65)), Err(EditorError::ResourceLimit), "one map too many");
    let map = &parse(documented_example())["maps"][0];
    assert_eq!(Project::from_json(modified("/maps", json!([map, map]))), Err(EditorError::InvalidJson), "a repeated ID");
}

#[test]
fn req_019_a_cell_is_empty_or_holds_a_tile_of_the_size_of_the_map() {
    let with = |tiles: [Value; 2], cell: u64, tile_size: [u32; 2]| {
        let mut document = two_images();
        let [first, second] = tiles;
        (document["images"][0]["tiles"], document["images"][1]["tiles"]) = (first, second);
        (document["maps"][0]["tile_width"], document["maps"][0]["tile_height"]) = (json!(tile_size[0]), json!(tile_size[1]));
        document["maps"][0]["cells"][0]["rows"] = json!([[cell, 0, 0], [0, 0, 0]]);
        Project::from_json(document.to_string())
    };
    let tiles = |first: u64, width: u32, height: u32| json!({"first": first, "width": width, "height": height});
    let two_sets = || [tiles(5, 1, 2), tiles(1, 1, 2)];
    for cell in [0, 1, 2, 5, 7] {
        with(two_sets(), cell, [1, 2]).unwrap_or_else(|error| panic!("{cell}: {error}"));
    }
    for cell in [3, 4, 8, u64::from(u32::MAX)] {
        assert_eq!(with(two_sets(), cell, [1, 2]), Err(EditorError::InvalidReference), "no image has the tile {cell}");
    }
    assert_eq!(with(two_sets(), u64::from(u32::MAX) + 1, [1, 2]), Err(EditorError::InvalidJson), "not a tile number");
    assert_eq!(with(two_sets(), 1, [2, 1]), Err(EditorError::InvalidReference), "the tile has another size than the map");
    with([tiles(1, 2, 2), Value::Null], 1, [2, 2]).expect("pixels left over at the right are not used");
    assert_eq!(with([tiles(1, 2, 2), Value::Null], 2, [2, 2]), Err(EditorError::InvalidReference), "the rest is not a tile");
    with([tiles((1 << 28) - 3, 1, 2), Value::Null], (1 << 28) - 1, [1, 2]).expect("the highest tile number");
    for (tiles, error) in [
        ([tiles(0, 1, 2), Value::Null], EditorError::InvalidReference),
        ([tiles((1 << 28) - 2, 1, 2), Value::Null], EditorError::InvalidReference),
        ([tiles(u64::from(u32::MAX), 1, 2), Value::Null], EditorError::InvalidReference),
        ([tiles(1, 1, 2), tiles(3, 1, 2)], EditorError::InvalidReference),
        ([tiles(1, 0, 2), Value::Null], EditorError::InvalidDimensions),
        ([tiles(1, 1, 3), Value::Null], EditorError::InvalidDimensions),
        ([json!([1, 1, 2]), Value::Null], EditorError::InvalidJson),
    ] {
        assert_eq!(with(tiles.clone(), 0, [1, 2]), Err(error), "{tiles:?}");
    }
}
