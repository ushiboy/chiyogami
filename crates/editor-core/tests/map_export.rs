#![cfg(test)]

#[path = "common/blend.rs"]
mod blend;
#[path = "common/png.rs"]
mod png;
#[path = "common/project.rs"]
mod project;
#[path = "common/random.rs"]
mod random;

use blend::blended;
use editor_core::{CelPosition, Command, Edit, Editor, EditorError, Image, LayerEdit, MapEdit, NewImage, NewMap, Project, Target};
use png::decode;
use random::random;
use serde_json::{Value, json};

const COLORS: [[u8; 4]; 5] = [[0; 4], [255, 0, 0, 255], [0, 80, 255, 128], [20, 200, 40, 7], [255, 255, 255, 250]];
const TILE: (u32, u32) = (2, 3);

fn exported(project: &Project) -> (Value, Vec<(String, Vec<u8>)>) {
    let export = project.map_export(0).expect("an export");
    let names = export.file_names("town");
    let mut files: Vec<_> = names.into_iter().zip(export.contents("town").expect("files")).collect();
    let (name, map) = files.pop().expect("the map");
    assert_eq!(name, "town.tmj", "the map is the last, so it is never there without its pictures");
    (serde_json::from_slice(&map).expect("JSON"), files)
}

fn number(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a number")).expect("small")
}

fn assembled_as_a_game_does(map: &Value, files: &[(String, Vec<u8>)], shows: impl Fn(&Value) -> bool) -> Vec<u8> {
    let [columns, rows, tile_width, tile_height] = ["width", "height", "tilewidth", "tileheight"].map(|key| number(&map[key]));
    let tilesets: Vec<_> = map["tilesets"].as_array().expect("tilesets").iter().collect();
    let pictures: Vec<_> = tilesets
        .iter()
        .map(|tileset| decode(&files.iter().find(|(name, _)| tileset["image"] == name.as_str()).expect("the picture beside the map").1))
        .collect();
    let mut result = vec![[0.0; 4]; columns * tile_width * rows * tile_height];
    for layer in map["layers"].as_array().expect("layers").iter().filter(|layer| shows(layer)) {
        for (cell, tile) in layer["data"].as_array().expect("cells").iter().map(number).enumerate().filter(|&(_, tile)| tile > 0) {
            let owner = tilesets.iter().rposition(|tileset| number(&tileset["firstgid"]) <= tile).expect("a tileset");
            let index = tile - number(&tilesets[owner]["firstgid"]);
            assert!(index < number(&tilesets[owner]["tilecount"]), "the tile is in its tileset");
            let across = number(&tilesets[owner]["columns"]);
            for y in 0..tile_height {
                for x in 0..tile_width {
                    let source = (index / across * tile_height + y) * pictures[owner].0 as usize + index % across * tile_width + x;
                    let target = (cell / columns * tile_height + y) * columns * tile_width + cell % columns * tile_width + x;
                    result[target] = blended(result[target], pictures[owner].2[source].map(f64::from));
                }
            }
        }
    }
    result.iter().flat_map(|color| color.map(|channel| channel as u8)).collect()
}

fn add_drawn_image(editor: &mut Editor, name: &str, (width, height): (u32, u32), random: &mut impl FnMut(usize) -> usize) {
    editor.add_image(NewImage { name, width, height, colors: &COLORS, id: None, layer: None, frame: None }).expect("an image");
    let image = editor.project().images().len() - 1;
    editor.apply(image, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
    for layer in 0..2 {
        let points: Vec<_> = (0..width * height).map(|at| Command::point((at % width, at / width), random(COLORS.len()) as u8)).collect();
        editor.apply(image, Edit::Draw(CelPosition { frame: 0, layer }, &points)).expect("draw");
    }
    editor.apply(image, Edit::Layer(random(2), LayerEdit::Visible(random(3) > 0))).expect("hide or keep");
}

fn random_town(seed: u32) -> Editor {
    let mut random = random(seed);
    let mut editor = Editor::new(project::project_with_image("Town", 5, 3, &COLORS));
    for (name, size) in [("Same", (5, 7)), ("Same", (4, 3)), ("Other", (6, 8)), ("Unused", (4, 6))] {
        add_drawn_image(&mut editor, name, size, &mut random);
    }
    for image in 0..5 {
        editor.set_tile_size(image, Some(if image == 0 { (1, 1) } else { TILE })).expect("tiles");
    }
    if random(2) == 0 {
        editor.set_tile_size(2, None).expect("a gap in the numbers");
        editor.set_tile_size(1, Some((1, 1))).expect("many tiles");
        editor.set_tile_size(1, Some(TILE)).expect("numbers out of the order of the images");
    }
    let (width, height) = (1 + random(5) as u32, 1 + random(4) as u32);
    editor.add_map(NewMap { name: "Village", width, height, tile_size: TILE, id: None, layer: None }).expect("a map");
    let placeable: Vec<_> =
        editor.project().images()[1..4].iter().filter_map(|image| Some((image.tiles()?.first, image.width() / 2 * (image.height() / 3)))).collect();
    for layer in 0..1 + random(3) {
        if layer > 0 {
            editor.apply_to_map(0, MapEdit::Layer(layer - 1, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
        }
        for at in 0..width * height {
            let (first, count) = placeable[random(placeable.len())];
            if random(4) > 0 {
                let tile = first + random(count as usize) as u32;
                editor.apply_to_map(0, MapEdit::Draw(layer, &[Command::point((at % width, at / width), tile)])).expect("place a tile");
            }
        }
        editor.apply_to_map(0, MapEdit::Layer(layer, LayerEdit::Visible(random(3) > 0))).expect("hide or keep");
    }
    editor
}

#[test]
fn req_021_the_map_put_together_from_its_file_and_its_tiles_is_its_whole_picture() {
    let mut seen = [0; 3];
    for seed in 1..=60 {
        let mut editor = random_town(seed);
        let (map, files) = exported(editor.project());
        let whole = &files[0];
        assert_eq!(whole.0, "town.png");
        assert!(assembled_as_a_game_does(&map, &files, |layer| layer["visible"] == true) == decode(&whole.1).2.concat(), "seed {seed}");
        let hidden = map["layers"].as_array().expect("layers").iter().filter(|layer| layer["visible"] == false).count();
        for layer in 0..editor.project().maps()[0].layers().len() {
            editor.edit_layer(Target::Map(0), layer, LayerEdit::Visible(true)).expect("show it");
        }
        let shown = editor.map_rgba(0, editor.project().maps()[0].rect()).expect("the picture with every layer");
        assert!(assembled_as_a_game_does(&map, &files, |_| true) == shown, "seed {seed}: the hidden layers are in the file too");
        let tilesets = map["tilesets"].as_array().expect("tilesets").len();
        for (count, is_seen) in seen.iter_mut().zip([hidden > 0, tilesets > 1, tilesets < editor.project().images().len() - 2]) {
            *count += usize::from(is_seen);
        }
    }
    assert!(seen.iter().all(|&count| count > 5), "hidden layers, several tilesets and unused images: {seen:?}");
}

#[test]
fn req_021_the_file_has_the_map_in_the_form_of_tiled_with_numbers_packed_from_one() {
    let mut editor = Editor::new(project::project_with_image("Town", 5, 7, &COLORS));
    for name in ["Sea", "Rocks"] {
        add_drawn_image(&mut editor, name, (4, 6), &mut random(1));
    }
    for image in 0..3 {
        editor.set_tile_size(image, Some(TILE)).expect("tiles");
    }
    editor.add_map(NewMap { name: "Village", width: 3, height: 2, tile_size: TILE, id: None, layer: None }).expect("a map");
    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");
    editor.apply_to_map(0, MapEdit::Draw(0, &[Command::point((0, 0), 10), Command::point((2, 1), 2)])).expect("place tiles");
    editor.apply_to_map(0, MapEdit::Layer(1, LayerEdit::Visible(false))).expect("hide");
    editor.apply_to_map(0, MapEdit::Layer(1, LayerEdit::Locked(true))).expect("lock");
    let (map, files) = exported(editor.project());
    let names = editor.project().maps()[0].layers().iter().map(|layer| layer.name.clone()).collect::<Vec<_>>();
    let layer = |id: usize, data: [u32; 6], visible: bool| {
        json!({
            "id": id, "name": names[id - 1], "type": "tilelayer", "x": 0, "y": 0, "width": 3, "height": 2,
            "opacity": 1, "visible": visible, "locked": !visible, "data": data
        })
    };
    let tileset = |number: u32, first: u32, width: u32, height: u32| {
        json!({
            "firstgid": first, "name": format!("town-tiles-{number}"), "image": format!("town-tiles-{number}.png"),
            "imagewidth": width, "imageheight": height, "tilewidth": 2, "tileheight": 3, "columns": 2, "tilecount": 4, "margin": 0, "spacing": 0
        })
    };
    assert_eq!(
        map,
        json!({
            "type": "map", "version": "1.10", "orientation": "orthogonal", "renderorder": "right-down", "infinite": false,
            "width": 3, "height": 2, "tilewidth": 2, "tileheight": 3, "nextlayerid": 3, "nextobjectid": 1,
            "layers": [layer(1, [6, 0, 0, 0, 0, 2], true), layer(2, [0; 6], false)],
            "tilesets": [tileset(1, 1, 5, 7), tileset(2, 5, 4, 6)]
        }),
        "the unused image leaves no gap and gets no file"
    );
    assert_eq!(files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["town.png", "town-tiles-1.png", "town-tiles-2.png"]);
    let images = editor.project().images();
    let export = editor.project().map_export(0).expect("an export");
    let used = export.images().map(Image::name).collect::<Vec<_>>();
    assert_eq!(used, ["Image 1", "Rocks"], "in the order of their files");
    assert_eq!([&files[1].1, &files[2].1], [0, 2].map(|image: usize| images[image].to_png(0).expect("PNG")).each_ref());
}

#[test]
fn req_020_and_021_a_map_of_exactly_4096_pixels_is_drawn_and_exported() {
    let mut editor = Editor::new(project::project_with_image("Road", 4, 1, &COLORS));
    editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((1, 0), 1)])).expect("draw");
    editor.set_tile_size(0, Some((4, 1))).expect("one tile");
    editor.add_map(NewMap { name: "Road", width: 1024, height: 1, tile_size: (4, 1), id: None, layer: None }).expect("a map");
    editor.apply_to_map(0, MapEdit::Draw(0, &[Command::fill((0, 0), 1)])).expect("place the tile everywhere");
    let picture = [COLORS[0], COLORS[1], COLORS[0], COLORS[0]].repeat(1024);
    assert_eq!(editor.map_rgba(0, editor.project().maps()[0].rect()).expect("the picture"), picture.concat());
    let (_, files) = exported(editor.project());
    assert_eq!(decode(&files[0].1), (4096, 1, picture));
}

#[test]
fn req_021_an_empty_map_has_no_tileset_and_a_transparent_picture() {
    let mut editor = Editor::new(project::project_with_image("Town", 2, 3, &COLORS));
    editor.set_tile_size(0, Some(TILE)).expect("tiles");
    editor.add_map(NewMap { name: "Village", width: 2, height: 2, tile_size: TILE, id: None, layer: None }).expect("a map");
    let (map, files) = exported(editor.project());
    assert_eq!((&map["tilesets"], &map["layers"][0]["data"]), (&json!([]), &json!([0, 0, 0, 0])));
    assert_eq!((files.len(), decode(&files[0].1).2), (1, vec![[0; 4]; 24]));
}

#[test]
fn req_021_the_map_may_be_left_out_only_while_the_project_has_one() {
    let mut editor = Editor::new(project::project_with_image("Town", 2, 3, &COLORS));
    let refused = |editor: &Editor, map| editor.project().map_position(map).expect_err("no map can be chosen");
    let none = refused(&editor, None);
    assert_eq!((none.error, none.message.as_str()), (EditorError::InvalidInput, "the project has no map; add one with add_map first"));
    let add = |editor: &mut Editor| editor.add_map(NewMap { name: "Village", width: 1, height: 1, tile_size: TILE, id: None, layer: None }).expect("a map");
    add(&mut editor);
    assert_eq!(editor.project().map_position(None), Ok(0));
    add(&mut editor);
    let several = refused(&editor, None);
    assert_eq!(several.message, "the project has 2 maps; pass map, an ID from get_project or validate");
    let [first, second] = [0, 1].map(|index: usize| editor.project().maps()[index].id());
    assert_eq!([first, second].map(|id| editor.project().map_position(Some(id))), [Ok(0), Ok(1)]);
    editor.delete_map(0).expect("delete it");
    assert_eq!(refused(&editor, Some(first)).error, EditorError::InvalidReference);
}
