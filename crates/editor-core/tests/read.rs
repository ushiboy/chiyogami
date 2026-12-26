#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;

use editor_core::{
    Block, CelPosition, Command, Edit, Editor, EditorError, LayerEdit, Operation, Project, READ_TOOLS, Read, Reading, Rect, Region, Rejection, Tool,
};
use ids::{known_ids, known_project};
use serde_json::{Value, json};

const DARK: [u8; 4] = [0x99, 0x99, 0x99, 255];
const LIGHT: [u8; 4] = [0xCC, 0xCC, 0xCC, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const COLORS: [[u8; 4]; 3] = [[7, 8, 9, 0], RED, [200, 0, 100, 128]];

fn editor(width: u32, height: u32, pixels: &[u8]) -> Editor {
    let mut editor = Editor::with_session(known_project(&Project::new("Star", width, height, &COLORS).expect("a project")), 0x7f3a_91c2);
    let points: Vec<_> = (0..).zip(pixels).map(|(at, &color)| Command::point((at % width, at / width), color)).collect();
    editor.apply(Edit::Draw(CelPosition::FIRST, &points)).expect("draw");
    editor
}

fn read(editor: &Editor, tool: &str, mut arguments: Value) -> Result<Reading, Rejection> {
    arguments["op"] = tool.into();
    editor.read(serde_json::from_value(arguments).expect("arguments of the tool"))
}

fn answer(editor: &Editor, tool: &str, arguments: Value) -> Value {
    serde_json::to_value(read(editor, tool, arguments).expect("a result")).expect("JSON")
}

fn refusal(editor: &Editor, tool: &str, arguments: Value) -> (EditorError, String) {
    let Rejection { error, message, operation } = read(editor, tool, arguments).expect_err("a refusal");
    assert_eq!(operation, None, "no patch is involved");
    (error, message)
}

fn preview(editor: &Editor, arguments: Value) -> Vec<Vec<[u8; 4]>> {
    let Reading::Image { png, .. } = read(editor, "preview_image", arguments).expect("a preview") else { panic!("an image") };
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a PNG header");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut rgba).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba, "8-bit RGBA");
    rgba.as_chunks::<4>().0.chunks(info.width as usize).map(<[_]>::to_vec).collect()
}

fn letters(editor: &Editor, arguments: Value) -> Vec<String> {
    let letter = |pixel: &[u8; 4]| match *pixel {
        DARK => 'D',
        LIGHT => 'L',
        RED => 'R',
        other => panic!("unexpected color {other:?}"),
    };
    preview(editor, arguments).iter().map(|row| row.iter().map(letter).collect()).collect()
}

#[test]
fn req_016_a_transparent_pixel_shows_both_grays_at_twice_the_size() {
    assert_eq!(letters(&editor(1, 1, &[0]), json!({"scale": 2})), ["DL", "LD"], "each gray fills half of the pixel in both directions");
}

#[test]
fn req_016_the_checkerboard_splits_every_pixel_in_half_and_leaves_opaque_pixels_plain() {
    let editor = editor(2, 2, &[0, 1, 0, 0]);
    for (scale, expected) in [
        (1, vec!["DR", "LD"]),
        (2, vec!["DLRR", "LDRR", "DLDL", "LDLD"]),
        (3, vec!["DLLRRR", "LDDRRR", "LDDRRR", "DLLDLL", "LDDLDD", "LDDLDD"]),
        (4, vec!["DDLLRRRR", "DDLLRRRR", "LLDDRRRR", "LLDDRRRR", "DDLLDDLL", "DDLLDDLL", "LLDDLLDD", "LLDDLLDD"]),
    ] {
        assert_eq!(letters(&editor, json!({"scale": scale})), expected, "at {scale} times");
    }
    let five = letters(&editor, json!({"scale": 5, "width": 1, "height": 1}));
    assert_eq!(five, ["DDLLL", "DDLLL", "LLDDD", "LLDDD", "LLDDD"], "the second half takes the odd pixel");
}

#[test]
fn req_016_a_narrower_range_cuts_the_same_picture_out() {
    let editor = editor(3, 3, &[0, 0, 0, 0, 1, 0, 0, 0, 0]);
    assert_eq!(letters(&editor, json!({"scale": 1})), ["DLD", "LRL", "DLD"], "the whole image");
    assert_eq!(letters(&editor, json!({"x": 1, "y": 0, "width": 2, "height": 1, "scale": 1})), ["LD"], "from an odd column");
    assert_eq!(letters(&editor, json!({"x": 2, "y": 1, "width": 1, "height": 2, "scale": 1})), ["L", "D"], "from an odd row");
    for scale in 1..=5 {
        let whole = letters(&editor, json!({"scale": scale}));
        let part = letters(&editor, json!({"x": 1, "y": 1, "width": 2, "height": 2, "scale": scale}));
        let cut: Vec<_> = whole[scale..].iter().map(|row| &row[scale..]).collect();
        assert_eq!(part, cut, "at {scale} times");
    }
}

#[test]
fn req_016_translucent_pixels_are_blended_over_each_gray() {
    let editor = editor(1, 1, &[2]);
    let (dark, light) = ([177, 76, 126, 255], [202, 102, 152, 255]);
    assert_eq!(preview(&editor, json!({"scale": 2})), [[dark, light], [light, dark]], "alpha 128 over both grays");
}

#[test]
fn req_016_visible_layers_are_composited_and_hidden_ones_leave_the_checkerboard() {
    let mut editor = editor(2, 1, &[1, 1]);
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove(None))).expect("add a layer");
    editor.apply(Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 2)])).expect("draw above");
    assert_eq!(preview(&editor, json!({"scale": 1})), [[[227, 0, 50, 255], RED]], "the upper layer is blended over the lower one");
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide");
    editor.apply(Edit::Layer(1, LayerEdit::Visible(false))).expect("hide");
    assert_eq!(letters(&editor, json!({"scale": 2})), ["DLDL", "LDLD"], "nothing is visible");
}

#[test]
fn req_016_omitted_preview_arguments_take_the_rest_of_the_image_and_the_largest_scale() {
    let editor = editor(40, 30, &[]);
    for (arguments, [x, y, width, height, scale]) in [
        (json!({}), [0, 0, 40, 30, 25]),
        (json!({"scale": 3}), [0, 0, 40, 30, 3]),
        (json!({"x": 8}), [8, 0, 32, 30, 32]),
        (json!({"y": 29}), [0, 29, 40, 1, 25]),
        (json!({"width": 7}), [0, 0, 7, 30, 34]),
        (json!({"x": 39, "y": 29}), [39, 29, 1, 1, 1024]),
        (json!({"x": 30, "height": 4, "scale": null}), [30, 0, 10, 4, 102]),
        (json!({"x": 38, "y": 28, "width": 2, "height": 2, "scale": 512}), [38, 28, 2, 2, 512]),
    ] {
        let expected = json!({"revision": "7f3a91c2-0", "x": x, "y": y, "width": width, "height": height, "scale": scale});
        assert_eq!(answer(&editor, "preview_image", arguments.clone()), expected, "{arguments}");
        let image = preview(&editor, arguments.clone());
        assert_eq!([image[0].len(), image.len()], [(width * scale) as usize, (height * scale) as usize], "{arguments}");
    }
}

#[test]
fn req_016_refuses_previews_outside_the_image_or_over_the_size_limit() {
    let editor = editor(40, 30, &[]);
    for arguments in [json!({"x": 40}), json!({"y": 30}), json!({"x": 33, "width": 8}), json!({"height": 31}), json!({"x": u32::MAX, "width": 1})] {
        assert_eq!(refusal(&editor, "preview_image", arguments.clone()).0, EditorError::OutsideImage, "{arguments}");
    }
    for arguments in [
        json!({"scale": 26}),
        json!({"width": 2, "height": 2, "scale": 513}),
        json!({"width": 1, "height": 1, "scale": u32::MAX}),
        json!({"width": 1025}),
        json!({"y": 1, "height": 1025, "scale": 1}),
    ] {
        let (error, message) = refusal(&editor, "preview_image", arguments.clone());
        assert_eq!(error, EditorError::ResourceLimit, "{arguments}");
        assert!(message.contains("1024") && message.contains("smaller area"), "the limit and the way out: {message}");
    }
    for arguments in [json!({"scale": 0}), json!({"width": 0}), json!({"height": 0}), json!({"x": -1}), json!({"scale": 1.5}), json!({"zoom": 2})] {
        let mut call = arguments.clone();
        call["op"] = "preview_image".into();
        assert!(serde_json::from_value::<Read>(call).is_err(), "{arguments} does not match the definition");
    }
}

#[test]
fn req_016_a_preview_of_the_largest_image_keeps_its_size() {
    let editor = editor(1024, 1024, &[]);
    assert_eq!(answer(&editor, "preview_image", json!({}))["scale"], 1, "no room to enlarge");
    assert_eq!(refusal(&editor, "preview_image", json!({"scale": 2})).0, EditorError::ResourceLimit, "twice the size is over the limit");
}

#[test]
fn req_016_pixels_are_read_as_rows_that_set_pixels_writes_back() {
    let mut editor = editor(3, 3, &[0, 1, 2, 2, 1, 0, 1, 2, 2]);
    let area = json!({"layer": known_ids("layer-1"), "x": 1, "y": 1, "width": 2, "height": 2});
    let result = answer(&editor, "get_pixels", area);
    assert_eq!(result, json!({"revision": "7f3a91c2-1", "rows": ["0100", "0202"]}), "two hex digits per pixel");
    let write = json!({"op": "set_pixels", "layer": known_ids("layer-1"), "x": 1, "y": 1, "rows": result["rows"]});
    let unchanged = serde_json::from_value::<Operation>(write).expect("an operation").apply(&mut editor).expect("write back");
    assert_eq!(unchanged.revision, 1, "nothing changes");
}

#[test]
fn req_016_pixels_of_hidden_and_locked_layers_can_be_read() {
    let mut editor = editor(1, 1, &[1]);
    editor.apply(Edit::Layer(0, LayerEdit::Locked(true))).expect("lock");
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide");
    assert_eq!(
        answer(&editor, "get_pixels", json!({"layer": known_ids("layer-1"), "x": 0, "y": 0, "width": 1, "height": 1}))["rows"],
        json!(["01"]),
        "the pixel"
    );
}

#[test]
fn req_016_refuses_unknown_layers_and_areas_too_large_to_write_back() {
    let editor = editor(137, 101, &[]);
    let area = |width: u32, height: u32| json!({"layer": known_ids("layer-1"), "x": 0, "y": 0, "width": width, "height": height});
    assert_eq!(answer(&editor, "get_pixels", area(100, 100))["rows"].as_array().map(Vec::len), Some(100), "exactly 10,000 pixels");
    for (width, height) in [(137, 73), (1025, 1), (1, 1025)] {
        let (error, message) = refusal(&editor, "get_pixels", area(width, height));
        assert_eq!(error, EditorError::ResourceLimit, "{width}x{height} pixels");
        assert!(["10000", "1024", "smaller area"].iter().all(|part| message.contains(part)), "both limits and the way out: {message}");
    }
    assert_eq!(refusal(&editor, "get_pixels", area(1, 102)).0, EditorError::OutsideImage, "below the image");
    let (error, message) = refusal(&editor, "get_pixels", json!({"layer": known_ids("layer-9"), "x": 0, "y": 0, "width": 1, "height": 1}));
    assert_eq!((error, message.contains(&known_ids("\"layer-9\""))), (EditorError::InvalidReference, true), "the unknown ID is named: {message}");
}

#[test]
fn req_016_a_project_is_read_with_its_revision_and_the_directions_of_its_history() {
    let mut editor = editor(1, 1, &[1]);
    let mut expected = serde_json::to_value(editor.summary()).expect("a summary");
    for (key, value) in [("revision", json!("7f3a91c2-1")), ("can_undo", json!(true)), ("can_redo", json!(false))] {
        expected[key] = value;
    }
    assert_eq!(answer(&editor, "get_project", json!({})), expected, "the summary and the state of the session");
    editor.undo().expect("undo");
    let result = answer(&editor, "get_project", json!({}));
    assert_eq!([&result["revision"], &result["can_undo"], &result["can_redo"]], [&json!("7f3a91c2-2"), &json!(false), &json!(true)], "after an undo");
}

#[test]
fn req_016_only_committed_pixels_are_read_during_a_stroke_or_a_floating_selection() {
    let mut editor = editor(3, 1, &[1, 0, 0]);
    let all = |editor: &Editor| {
        let area = json!({"layer": known_ids("layer-1"), "x": 0, "y": 0, "width": 3, "height": 1});
        (letters(editor, json!({"scale": 1})), answer(editor, "get_pixels", area), answer(editor, "get_project", json!({})))
    };
    let committed = all(&editor);
    editor.begin(CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("start a stroke");
    editor.drag((1, 0)).expect("continue");
    assert_eq!(all(&editor), committed, "during a stroke");
    editor.cancel();
    let whole = Rect { x: 0, y: 0, width: 3, height: 1 };
    let block: Block = editor.project().copy(CelPosition::FIRST, whole).expect("copy");
    editor.preview(CelPosition::FIRST, Region::Move(whole, (2, 0), &block)).expect("float");
    assert_eq!(all(&editor), committed, "during a floating selection");
    editor.commit();
    assert_eq!(letters(&editor, json!({"scale": 1})), ["DLR"], "after the commit");
}

#[test]
fn req_016_the_tool_definitions_match_the_arguments_that_are_accepted() {
    let generator = schemars::generate::SchemaSettings::default().with(|settings| settings.inline_subschemas = true).into_generator();
    let generated = generator.into_root_schema_for::<Read>().to_value();
    let expected: Vec<_> = generated["oneOf"]
        .as_array()
        .expect("one schema per tool")
        .iter()
        .map(|schema| {
            let mut schema = schema.clone();
            let name = schema["properties"].as_object_mut().and_then(|properties| properties.remove("op")).expect("a tag")["const"].clone();
            let required = schema["required"].as_array_mut().expect("the tag is required");
            required.retain(|key| key != "op");
            if required.is_empty() {
                schema.as_object_mut().expect("an object").remove("required");
            }
            without_notes(&mut schema);
            (name, schema)
        })
        .collect();
    let tools: Vec<Value> = serde_json::from_str(READ_TOOLS).expect("the definitions are JSON");
    let written: Vec<_> = tools
        .iter()
        .map(|tool| {
            assert_eq!(tool["annotations"], json!({"readOnlyHint": true, "openWorldHint": false, "untrustedContentHint": true}), "{}", tool["name"]);
            assert!(tool["description"].as_str().is_some_and(|text| !text.is_empty()), "{} is described", tool["name"]);
            for (name, property) in tool["inputSchema"]["properties"].as_object().expect("properties") {
                assert!(property["description"].as_str().is_some_and(|text| !text.is_empty()), "{name} is described");
            }
            let mut schema = tool["inputSchema"].clone();
            without_notes(&mut schema);
            (tool["name"].clone(), schema)
        })
        .collect();
    assert_eq!(written, expected, "names, types, bounds and required arguments");
}

fn without_notes(schema: &mut Value) {
    let object = schema.as_object_mut().expect("an object");
    object.remove("description");
    if object.get("format").is_some_and(|format| format != "uuid") {
        object.remove("format");
    }
    for property in object.get_mut("properties").and_then(Value::as_object_mut).into_iter().flat_map(|properties| properties.values_mut()) {
        without_notes(property);
    }
}
