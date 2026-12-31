#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/png.rs"]
mod picture;
#[path = "common/project.rs"]
mod project;

use editor_core::{
    Block, CelPosition, Command, Direction, Edit, Editor, EditorError, FrameEdit, LayerEdit, NewFrame, Operation, READ_TOOLS, Read, Reading, Rect, Region,
    Rejection, Tool,
};
use ids::{known_ids, known_project};
use picture::decode;
use serde_json::{Value, json};

const DARK: [u8; 4] = [0x99, 0x99, 0x99, 255];
const LIGHT: [u8; 4] = [0xCC, 0xCC, 0xCC, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const UNPAINTED: &[(u32, u32)] = &[];
const COLORS: [[u8; 4]; 3] = [[7, 8, 9, 0], RED, [200, 0, 100, 128]];

fn editor(width: u32, height: u32, pixels: &[u8]) -> Editor {
    let mut editor = Editor::with_session(known_project(&project::project_with_image("Star", width, height, &COLORS)), 0x7f3a_91c2);
    let points: Vec<_> = (0..).zip(pixels).map(|(at, &color)| Command::point((at % width, at / width), color)).collect();
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &points)).expect("draw");
    editor
}

fn frames(width: u32, height: u32, painted: &[&[(u32, u32)]]) -> Editor {
    let mut editor = editor(width, height, &[]);
    for (frame, points) in painted.iter().enumerate() {
        if frame > 0 {
            editor.apply(0, Edit::Frame(frame - 1, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("another frame");
        }
        let points: Vec<_> = points.iter().map(|&at| Command::point(at, 1)).collect();
        editor.apply(0, Edit::Draw(CelPosition { frame, layer: 0 }, &points)).expect("draw");
    }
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
    let (width, _, pixels) = decode(&png);
    pixels.chunks(width as usize).map(<[_]>::to_vec).collect()
}

fn letters(editor: &Editor, arguments: Value) -> Vec<String> {
    let letter = |pixel: &[u8; 4]| match *pixel {
        DARK => 'D',
        LIGHT => 'L',
        RED => 'R',
        [0, 0, 0, 0] => '.',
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
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("add a layer");
    editor.apply(0, Edit::Draw(CelPosition { frame: 0, layer: 1 }, &[Command::point((0, 0), 2)])).expect("draw above");
    assert_eq!(preview(&editor, json!({"scale": 1})), [[[227, 0, 50, 255], RED]], "the upper layer is blended over the lower one");
    editor.apply(0, Edit::Layer(0, LayerEdit::Visible(false))).expect("hide");
    editor.apply(0, Edit::Layer(1, LayerEdit::Visible(false))).expect("hide");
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
fn req_016_every_frame_is_laid_out_from_the_left_and_then_down_and_the_unused_cell_is_transparent() {
    let painted = |last: u32| frames(last + 1, 1, &[&[(0, 0)], &[(last, 0)], &[(1, 0)]]);
    let red = |count: usize| "R".repeat(count);
    let unused = |count: usize| ".".repeat(count);

    let above = format!("R{}L{}DR", "LD".repeat(199), "DL".repeat(199));
    let below = format!("DR{}{}", "DL".repeat(199), unused(400));
    assert_eq!(letters(&painted(399), json!({"frame": "all", "scale": 1})), [above, below], "one gray per pixel");

    let expected: Vec<_> = ["DL", "LD"]
        .iter()
        .map(|gray| [red(2), gray.repeat(398), red(2)].concat())
        .chain(["DL", "LD"].iter().map(|gray| [*gray, red(2).as_str(), &gray.repeat(198), &unused(400)].concat()))
        .collect();
    assert_eq!(letters(&painted(199), json!({"frame": "all", "scale": 2})), expected, "an even scale");

    let expected: Vec<_> = ["DLL", "LDD", "LDD"]
        .iter()
        .map(|gray| [red(3), gray.repeat(238), red(3)].concat())
        .chain(["DLL", "LDD", "LDD"].iter().map(|gray| [*gray, red(3).as_str(), &gray.repeat(118), &unused(360)].concat()))
        .collect();
    assert_eq!(letters(&painted(119), json!({"frame": "all", "scale": 3})), expected, "an odd scale");
}

#[test]
fn req_016_the_same_area_of_every_frame_is_cut_out() {
    let editor = frames(3, 2, &[&[(1, 1), (0, 0)], &[(2, 1)], &[]]);
    assert_eq!(letters(&editor, json!({"frame": "all", "x": 1, "y": 1, "width": 2, "height": 1, "scale": 1})), ["RLDRDL"], "from an odd column and row");
    assert_eq!(letters(&editor, json!({"frame": "all", "x": 1, "y": 1, "scale": 1})), ["RLDRDL"], "to the edges of the image");
}

#[test]
fn req_016_the_answer_about_every_frame_lists_where_each_is_and_how_long_it_is_shown() {
    let mut editor = frames(16, 16, &[UNPAINTED; 32]);
    editor.apply(0, Edit::Frame(31, FrameEdit::Duration { through: 31, duration_ms: 250 })).expect("a time");
    let ids: Vec<_> = editor.project().images()[0].frame_ids().collect();
    let answered = answer(&editor, "preview_image", json!({"frame": "all"}));
    let image = preview(&editor, json!({"frame": "all"}));
    assert_eq!([image[0].len(), image.len()], [960, 960], "six columns and six rows, since seven do not fit at 11 times");
    let listed = answered["frames"].as_array().expect("frames");
    assert_eq!(listed.len(), 32, "every frame");
    for (position, at, duration_ms) in [(0, [0, 0], 100), (5, [800, 0], 100), (6, [0, 160], 100), (31, [160, 800], 250)] {
        assert_eq!(listed[position], json!({"id": ids[position], "position": position, "at": at, "duration_ms": duration_ms}));
    }
    let mut about = answered.clone();
    about.as_object_mut().expect("an object").remove("frames");
    assert_eq!(about, json!({"revision": editor.revision_token(), "x": 0, "y": 0, "width": 16, "height": 16, "scale": 10}), "the area and the scale");
    let small = answer(&editor, "preview_image", json!({"frame": "all", "scale": 1}));
    assert_eq!(small["frames"][31]["at"], json!([496, 0]), "one row when it fits");
}

#[test]
fn req_016_a_project_of_one_frame_can_be_asked_for_every_frame() {
    let editor = editor(2, 1, &[0, 1]);
    let one = answer(&editor, "preview_image", json!({}));
    let mut all = answer(&editor, "preview_image", json!({"frame": "all"}));
    let frame = json!({"id": known_ids("frame-1"), "position": 0, "at": [0, 0], "duration_ms": 100});
    assert_eq!(all.as_object_mut().expect("an object").remove("frames"), Some(json!([frame])));
    assert_eq!((&all, preview(&editor, json!({"frame": "all"}))), (&one, preview(&editor, json!({}))), "the same picture");
}

#[test]
fn req_016_a_preview_of_every_frame_keeps_the_size_limit_and_tells_the_ways_out() {
    let full = frames(65, 64, &[UNPAINTED; 256]);
    let area = |width: u32, height: u32| json!({"frame": "all", "width": width, "height": height});
    let largest = answer(&full, "preview_image", area(64, 64));
    assert_eq!((&largest["scale"], &largest["frames"][255]["at"]), (&json!(1), &json!([960, 960])), "16x16 cells fill the limit exactly");
    assert_eq!(answer(&full, "preview_image", area(32, 32))["scale"], 2, "half the area, twice the scale");
    let (error, message) = refusal(&full, "preview_image", area(65, 64));
    assert_eq!(error, EditorError::ResourceLimit, "15 columns leave no room for 256 frames");
    assert!(["256 frames", "1024", "smaller area", "one frame"].iter().all(|part| message.contains(part)), "{message}");
    let (error, message) = refusal(&full, "preview_image", json!({"frame": "all", "width": 32, "height": 32, "scale": 3}));
    assert_eq!(error, EditorError::ResourceLimit, "a larger scale than fits");
    assert!(["up to 2", "1024", "lower the scale", "smaller area", "one frame"].iter().all(|part| message.contains(part)), "{message}");
    assert_eq!(refusal(&full, "preview_image", json!({"frame": "all", "x": 65})).0, EditorError::OutsideImage, "outside the image");
}

#[test]
fn req_016_only_a_preview_takes_every_frame_and_only_by_that_word() {
    let refused = |mut arguments: Value, tool: &str| {
        arguments["op"] = tool.into();
        serde_json::from_value::<Read>(arguments).expect_err("a refusal").to_string()
    };
    for frame in ["All", "ALL", " all", "", "1", "frame-1"] {
        let message = refused(json!({"frame": frame}), "preview_image");
        assert!(["\"all\"", "get_project", "UUID"].iter().all(|part| message.contains(part)), "{frame:?}: {message}");
    }
    refused(json!({"frame": ["all"]}), "preview_image");
    refused(json!({"frame": "all", "layer": known_ids("layer-1"), "x": 0, "y": 0, "width": 1, "height": 1}), "get_pixels");
    let edit = json!({"op": "flood_fill", "frame": "all", "layer": known_ids("layer-1"), "at": [0, 0], "color": 1});
    assert!(serde_json::from_value::<Operation>(edit).is_err(), "an edit is made in one frame");
    let editor = frames(1, 1, &[&[], &[]]);
    assert_eq!(refusal(&editor, "preview_image", json!({})).0, EditorError::InvalidInput, "several frames still need a choice");
    assert_eq!(refusal(&editor, "preview_image", json!({"frame": known_ids("layer-9")})).0, EditorError::InvalidReference, "an unknown ID");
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
    editor.apply(0, Edit::Layer(0, LayerEdit::Locked(true))).expect("lock");
    editor.apply(0, Edit::Layer(0, LayerEdit::Visible(false))).expect("hide");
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
        assert!(
            ["10000", "1024", "smaller area", "split it into several calls"].iter().all(|part| message.contains(part)),
            "both limits and the way out: {message}"
        );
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
    editor.step(Direction::Undo).expect("undo");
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
    editor.begin(0, CelPosition::FIRST, Tool::Pencil, (1, 0), 1).expect("start a stroke");
    editor.drag((1, 0)).expect("continue");
    assert_eq!(all(&editor), committed, "during a stroke");
    editor.cancel();
    let whole = Rect { x: 0, y: 0, width: 3, height: 1 };
    let block: Block = editor.project().images()[0].copy(CelPosition::FIRST, whole).expect("copy");
    editor.preview(0, CelPosition::FIRST, Region::Move(whole, (2, 0), &block)).expect("float");
    assert_eq!(all(&editor), committed, "during a floating selection");
    editor.commit().expect("commit");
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
