#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/project.rs"]
mod project;
#[path = "common/random.rs"]
mod random;

use std::collections::{BTreeMap, BTreeSet};

use editor_core::{Command, Direction, Edit, Editor, EditorError, FrameEdit, LayerEdit, NewFrame, Read, Rejection, parse_call};
use ids::{known_ids, known_project};
use random::random;
use serde_json::{Value, json};

const CLEAR: [u8; 4] = [7, 8, 9, 0];
const NES_GREEN: [u8; 4] = [0x00, 0x81, 0x00, 0xFF];
const CONSOLES: [(&str, usize); 4] = [("game_boy", 4), ("game_boy_color", 4), ("nes", 4), ("snes", 16)];

fn editor(width: u32, height: u32, colors: &[[u8; 4]], pixels: &[u8]) -> Editor {
    let mut editor = Editor::with_session(known_project(&project::project_with_image("Star", width, height, colors)), 0x7f3a_91c2);
    paint(&mut editor, (0, 0), pixels);
    editor
}

fn paint(editor: &mut Editor, (frame, layer): (usize, usize), pixels: &[u8]) {
    let width = editor.project().images()[0].width();
    let points: Vec<_> = (0..).zip(pixels).map(|(at, &color)| Command::point((at % width, at / width), color)).collect();
    editor.apply(0, Edit::Draw(editor_core::CelPosition { frame, layer }, &points)).expect("draw");
}

fn grays(count: u8) -> Vec<[u8; 4]> {
    std::iter::once(CLEAR).chain((0..count).map(|gray| [gray * 10, gray * 10, gray * 10, 255])).collect()
}

fn check(editor: &Editor, arguments: &Value) -> Result<Value, Rejection> {
    let mut arguments = arguments.clone();
    arguments["op"] = "check_console".into();
    let read = serde_json::from_str(&known_ids(&arguments.to_string())).expect("arguments of the tool");
    editor.read(read).map(|reading| serde_json::to_value(reading).expect("JSON"))
}

fn answer(editor: &Editor, console: &str) -> Value {
    check(editor, &json!({"console": console})).expect("a result")
}

fn tiles(answer: &Value) -> Vec<[u64; 3]> {
    answer["crowded_tiles"]
        .as_array()
        .expect("frames")
        .iter()
        .flat_map(|frame| serde_json::from_value::<Vec<[u64; 3]>>(frame["tiles"].clone()).expect("tiles"))
        .collect()
}

#[test]
fn req_022_a_tile_may_hold_4_colors_or_16_on_the_snes_and_transparency_is_one_of_them() {
    for (console, limit) in CONSOLES {
        for first in [1, 0] {
            let pixels = |count: usize| (0..64).map(|at| first + (at % count) as u8).collect::<Vec<_>>();
            let fitting = answer(&editor(8, 8, &grays(20), &pixels(limit)), console);
            assert_eq!((&fitting["tile_limit"], tiles(&fitting)), (&json!(limit), vec![]), "{console}: {limit} colors from {first}");
            let crowded = answer(&editor(8, 8, &grays(20), &pixels(limit + 1)), console);
            assert_eq!(tiles(&crowded), [[0, 0, limit as u64 + 1]], "{console}: one more color from {first}");
        }
    }
}

#[test]
fn req_022_transparent_indices_and_indices_of_the_same_color_count_once() {
    let red = [255, 0, 0, 255];
    let editor = editor(4, 2, &[CLEAR, [255, 0, 0, 0], red, red, [0, 0, 0, 255], [255; 4]], &[0, 1, 2, 3, 4, 5, 0, 1]);
    assert_eq!(tiles(&answer(&editor, "game_boy")), Vec::<[u64; 3]>::new(), "transparent, red, black and white");
}

#[test]
fn req_022_what_is_left_at_the_right_and_bottom_is_a_tile_too() {
    let mut pixels = vec![0; 10 * 11];
    for (at, color) in [(8, 1), (9, 2), (18, 3), (19, 4), (80, 1), (81, 2), (90, 3), (91, 4), (98, 1), (108, 2)] {
        pixels[at] = color;
    }
    assert_eq!(tiles(&answer(&editor(10, 11, &grays(4), &pixels), "nes")), [[8, 0, 5], [0, 8, 5]], "the top-left corner and the number of colors");
}

#[test]
fn req_022_only_the_visible_layers_as_they_are_put_together_count() {
    let mut editor = editor(8, 1, &grays(8), &[1, 2, 3, 4, 5, 6, 7, 8]);
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
    paint(&mut editor, (0, 1), &[0, 0, 0, 0, 1, 1, 1, 1]);
    assert_eq!(tiles(&answer(&editor, "nes")), Vec::<[u64; 3]>::new(), "the covered pixels do not count");
    editor.apply(0, Edit::Layer(1, LayerEdit::Visible(false))).expect("hide");
    assert_eq!(tiles(&answer(&editor, "nes")), [[0, 0, 8]], "a hidden layer covers nothing");
}

#[test]
fn req_022_a_translucent_color_is_on_no_console_but_what_it_makes_of_the_color_below_may_be() {
    let shadow = [0, 0, 0, 0x50];
    let mut editor = editor(3, 1, &[CLEAR, shadow, [200, 100, 50, 255], [0, 0, 0, 1]], &[2, 0, 3]);
    editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
    paint(&mut editor, (0, 1), &[1, 1, 0]);
    for (console, _) in CONSOLES {
        let mut expected = ["#00000050", "#00000001"].map(|color| json!({"color": color, "nearest": "#000000FF"})).to_vec();
        if console == "nes" {
            expected.insert(0, json!({"color": "#894522FF", "nearest": "#803900FF"}));
        }
        assert_eq!(answer(&editor, console)["wrong_colors"], json!(expected), "{console}");
    }
}

#[test]
fn req_022_only_the_nes_lacks_opaque_colors_and_the_answer_gives_the_nearest() {
    let greens_and_browns = [CLEAR, NES_GREEN, [0x3F, 0x87, 0x40, 0xFF], [0x6B, 0x4A, 0x2F, 0xFF], [0, 0x82, 0, 0xFF], [1, 2, 3, 0xFF]];
    let editor = editor(4, 1, &greens_and_browns, &[1, 2, 3, 4]);
    let expected = json!([
        {"color": "#3F8740FF", "nearest": "#008100FF"},
        {"color": "#6B4A2FFF", "nearest": "#803900FF"},
        {"color": "#008200FF", "nearest": "#008100FF"},
    ]);
    assert_eq!(answer(&editor, "nes")["wrong_colors"], expected, "in the order they are met, without colors that are not drawn");
    for console in ["game_boy", "game_boy_color", "snes"] {
        assert_eq!(answer(&editor, console)["wrong_colors"], json!([]), "{console}");
    }
}

#[test]
fn req_022_the_nes_has_the_colors_of_the_published_palette() {
    let published = [[0x57, 0x57, 0x57, 0xFF], [0, 0, 0, 0xFF], [0xFD, 0xC6, 0xCA, 0xFF], [0xB0, 0xE8, 0xE3, 0xFF], [0xB3, 0xB3, 0xB3, 0xFF]];
    let colors: Vec<_> = std::iter::once(CLEAR).chain(published).collect();
    assert_eq!(answer(&editor(5, 1, &colors, &[1, 2, 3, 4, 5]), "nes")["wrong_colors"], json!([]));
}

#[test]
fn req_022_the_limits_and_colors_of_a_console_are_those_of_the_check_and_need_no_project() {
    let editor = editor(1, 1, &[CLEAR], &[0]);
    let read = |console: &str| parse_call::<Read>("get_console", json!({"console": console}).as_object().expect("an object").clone()).expect("a console");
    let limits = |console: &str| {
        let alone = serde_json::to_value(read(console).without_project()).expect("JSON");
        assert_eq!(serde_json::to_value(editor.read(read(console)).expect("a result")).expect("JSON"), alone, "{console}: the same with a project open");
        alone
    };
    assert_eq!(limits("game_boy"), json!({"tile_limit": 4, "image_limit": 4}));
    assert_eq!(limits("game_boy_color"), json!({"tile_limit": 4}));
    assert_eq!(limits("snes"), json!({"tile_limit": 16}));

    let nes = limits("nes");
    let colors: Vec<_> = nes["colors"].as_array().expect("colors").iter().map(|color| color.as_str().expect("a color")).collect();
    assert_eq!(nes, json!({"tile_limit": 4, "colors": colors}));
    assert_eq!((colors.len(), colors[0], colors[53]), (54, "#575757FF", "#B3B3B3FF"));
    let rgba: Vec<_> = colors.iter().map(|color| u32::from_str_radix(&color[1..], 16).expect("hexadecimal").to_be_bytes()).collect();
    let drawn: Vec<_> = (1..=54).collect();
    let painted = self::editor(54, 1, &[vec![CLEAR], rgba].concat(), &drawn);
    assert_eq!(answer(&painted, "nes")["wrong_colors"], json!([]), "the check accepts every color it lists");
}

#[test]
fn req_016_only_the_question_about_a_console_is_answered_without_a_project() {
    for (tool, arguments) in [("get_project", json!({})), ("preview_image", json!({})), ("check_console", json!({"console": "nes"}))] {
        let read: Read = parse_call(tool, arguments.as_object().expect("an object").clone()).expect("arguments of the tool");
        assert!(read.without_project().is_none(), "{tool}");
    }
}

#[test]
fn req_022_the_game_boy_shows_4_colors_in_all_the_frames_asked_for() {
    let mut editor = editor(16, 1, &grays(5), &[1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 0, 0]);
    editor
        .apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: Some(known_ids("frame-2").parse().expect("an ID")), duration_ms: None, content: NewFrame::Empty }))
        .expect("a frame");
    paint(&mut editor, (1, 0), &[3, 4, 0, 0]);
    assert_eq!(answer(&editor, "game_boy").get("image_colors"), None, "4 colors and transparency");
    paint(&mut editor, (1, 0), &[3, 4, 0, 0, 0, 0, 0, 0, 5]);
    let whole = answer(&editor, "game_boy");
    assert_eq!((&whole["image_colors"], tiles(&whole)), (&json!({"used": 5, "limit": 4}), vec![]), "no tile is too full");
    let one = check(&editor, &json!({"console": "game_boy", "frame": "frame-2"})).expect("a result");
    assert_eq!(one.get("image_colors"), None, "3 colors in the second frame");
    for console in ["game_boy_color", "nes", "snes"] {
        assert_eq!(answer(&editor, console).get("image_colors"), None, "{console}");
    }
}

#[test]
fn req_022_the_answer_groups_the_tiles_by_frame_and_one_frame_can_be_asked_for() {
    let mut editor = editor(8, 1, &grays(6), &[1, 2, 3, 4, 5]);
    for (after, id) in [(0, "frame-2"), (1, "frame-3")] {
        editor
            .apply(0, Edit::Frame(after, FrameEdit::AddAfter { id: Some(known_ids(id).parse().expect("an ID")), duration_ms: None, content: NewFrame::Empty }))
            .expect("a frame");
    }
    paint(&mut editor, (2, 0), &[1, 2, 3, 4, 5, 6]);
    let expected = |tiles: Value| {
        json!({
            "revision": editor.revision_token(), "tile_limit": 4, "wrong_colors": [], "more_colors": 0, "crowded_tiles": tiles, "more_tiles": 0
        })
    };
    let [first, last] = [json!({"frame": known_ids("frame-1"), "tiles": [[0, 0, 6]]}), json!({"frame": known_ids("frame-3"), "tiles": [[0, 0, 7]]})];
    assert_eq!(answer(&editor, "game_boy_color"), expected(json!([first, last])), "a frame without notices is left out");
    for (frame, tiles) in [("frame-2", json!([])), ("frame-3", json!([last]))] {
        let arguments = json!({"console": "game_boy_color", "frame": frame, "image": "image-1"});
        assert_eq!(check(&editor, &arguments).expect("a result"), expected(tiles), "{frame}");
    }
}

#[test]
fn req_022_lists_100_tiles_and_100_colors_and_counts_the_rest() {
    let colors: Vec<_> = std::iter::once(CLEAR).chain((1..=101).map(|n| [n, 1, 2, 255])).collect();
    for (count, more) in [(100, 0), (101, 1)] {
        let row: Vec<u8> = (0..count * 8).map(|at| if at % 8 < 5 { (at / 8 + at % 8) as u8 % 101 + 1 } else { 0 }).collect();
        let answer = answer(&editor(count * 8, 1, &colors[..=count as usize], &row.iter().map(|&n| n.min(count as u8)).collect::<Vec<_>>()), "nes");
        let lengths = (answer["wrong_colors"].as_array().expect("colors").len(), tiles(&answer).len());
        assert_eq!((lengths, &answer["more_colors"], &answer["more_tiles"]), ((100, 100), &json!(more), &json!(more)), "{count}");
    }
}

#[test]
fn req_022_the_image_and_the_frame_are_chosen_as_for_the_other_reading_tools() {
    let mut editor = editor(1, 1, &grays(1), &[1]);
    let add = r##"{"op":"add_image","name":"Tree","width":1,"height":1,"palette":["#00000000"],"id":"image-2","layer_id":"layer-2","frame_id":"frame-2"}"##;
    serde_json::from_str::<editor_core::Operation>(&known_ids(add)).expect("an operation").apply(&mut editor).expect("another image");
    for (arguments, error, parts) in [
        (json!({}), EditorError::InvalidInput, ["2 images", "pass image"]),
        (json!({"image": "layer-1"}), EditorError::InvalidReference, ["no image", "get_project"]),
        (json!({"frame": "layer-1"}), EditorError::InvalidReference, ["no frame", "get_project"]),
        (json!({"image": "image-1", "frame": "frame-2"}), EditorError::InvalidReference, ["the frame", "image"]),
    ] {
        let mut asked = arguments.clone();
        asked["console"] = "nes".into();
        let refusal = check(&editor, &asked).expect_err("a refusal");
        assert_eq!(refusal.error, error, "{arguments}");
        assert!(parts.iter().all(|part| refusal.message.contains(part)), "{arguments}: {}", refusal.message);
    }
    check(&editor, &json!({"console": "nes", "frame": "frame-2"})).expect("the frame decides the image");
}

#[test]
fn req_022_checking_changes_nothing_and_leaves_out_what_is_not_committed() {
    let mut editor = editor(4, 1, &grays(6), &[1, 2, 3, 4]);
    editor.apply(0, Edit::Draw(editor_core::CelPosition::FIRST, &[Command::point((0, 0), 5)])).expect("draw");
    editor.step(Direction::Undo).expect("undo");
    let state = |editor: &Editor| (editor.project().clone(), serde_json::to_value(editor.state()).expect("JSON"));
    let before = state(&editor);
    let answers = CONSOLES.map(|(console, _)| answer(&editor, console));
    assert_eq!(state(&editor), before, "the project, the revision and both directions of the history");
    editor.begin(0, editor_core::CelPosition::FIRST, editor_core::Tool::Pencil, (0, 0), 6).expect("a stroke");
    assert_eq!(CONSOLES.map(|(console, _)| answer(&editor, console)), answers, "during a stroke");
}

fn over(bottom: [u64; 4], top: [u64; 4]) -> [u64; 4] {
    if top[3] == 0 {
        return bottom;
    }
    let below = bottom[3] * (255 - top[3]);
    let total = top[3] * 255 + below;
    let mixed = |channel: usize| (2 * (top[channel] * top[3] * 255 + bottom[channel] * below) + total) / (2 * total);
    [mixed(0), mixed(1), mixed(2), (2 * total + 255) / 510]
}

#[test]
fn req_022_random_pictures_give_the_notices_counted_pixel_by_pixel() {
    let mut random = random(0x2022);
    let mut met = BTreeSet::new();
    for round in 0..60 {
        let (width, height) = (1 + random(27) as u32, 1 + random(27) as u32);
        let colors: Vec<_> = std::iter::once(CLEAR)
            .chain((0..19).map(|n| {
                let alpha = [255, 255, 255, 0, 128, 77][random(6)];
                if n < 4 { [NES_GREEN, [0; 4], [0, 0, 0, 255], [255; 4]][n] } else { [random(256) as u8, random(256) as u8, random(256) as u8, alpha] }
            }))
            .collect();
        let mut editor = editor(width, height, &colors, &[]);
        let shown: Vec<bool> = (0..3).map(|_| random(4) > 0).collect();
        for layer in 1..3 {
            editor.apply(0, Edit::Layer(layer - 1, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
        }
        editor.apply(0, Edit::Frame(0, FrameEdit::AddAfter { id: None, duration_ms: None, content: NewFrame::Empty })).expect("a frame");
        let spread = 2 + random(18);
        let mut pictures = Vec::new();
        for frame in 0..2 {
            let mut picture = vec![[0_u64; 4]; (width * height) as usize];
            for (layer, is_shown) in shown.iter().enumerate() {
                let pixels: Vec<u8> = picture.iter().map(|_| if random(3) == 0 { 0 } else { random(spread) as u8 }).collect();
                paint(&mut editor, (frame, layer), &pixels);
                if *is_shown {
                    picture = picture.iter().zip(&pixels).map(|(&below, &index)| over(below, colors[usize::from(index)].map(u64::from))).collect();
                }
            }
            pictures.push(picture);
        }
        for (layer, _) in shown.iter().enumerate().filter(|(_, is_shown)| !**is_shown) {
            editor.apply(0, Edit::Layer(layer, LayerEdit::Visible(false))).expect("hide");
        }
        let seen = |color: [u64; 4]| if color[3] == 0 { [0; 4] } else { color };
        let used: BTreeSet<_> = pictures.iter().flatten().copied().map(seen).filter(|color| color[3] > 0).collect();
        for (console, limit) in CONSOLES {
            let answer = answer(&editor, console);
            let mut crowded = Vec::new();
            for picture in &pictures {
                let mut held = BTreeMap::<_, BTreeSet<_>>::new();
                for (at, &color) in (0..).zip(picture) {
                    held.entry((at / width / 8 * 8, at % width / 8 * 8)).or_default().insert(seen(color));
                }
                crowded
                    .extend(held.iter().filter(|(_, colors)| colors.len() > limit).map(|(&(y, x), colors)| [u64::from(x), u64::from(y), colors.len() as u64]));
            }
            assert_eq!(tiles(&answer), crowded, "round {round}, {console}: the tiles");
            let is_wrong = |color: &&[u64; 4]| color[3] < 255 || console == "nes" && !matches!(color, [0, 129, 0, _] | [0, 0, 0, _] | [255, 255, 255, _]);
            let expected: BTreeSet<_> = used.iter().filter(is_wrong).map(|[r, g, b, a]| format!("#{r:02X}{g:02X}{b:02X}{a:02X}")).collect();
            let wrong = answer["wrong_colors"].as_array().expect("colors");
            let named: BTreeSet<_> = wrong.iter().map(|wrong| wrong["color"].as_str().expect("a color").to_owned()).collect();
            assert!(named.is_subset(&expected), "round {round}, {console}: {named:?} in {expected:?}");
            assert_eq!(wrong.len() + answer["more_colors"].as_u64().expect("a number") as usize, expected.len(), "round {round}, {console}: the colors");
            let image_colors = (console == "game_boy" && used.len() > 4).then(|| json!({"used": used.len(), "limit": 4}));
            assert_eq!(answer.get("image_colors"), image_colors.as_ref(), "round {round}, {console}: the whole");
            met.insert((console, crowded.is_empty(), expected.is_empty()));
        }
    }
    assert!(met.len() >= 10, "pictures with and without notices: {met:?}");
}
