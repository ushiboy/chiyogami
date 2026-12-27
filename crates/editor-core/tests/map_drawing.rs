#![cfg(test)]

#[path = "common/room.rs"]
mod room;

use editor_core::{
    Block, CelPosition, Command, Direction, Edit, Editor, EditorError, FrameEdit, LayerEdit, LayerId, MapEdit, NewImage, NewMap, Project, Rect, TargetId, Tool,
};
use room::{LARGEST_JSON, editor_with_json_room};
use serde_json::{Value, json};

const COLORS: [[u8; 4]; 4] = [[0; 4], [255, 0, 0, 255], [0, 200, 100, 128], [9, 9, 9, 0]];
const WHOLE: Rect = Rect { x: 0, y: 0, width: 5, height: 4 };

fn image(name: &str, side: u32) -> NewImage<'_> {
    NewImage { name, width: side, height: side, colors: &COLORS, id: None, layer: None, frame: None }
}

fn town() -> Editor {
    let mut editor = Editor::new(Project::new("Town", 4, 4, &COLORS).expect("a project"));
    editor.add_image(image("Water", 5)).expect("a second image");
    editor.add_image(image("Hero", 3)).expect("a third image");
    editor.add_image(image("Fence", 4)).expect("a fourth image");
    for (index, size) in [(0, (2, 2)), (1, (2, 2)), (2, (3, 3)), (3, (2, 1))] {
        editor.set_tile_size(index, Some(size)).expect("tiles");
    }
    editor.add_map(NewMap { name: "Village", width: WHOLE.width, height: WHOLE.height, tile_size: (2, 2), id: None, layer: None }).expect("a map");
    editor
}

fn cells(editor: &Editor, layer: usize) -> Vec<u32> {
    editor.project().maps()[0].cells(layer).expect("a layer").to_vec()
}

fn one(tile: u32) -> Block<u32> {
    Block::new(1, vec![tile]).expect("one tile")
}

fn place(editor: &mut Editor, layer: usize, at: (u32, u32), tile: u32) {
    editor.apply_to_map(0, MapEdit::Draw(layer, &[Command::point(at, tile)])).expect("a tile");
}

fn state(editor: &Editor) -> (Project, editor_core::ChangeSet, Result<Vec<u8>, EditorError>) {
    (editor.project().clone(), editor.change_set(), editor.map_rgba(0, WHOLE))
}

fn json(editor: &Editor) -> Value {
    serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON")
}

fn random() -> impl FnMut(usize) -> usize {
    let mut seed = 0x9e37_79b9_u32;
    move |below| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    }
}

#[test]
fn req_020_one_tile_is_drawn_like_one_pixel_with_every_tool() {
    let mut random = random();
    let mut editor = Editor::new(Project::new("Same", 9, 7, &COLORS).expect("a project"));
    editor.set_tile_size(0, Some((9, 7))).expect("one tile");
    editor.add_map(NewMap { name: "Same", width: 9, height: 7, tile_size: (9, 7), id: None, layer: None }).expect("a map");
    let [mut pixels, mut tiles] = [(); 2].map(|()| Editor::new(editor.project().clone()));
    let drawn =
        |pixels: &Editor| pixels.project().images()[0].pixels(CelPosition::FIRST).expect("a layer").iter().map(|&color| u32::from(color)).collect::<Vec<_>>();
    for _ in 0..200 {
        let tool = [Tool::Pencil, Tool::Line, Tool::Rectangle, Tool::Eraser, Tool::Fill][random(5)];
        let at = (random(9) as u32, random(7) as u32);
        pixels.begin(0, CelPosition::FIRST, tool, at, 1).expect("start on the image");
        tiles.begin_on_map(0, 0, tool, at, one(1)).expect("start on the map");
        for _ in 0..random(5) {
            let offset = (random(30) as i32 - 15, random(30) as i32 - 15);
            assert_eq!(pixels.drag(offset), tiles.drag(offset), "{tool:?}");
        }
        let areas = [&mut pixels, &mut tiles].map(|editor| editor.take_dirty().map(|(_, area)| area));
        assert_eq!(areas[0], areas[1], "{tool:?}: the area to repaint");
        let answers = [&mut pixels, &mut tiles].map(|editor| editor.commit().expect("commit"));
        assert_eq!((answers[0], drawn(&pixels)), (answers[1], cells(&tiles, 0)), "{tool:?}");
        if random(4) == 0 {
            let steps = [&mut pixels, &mut tiles].map(|editor| editor.step(Direction::Undo).map(|(change, ..)| change));
            assert_eq!((steps[0], drawn(&pixels)), (steps[1], cells(&tiles, 0)), "undo");
        }
    }
}

#[test]
fn req_020_a_dragged_block_is_placed_side_by_side_and_one_undo_takes_it_back() {
    let mut editor = town();
    let block = || Block::new(2, vec![1, 2, 3, 4]).expect("two by two");
    editor.begin_on_map(0, 0, Tool::Pencil, (1, 1), block()).expect("start");
    editor.drag((1, 1)).expect("inside the block just placed");
    assert_eq!(cells(&editor, 0), [0; 20], "nothing is committed yet");
    editor.drag((3, 0)).expect("the next place to the right, cut off at the edge of the map");
    editor.drag((-1, 0)).expect("back to the left, cut off at the other edge");
    editor.drag((-1, -9)).expect("outside the map");
    let change = editor.commit().expect("commit");
    #[rustfmt::skip]
    let expected = [
        4, 0, 0, 0, 0,
        2, 1, 2, 1, 2,
        4, 3, 4, 3, 4,
        0, 0, 0, 0, 0,
    ];
    assert_eq!((cells(&editor, 0), change.revision, change.can_undo), (expected.to_vec(), 9, true));
    let undone = editor.step(Direction::Undo).expect("undo").0;
    assert_eq!((cells(&editor, 0), undone.can_undo), (vec![0; 20], false), "the whole drag at once");
    editor.step(Direction::Redo).expect("redo");
    assert_eq!(cells(&editor, 0), expected);

    editor.take_dirty();
    editor.begin_on_map(0, 0, Tool::Pencil, (1, 2), block()).expect("start");
    editor.drag((0, -1)).expect("one row up is the next block above");
    editor.cancel();
    assert_eq!(editor.take_dirty().map(|(_, area)| area), Some(Rect { x: 1, y: 0, width: 2, height: 4 }));
    editor.begin_on_map(0, 0, Tool::Eraser, (1, 1), block()).expect("start");
    editor.commit().expect("commit");
    assert_eq!(&cells(&editor, 0)[5..15], [2, 0, 2, 1, 2, 4, 3, 4, 3, 4], "the eraser takes one cell");
    for (width, tiles) in [(0, vec![1]), (2, vec![1]), (2, vec![1, 2, 3]), (1, vec![])] {
        assert_eq!(Block::new(width, tiles), Err(EditorError::InvalidDimensions));
    }
}

#[test]
fn req_020_a_batch_draws_on_one_layer_in_one_undo() {
    let mut editor = town();
    let commands = [Command::rectangle((0, 0), (4, 3), 1), Command::fill((1, 1), 5), Command::line((1, 1), (2, 2), 8), Command::point((0, 0), 0)];
    editor.apply_to_map(0, MapEdit::Draw(0, &commands)).expect("a batch");
    #[rustfmt::skip]
    let expected = [
        0, 1, 1, 1, 1,
        1, 8, 5, 5, 1,
        1, 5, 8, 5, 1,
        1, 1, 1, 1, 1,
    ];
    assert_eq!(cells(&editor, 0), expected);
    let state = editor.change_set();
    assert_eq!(editor.apply_to_map(0, MapEdit::Draw(0, &commands[..0])), Ok(state), "nothing to draw");
    assert_eq!(editor.apply_to_map(0, MapEdit::Draw(0, &[Command::point((0, 1), 1)])), Ok(state), "the same tile is not an edit");
    let (undone, target, frame) = editor.step(Direction::Undo).expect("undo");
    assert_eq!((cells(&editor, 0), undone.can_undo, frame), (vec![0; 20], false, None));
    assert_eq!(target, TargetId::Map(editor.project().maps()[0].id()));
}

#[test]
fn req_020_drawing_that_does_not_fit_the_map_is_refused_and_changes_nothing() {
    let mut editor = town();
    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(None))).expect("a second layer");
    editor.apply_to_map(0, MapEdit::Layer(1, LayerEdit::AddAbove(None))).expect("a third layer");
    editor.apply_to_map(0, MapEdit::Layer(1, LayerEdit::Locked(true))).expect("lock");
    editor.apply_to_map(0, MapEdit::Layer(2, LayerEdit::Visible(false))).expect("hide");
    place(&mut editor, 0, (0, 0), 1);
    place(&mut editor, 0, (1, 0), 1);
    editor.step(Direction::Undo).expect("leave a redo");
    let before = state(&editor);
    let point = |tile| Command::point((1, 1), tile);
    for (layer, at, tile, error) in [
        (0, (1, 1), 9, EditorError::InvalidReference),
        (0, (1, 1), 10, EditorError::InvalidReference),
        (0, (1, 1), 18, EditorError::InvalidReference),
        (0, (5, 0), 1, EditorError::OutsideImage),
        (0, (0, 4), 1, EditorError::OutsideImage),
        (1, (1, 1), 1, EditorError::LayerLocked),
        (2, (1, 1), 1, EditorError::LayerHidden),
        (3, (1, 1), 1, EditorError::InvalidReference),
    ] {
        assert_eq!(editor.apply_to_map(0, MapEdit::Draw(layer, &[point(1), Command::point(at, tile)])), Err(error), "{layer} {at:?} {tile}");
        for tool in [Tool::Pencil, Tool::Line, Tool::Rectangle, Tool::Fill] {
            assert_eq!(editor.begin_on_map(0, layer, tool, at, one(tile)), Err(error), "{tool:?} {layer} {at:?} {tile}");
        }
    }
    let mixed = Block::new(2, vec![1, 9]).expect("two tiles");
    assert_eq!(editor.begin_on_map(0, 0, Tool::Pencil, (4, 0), mixed), Err(EditorError::InvalidReference), "even a tile that is cut off");
    assert_eq!(editor.apply_to_map(0, MapEdit::Draw(0, &[point(1); 10_001])), Err(EditorError::ResourceLimit));
    assert_eq!(state(&editor), before, "the project, the revision, both history directions and the picture stay");

    editor.begin_on_map(0, 0, Tool::Pencil, (2, 2), one(1)).expect("a stroke");
    for refused in [
        editor.apply_to_map(0, MapEdit::Draw(0, &[point(1)])),
        editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::Visible(false))),
        editor.apply(0, Edit::AppendColor([1; 4])),
        editor.begin_on_map(0, 0, Tool::Pencil, (0, 0), one(1)).map(|()| before.1),
        editor.step(Direction::Redo).map(|(change, ..)| change),
    ] {
        assert_eq!(refused, Err(EditorError::PreviewActive));
    }
    assert_ne!(editor.map_rgba(0, WHOLE), before.2.clone().map(|_| vec![]), "the stroke is still there");
    editor.step(Direction::Undo).expect("cancel the stroke");
    assert_eq!(state(&editor), before, "undo during a stroke only cancels it");
}

#[test]
fn req_020_the_layers_of_a_map_are_edited_like_those_of_an_image() {
    let mut editor = town();
    place(&mut editor, 0, (0, 0), 1);
    let id: LayerId = serde_json::from_value(json!("00000000-0000-4000-8000-000000000007")).expect("an ID");
    let added = editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(Some(id)))).expect("add").added;
    assert_eq!(added, Some(editor_core::Added::LayerId(id)));
    place(&mut editor, 1, (1, 0), 5);
    let mut states = vec![editor.project().clone()];
    for (index, edit) in [
        (1, LayerEdit::Rename("Roofs")),
        (1, LayerEdit::Reorder(0)),
        (0, LayerEdit::Visible(false)),
        (0, LayerEdit::AddAbove(None)),
        (0, LayerEdit::Delete),
        (1, LayerEdit::Locked(true)),
    ] {
        editor.apply_to_map(0, MapEdit::Layer(index, edit)).expect("a layer edit");
        states.push(editor.project().clone());
        Project::from_json(editor.project().to_json().expect("save")).expect("cells stay with their layers");
    }
    let map = &editor.project().maps()[0];
    let names: Vec<_> = map.layers().iter().map(|layer| layer.name.as_str()).collect();
    assert_eq!((names, map.cells(0).expect("cells")[0], map.cells(1).expect("cells")[0]), (vec!["Layer 3", "Layer 1"], 0, 1), "the tiles follow their layer");
    for (index, edit, error) in [
        (1, LayerEdit::Delete, EditorError::LayerLocked),
        (0, LayerEdit::Rename(" "), EditorError::InvalidLayerName),
        (0, LayerEdit::Reorder(2), EditorError::InvalidReference),
        (2, LayerEdit::Delete, EditorError::InvalidReference),
        (0, LayerEdit::AddAbove(Some(editor.project().images()[0].layers()[0].id)), EditorError::InvalidReference),
    ] {
        assert_eq!(editor.apply_to_map(0, MapEdit::Layer(index, edit)), Err(error));
        assert_eq!(Some(editor.project()), states.last());
    }
    let revision = editor.change_set();
    assert_eq!(editor.apply_to_map(0, MapEdit::Layer(1, LayerEdit::Locked(true))), Ok(revision), "no change");
    for expected in states.iter().rev().skip(1) {
        editor.step(Direction::Undo).expect("undo");
        assert_eq!(editor.project(), expected);
    }
    for expected in &states[1..] {
        editor.step(Direction::Redo).expect("redo");
        assert_eq!(editor.project(), expected);
    }
    let before = editor.change_set();
    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::Visible(false))).expect("hide");
    let shown = editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::Visible(true))).expect("show");
    assert_eq!((shown.revision, shown.can_undo), (before.revision + 2, before.can_undo));
    editor.step(Direction::Undo).expect("undo");
    assert_eq!(editor.project(), &states[states.len() - 2], "hiding and showing again leaves nothing to undo");
    for _ in 2..16 {
        editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(None))).expect("up to 16 layers");
    }
    assert_eq!(editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(None))), Err(EditorError::ResourceLimit));
    let mut single = town();
    assert_eq!(single.apply_to_map(0, MapEdit::Layer(0, LayerEdit::Delete)), Err(EditorError::LastLayer));
}

#[test]
fn req_005_the_history_belongs_to_the_map_or_the_image_edited_last() {
    let mut editor = town();
    editor.add_map(NewMap { name: "Cave", width: 1, height: 1, tile_size: (2, 2), id: None, layer: None }).expect("a second map");
    let paint = |editor: &mut Editor| editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("a pixel");
    place(&mut editor, 0, (0, 0), 1);
    let placed = editor.project().maps().to_vec();
    paint(&mut editor);
    let (change, target, _) = editor.step(Direction::Undo).expect("the pixel");
    assert_eq!((change.can_undo, target), (false, TargetId::Image(editor.project().images()[0].id())), "the tile cannot be undone any more");
    paint(&mut editor);
    editor.apply_to_map(1, MapEdit::Draw(0, &[Command::point((0, 0), 1)])).expect("a tile on the other map");
    assert_eq!(editor.project().maps()[0], placed[0]);
    let (change, target, _) = editor.step(Direction::Undo).expect("the tile");
    assert_eq!((change.can_undo, target), (false, TargetId::Map(placed[1].id())), "neither the pixel nor the first map");
    place(&mut editor, 0, (1, 0), 1);
    assert!(!editor.step(Direction::Undo).expect("the last tile").0.can_undo, "another map is another history");

    editor.take_dirty();
    editor.apply_to_map(0, MapEdit::Draw(0, &[Command::line((1, 1), (2, 3), 1)])).expect("a line");
    let area = Rect { x: 1, y: 1, width: 2, height: 3 };
    assert_eq!(editor.take_dirty(), Some((TargetId::Map(placed[0].id()), area)), "the area to repaint, in cells");
}

fn blended(bottom: [f64; 4], top: [f64; 4]) -> [f64; 4] {
    let [over, under] = [top[3] / 255.0, bottom[3] / 255.0 * (1.0 - top[3] / 255.0)];
    let total = over + under;
    if top[3] == 0.0 {
        return bottom;
    }
    let mixed = |channel: usize| ((top[channel] * over * 65025.0 + bottom[channel] * under * 65025.0).round() / (total * 65025.0).round() + 1e-9).round();
    [mixed(0), mixed(1), mixed(2), (total * 255.0 + 1e-9).round()]
}

fn picture_from_json(document: &Value) -> Vec<u8> {
    let list = |value: &Value| value.as_array().expect("a list").clone();
    let number = |value: &Value| value.as_u64().expect("a number") as usize;
    let byte = |text: &str, at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
    let composed = |image: &Value, x: usize, y: usize| {
        let mut color = [0.0; 4];
        let at = 2 * (y * number(&image["width"]) + x);
        for (layer, cel) in list(&image["layers"]).iter().zip(list(&image["frames"][0]["cels"])) {
            if layer["visible"] == true {
                let entry = image["palette"][usize::from(byte(cel["pixels"].as_str().expect("pixels"), at))].as_str().expect("a color").to_owned();
                color = blended(color, [1, 3, 5, 7].map(|channel| f64::from(byte(&entry, channel))));
            }
        }
        color
    };
    let map = &document["maps"][0];
    let [width, height, tile_width, tile_height] = ["width", "height", "tile_width", "tile_height"].map(|key| number(&map[key]));
    let mut picture = Vec::new();
    for y in 0..height * tile_height {
        for x in 0..width * tile_width {
            let mut color = [0.0; 4];
            for (layer, cells) in list(&map["layers"]).iter().zip(list(&map["cells"])) {
                let tile = number(&cells["rows"][y / tile_height][x / tile_width]);
                if layer["visible"] != true || tile == 0 {
                    continue;
                }
                let images = list(&document["images"]);
                let image = images.iter().filter(|image| !image["tiles"].is_null() && number(&image["tiles"]["first"]) <= tile);
                let image = image.max_by_key(|image| number(&image["tiles"]["first"])).expect("an image with the tile");
                let (index, columns) = (tile - number(&image["tiles"]["first"]), number(&image["width"]) / number(&image["tiles"]["width"]));
                let corner = (index % columns * tile_width, index / columns * tile_height);
                color = blended(color, composed(image, corner.0 + x % tile_width, corner.1 + y % tile_height));
            }
            picture.extend(color.map(|channel| channel as u8));
        }
    }
    picture
}

#[test]
fn req_020_the_picture_of_a_map_is_the_one_its_file_describes() {
    let mut random = random();
    let mut editor = town();
    for image in 0..2 {
        editor.apply(image, Edit::Layer(0, LayerEdit::AddAbove(None))).expect("a second layer");
        editor.apply(image, Edit::Frame(0, FrameEdit::AddAfter { id: None, duplicate: false })).expect("a second frame");
    }
    for _ in 1..4 {
        editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(None))).expect("a layer");
    }
    for round in 0..60 {
        for _ in 0..8 {
            let cel = CelPosition { frame: random(2), layer: random(2) };
            let point = Command::point((random(4) as u32, random(4) as u32), random(4) as u8);
            editor
                .apply(random(2), Edit::Draw(cel, &[point]))
                .or_else(|error| if error == EditorError::LayerHidden { Ok(editor.change_set()) } else { Err(error) })
                .expect("a pixel");
            let tile = Command::point((random(5) as u32, random(4) as u32), random(9) as u32);
            let drawn = editor.apply_to_map(0, MapEdit::Draw(random(4), &[tile]));
            assert!(matches!(drawn, Ok(_) | Err(EditorError::LayerHidden)), "{drawn:?}");
        }
        editor.apply_to_map(0, MapEdit::Layer(3, LayerEdit::Visible(round % 2 == 0))).expect("show or hide");
        editor.apply(0, Edit::Layer(1, LayerEdit::Visible(round % 3 == 0))).expect("show or hide");
        let picture = editor.map_rgba(0, WHOLE).expect("a picture");
        assert_eq!(picture, picture_from_json(&json(&editor)), "round {round}");
        let part = Rect { x: 1, y: 2, width: 3, height: 2 };
        let expected: Vec<_> = (4..8).flat_map(|y| picture[(y * 10 + 2) * 4..(y * 10 + 8) * 4].to_vec()).collect();
        assert_eq!(editor.map_rgba(0, part), Ok(expected), "a part of it");
    }
    let mut translucent = picture_from_json(&json(&editor));
    translucent.retain(|&value| value != 0 && value != 255);
    assert!(translucent.len() > 20, "the pictures had translucent colors");
}

#[test]
fn req_019_redrawing_an_image_shows_in_every_place_its_tile_was_put() {
    let mut editor = town();
    editor.apply_to_map(0, MapEdit::Draw(0, &[Command::fill((0, 0), 5), Command::point((1, 1), 1)])).expect("tiles");
    assert_eq!(editor.map_rgba(0, WHOLE), Ok(vec![0; 10 * 8 * 4]), "undrawn tiles are transparent");
    let map = editor.project().maps()[0].clone();
    editor.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("draw on the first tile of Water");
    let picture = editor.map_rgba(0, WHOLE).expect("a picture");
    let red = picture.chunks(4).enumerate().filter(|(_, color)| *color == COLORS[1]).map(|(at, _)| (at % 10, at / 10));
    let expected = (0..4).flat_map(|y| (0..5).map(move |x| (2 * x + 1, 2 * y))).filter(|&at| at != (3, 2));
    assert!(red.eq(expected), "everywhere but the cell of the other image");
    assert_eq!(editor.project().maps()[0], map, "the map itself does not change");
}

#[test]
fn req_020_the_picture_shows_a_stroke_in_progress_and_has_a_size_limit() {
    let mut editor = town();
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::fill((0, 0), 2)])).expect("a translucent image");
    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove(None))).expect("a second layer");
    editor.add_map(NewMap { name: "Cave", width: 5, height: 4, tile_size: (2, 2), id: None, layer: None }).expect("a second map");
    editor.apply_to_map(1, MapEdit::Layer(0, LayerEdit::AddAbove(None))).expect("its second layer");
    let cell = |x, y| Rect { x, y, width: 1, height: 1 };
    let blank = Ok(vec![0; 16]);
    editor.begin_on_map(0, 1, Tool::Pencil, (3, 3), one(1)).expect("a stroke");
    assert_eq!(editor.map_rgba(0, cell(3, 3)), Ok(COLORS[2].repeat(4)), "over its own layer alone");
    assert_eq!((editor.map_rgba(0, cell(2, 3)), editor.map_rgba(1, cell(3, 3))), (blank.clone(), blank), "nowhere else");
    assert_eq!(cells(&editor, 1), [0; 20], "not committed");
    editor.cancel();
    assert_eq!(editor.map_rgba(0, cell(3, 3)), Ok(vec![0; 16]));
    for (rect, error) in [
        (cell(5, 0), EditorError::OutsideImage),
        (Rect { width: 0, ..WHOLE }, EditorError::InvalidDimensions),
        (Rect { width: 6, ..WHOLE }, EditorError::OutsideImage),
    ] {
        assert_eq!(editor.map_rgba(0, rect), Err(error), "{rect:?}");
    }
    editor.add_map(NewMap { name: "Wide", width: 65, height: 1, tile_size: (64, 1), id: None, layer: None }).expect("a wide map");
    let wide = |width| Rect { x: 0, y: 0, width, height: 1 };
    assert_eq!(editor.map_rgba(2, wide(64)).map(|rgba| rgba.len()), Ok(4096 * 4), "the largest side");
    assert_eq!(editor.map_rgba(2, wide(65)), Err(EditorError::ResourceLimit));
}

#[test]
fn req_020_tiles_that_would_not_fit_in_the_file_are_not_placed() {
    let map = NewMap { name: "Village", width: 2, height: 1, tile_size: (1, 1), id: None, layer: None };
    let mut small = Editor::new(Project::new("Star", 1004, 928, &COLORS[..2]).expect("a project"));
    let saved = |editor: &Editor| editor.project().to_json().expect("save").len();
    let before = saved(&small);
    small.set_tile_size(0, Some((1, 1))).expect("tiles");
    small.add_map(map).expect("a map");
    let mut editor = editor_with_json_room(saved(&small) - before + 3);
    editor.set_tile_size(0, Some((1, 1))).expect("tiles");
    editor.add_map(map).expect("a map");
    assert_eq!(saved(&editor), LARGEST_JSON - 3, "three bytes are left");
    let at = |x, tile| [Command::point((x, 0), tile)];
    editor.apply_to_map(0, MapEdit::Draw(0, &at(0, 9999))).expect("three digits more fill the file");
    assert_eq!(saved(&editor), LARGEST_JSON);
    editor.apply_to_map(0, MapEdit::Draw(0, &at(0, 100))).expect("a shorter number");
    editor.step(Direction::Undo).expect("back to the full file");
    let before = (editor.project().clone(), editor.change_set());
    assert_eq!(editor.apply_to_map(0, MapEdit::Draw(0, &at(1, 10))), Err(EditorError::ResourceLimit));
    editor.begin_on_map(0, 0, Tool::Pencil, (1, 0), one(10)).expect("a stroke is only checked when it ends");
    editor.take_dirty();
    assert_eq!(editor.commit(), Err(EditorError::ResourceLimit));
    assert_eq!(editor.take_dirty().map(|(_, area)| area), Some(Rect { x: 1, y: 0, width: 1, height: 1 }), "what was shown is painted over");
    assert_eq!((editor.project().clone(), editor.change_set()), before, "the stroke is dropped, and the redo stays");
    editor.step(Direction::Redo).expect("redo");
    editor.apply_to_map(0, MapEdit::Draw(0, &at(1, 10))).expect("there is room again");
    editor.apply_to_map(0, MapEdit::Draw(0, &[Command::point((0, 0), 10), Command::point((1, 0), 100)])).expect("one digit less and one more");
}
