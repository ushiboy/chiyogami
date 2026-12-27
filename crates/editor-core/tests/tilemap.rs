#![cfg(test)]

#[path = "common/room.rs"]
mod room;

use std::collections::HashMap;

use editor_core::{
    Added, Block, CelPosition, ChangeSet, Command, Direction, Edit, Editor, EditorError, Image, ImageId, LayerEdit, LayerId, MapEdit, NewImage, NewMap,
    Project, Rejection, Target, TilemapId, Tileset, Tool,
};
use room::{LARGEST_JSON, editor_with_json_room};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const COLORS: [[u8; 4]; 2] = [[0; 4], [255, 0, 0, 255]];
const FOREST: NewMap<'_> = NewMap { name: "Forest", width: 3, height: 2, tile_size: (2, 2), id: None, layer: None };

fn id<T: DeserializeOwned>(number: usize) -> T {
    serde_json::from_str(&format!("\"00000000-0000-4000-8000-{number:012}\"")).expect("an ID")
}

fn image(name: &str) -> NewImage<'_> {
    NewImage { name, width: 4, height: 4, colors: &COLORS, id: None, layer: None, frame: None }
}

fn tiles(first: u32, width: u32, height: u32) -> Option<Tileset> {
    Some(Tileset { first, width, height })
}

fn numbers(editor: &Editor) -> Vec<Option<Tileset>> {
    editor.project().images().iter().map(Image::tiles).collect()
}

fn town() -> Editor {
    let mut editor = Editor::new(Project::new("Town", 4, 4, &COLORS).expect("a project"));
    editor.add_image(image("Meadow")).expect("a second image");
    editor.add_image(image("Water")).expect("a third image");
    for image in 0..3 {
        editor.set_tile_size(image, Some((2, 2))).expect("four tiles");
    }
    editor.add_map(NewMap { layer: Some(id(1)), ..FOREST }).expect("a map");
    editor
}

fn edited(editor: &Editor, edit: impl FnOnce(&mut Value)) -> Editor {
    let mut document = serde_json::from_str(&editor.project().to_json().expect("save")).expect("JSON");
    edit(&mut document);
    Editor::new(Project::from_json(document.to_string()).expect("the edited project"))
}

fn placed(editor: &Editor, rows: Value) -> Editor {
    edited(editor, |document| document["maps"][0]["cells"][0]["rows"] = rows)
}

fn leave_an_undo_and_a_redo(editor: &mut Editor) {
    for x in 0..2 {
        editor.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((x, 0), 1)])).expect("a point");
    }
    editor.step(Direction::Undo).expect("leave a redo");
}

fn assert_refused(editor: &mut Editor, error: EditorError, edit: impl FnOnce(&mut Editor) -> Result<ChangeSet, Rejection>) -> String {
    let before = (editor.project().clone(), editor.change_set());
    let rejection = edit(editor).expect_err("the edit is refused");
    assert_eq!(rejection.error, error, "{}", rejection.message);
    assert_eq!((editor.project().clone(), editor.change_set()), before, "the project, the revision and both history directions stay");
    rejection.message
}

fn assert_one_revision(change: &ChangeSet, before: &ChangeSet) {
    assert_eq!((change.revision, change.can_undo, change.can_redo), (before.revision + 1, false, false), "one revision and no undo step");
}

#[test]
fn req_019_the_tiles_of_each_image_take_the_first_free_numbers_and_the_others_keep_theirs() {
    let mut editor = Editor::new(Project::new("Town", 5, 4, &COLORS).expect("a project"));
    for name in ["Meadow", "Water"] {
        editor.add_image(image(name)).expect("an image");
    }
    leave_an_undo_and_a_redo(&mut editor);
    let before = editor.change_set();
    assert_one_revision(&editor.set_tile_size(0, Some((2, 2))).expect("pixels may be left over"), &before);
    editor.set_tile_size(1, Some((2, 2))).expect("four tiles");
    editor.set_tile_size(2, Some((1, 4))).expect("another size");
    assert_eq!(numbers(&editor), [tiles(1, 2, 2), tiles(5, 2, 2), tiles(9, 1, 4)]);
    editor.set_tile_size(0, Some((4, 4))).expect("fewer tiles");
    assert_eq!(numbers(&editor), [tiles(1, 4, 4), tiles(5, 2, 2), tiles(9, 1, 4)], "its own numbers are free for itself");
    editor.set_tile_size(1, Some((2, 1))).expect("one tile more than fits in the gap");
    assert_eq!(numbers(&editor), [tiles(1, 4, 4), tiles(13, 2, 1), tiles(9, 1, 4)]);
    editor.set_tile_size(1, Some((1, 1))).expect("more tiles than fit in the gap");
    assert_eq!(numbers(&editor), [tiles(1, 4, 4), tiles(13, 1, 1), tiles(9, 1, 4)]);
    editor.set_tile_size(0, None).expect("no tiles");
    editor.set_tile_size(1, Some((2, 1))).expect("eight tiles");
    assert_eq!(numbers(&editor), [None, tiles(1, 2, 1), tiles(9, 1, 4)], "a gap of just the size is used");
}

#[test]
fn req_019_setting_the_same_tile_size_is_not_an_edit_and_a_size_without_tiles_is_refused() {
    let mut editor = town();
    leave_an_undo_and_a_redo(&mut editor);
    let state = editor.change_set();
    assert_eq!(editor.set_tile_size(1, Some((2, 2))), Ok(state));
    assert_eq!(editor.project().tile_grid(1, (3, 2)), Ok((1, 2)), "columns and rows, with a column of pixels left over");
    for size in [(0, 2), (2, 0), (5, 1), (1, 5), (u32::MAX, u32::MAX)] {
        let message = assert_refused(&mut editor, EditorError::InvalidDimensions, |editor| editor.set_tile_size(1, Some(size)));
        assert!(message.contains("at most 4 × 4"), "{message}");
        assert_eq!(editor.project().tile_grid(1, size).expect_err("no grid either").message, message);
    }
    editor.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("a stroke");
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.set_tile_size(1, None));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.add_map(FOREST));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.rename_map(0, "Wood"));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.delete_map(0));
    assert_eq!(editor.check_map_deletion(0).map_err(|rejection| rejection.error), Err(EditorError::PreviewActive));
}

#[test]
fn req_019_a_tile_on_a_map_keeps_the_tile_size_and_the_image_and_the_refusal_names_the_map_and_its_layers() {
    let mut editor = edited(&town(), |document| {
        let map = &mut document["maps"][0];
        map["layers"] = (1..=5)
            .map(|number| json!({"id": id::<LayerId>(number), "name": format!("Layer {number}"), "visible": number != 1, "locked": number == 1}))
            .collect();
        let rows = |number| if number == 1 { json!([[0, 0, 5], [8, 1, 6]]) } else { json!([[0, 0, 0], [0, 7, 0]]) };
        map["cells"] = (1..=5).map(|number| json!({"layer_id": id::<LayerId>(number), "rows": rows(number)})).collect();
        let mut forest = map.clone();
        forest["id"] = json!(id::<TilemapId>(9));
        forest["name"] = json!("River");
        forest["layers"] = json!([{"id": id::<LayerId>(9), "name": "Ground", "visible": true, "locked": false}]);
        forest["cells"] = json!([{"layer_id": id::<LayerId>(9), "rows": [[0, 0, 0], [5, 0, 0]]}]);
        document["maps"].as_array_mut().expect("maps").push(forest);
    });
    leave_an_undo_and_a_redo(&mut editor);
    let expected = "Meadow is used on map Forest: 3 cells of layer Layer 1 (first at 2, 0), 1 cell of layer Layer 2 (first at 1, 1) and \
                    1 cell of layer Layer 3 (first at 1, 1), and 3 more layers. Erase them or delete the map first";
    assert_eq!(assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.delete_image(1)), expected);
    for size in [None, Some((1, 1))] {
        assert_eq!(assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.set_tile_size(1, size)), expected);
    }
    assert_eq!(editor.check_image_deletion(1).expect_err("in use").message, expected, "the page asks before the deletion");
    let state = editor.change_set();
    assert_eq!(editor.set_tile_size(1, Some((2, 2))), Ok(state), "the size it has is no change");

    let mut two = placed(&town(), json!([[5, 0, 1], [0, 1, 0]]));
    let message = assert_refused(&mut two, EditorError::InvalidReference, |editor| editor.delete_image(1));
    assert_eq!(message, "Meadow is used on map Forest: 1 cell of layer Layer 1 (first at 0, 0). Erase them or delete the map first");
    two.delete_image(2).expect("Water is not on the map");
    two.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("drawing on a placed tile is an edit");
    two.delete_map(0).expect("the map goes");
    two.delete_image(1).expect("nothing uses the image now");
}

#[test]
fn req_020_an_added_map_has_one_empty_layer_and_leaves_the_rest_as_it_was() {
    let mut editor = town();
    leave_an_undo_and_a_redo(&mut editor);
    let (before, state) = (editor.project().clone(), editor.change_set());
    let change =
        editor.add_map(NewMap { width: 1024, height: 1, id: Some(id(2)), layer: Some(id(3)), ..FOREST }).expect("the widest map, with a repeated name");
    assert_one_revision(&change, &state);
    assert_eq!(change.added, Some(Added::Map { map_id: id(2), layer_id: id(3) }));
    assert_eq!(serde_json::to_value(change.added).expect("JSON"), json!({"map_id": id::<TilemapId>(2), "layer_id": id::<LayerId>(3)}));
    let ([first, map], images) = (editor.project().maps(), editor.project().images()) else { panic!("two maps") };
    assert_eq!((first, images), (&before.maps()[0], before.images()));
    let empty = json!({
        "id": map.id(), "name": "Forest", "width": 1024, "height": 1, "tile_width": 2, "tile_height": 2,
        "layers": [{"id": id::<LayerId>(3), "name": "Layer 1", "visible": true, "locked": false}],
        "cells": [{"layer_id": id::<LayerId>(3), "rows": [vec![0; 1024]]}],
    });
    assert_eq!((map.id(), serde_json::to_value(map).expect("JSON")), (id(2), empty));
}

#[test]
fn req_020_a_map_beyond_the_limits_or_with_an_id_of_the_project_is_not_added() {
    let mut editor = town();
    leave_an_undo_and_a_redo(&mut editor);
    let [own, map] = [editor.project().images()[1].id().to_string(), editor.project().maps()[0].id().to_string()].map(|id| json!(id));
    let long = "x".repeat(301);
    for (added, error, reason) in [
        (NewMap { width: 0, ..FOREST }, EditorError::InvalidDimensions, "from 1 to 1024 tiles"),
        (NewMap { height: 1025, ..FOREST }, EditorError::ResourceLimit, "from 1 to 1024 tiles"),
        (NewMap { tile_size: (0, 2), ..FOREST }, EditorError::InvalidDimensions, "from 1 to 1024 pixels"),
        (NewMap { tile_size: (2, 1025), ..FOREST }, EditorError::ResourceLimit, "from 1 to 1024 pixels"),
        (NewMap { name: "　", ..FOREST }, EditorError::InvalidLayerName, "a map name needs"),
        (NewMap { name: &long, ..FOREST }, EditorError::NameTooLong, "300"),
        (NewMap { id: serde_json::from_value(own).expect("an ID"), ..FOREST }, EditorError::InvalidReference, "an image already has the ID"),
        (NewMap { id: serde_json::from_value(map).expect("an ID"), ..FOREST }, EditorError::InvalidReference, "a map already has the ID"),
        (NewMap { layer: Some(id(1)), ..FOREST }, EditorError::InvalidReference, "a layer already has the ID"),
        (NewMap { layer: Some(editor.project().images()[0].layers()[0].id), ..FOREST }, EditorError::InvalidReference, "a layer already has the ID"),
    ] {
        let message = assert_refused(&mut editor, error, |editor| editor.add_map(added));
        assert!(message.contains(reason), "{message}");
    }
    let map_id = serde_json::from_value(json!(editor.project().maps()[0].id())).expect("an ID");
    let taken = assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.add_image(NewImage { id: Some(map_id), ..image("Moon") }));
    assert!(taken.contains("a map already has the ID"), "{taken}");
    assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.add_image(NewImage { layer: Some(id(1)), ..image("Moon") }));
    assert_eq!(editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove(Some(id(1))))), Err(EditorError::InvalidReference), "a layer of the map has it");
    for _ in 1..64 {
        editor.add_map(FOREST).expect("up to 64 maps");
    }
    assert!(assert_refused(&mut editor, EditorError::ResourceLimit, |editor| editor.add_map(FOREST)).contains("at most 64 maps"));
}

#[test]
fn req_020_a_map_is_renamed_and_deleted_alone_and_a_locked_layer_keeps_it() {
    let mut editor = town();
    editor.add_map(NewMap { name: "River", ..FOREST }).expect("a second map");
    leave_an_undo_and_a_redo(&mut editor);
    let (before, state) = (editor.project().clone(), editor.change_set());
    assert_eq!(editor.rename_map(1, "River"), Ok(state), "the same name is not an edit");
    let message = assert_refused(&mut editor, EditorError::InvalidLayerName, |editor| editor.rename_map(1, " "));
    assert_eq!(message, "a map name needs non-whitespace text");
    assert_refused(&mut editor, EditorError::NameTooLong, |editor| editor.rename_map(1, &"x".repeat(301)));
    assert_one_revision(&editor.rename_map(1, "Forest").expect("names may repeat"), &state);
    assert_eq!((editor.project().maps()[1].name(), &editor.project().maps()[0]), ("Forest", &before.maps()[0]));
    let state = editor.change_set();
    assert_one_revision(&editor.delete_map(1).expect("delete"), &state);
    assert_eq!((editor.project().maps(), editor.project().images()), (&before.maps()[..1], before.images()), "the rest stays");

    let mut locked = edited(&editor, |document| document["maps"][0]["layers"][0]["locked"] = json!(true));
    let message = assert_refused(&mut locked, EditorError::LayerLocked, |editor| editor.delete_map(0));
    assert_eq!(message, "a map cannot be deleted while a layer is locked (\"Layer 1\"); unlock it first");
    assert_eq!(locked.check_map_deletion(0).expect_err("known without trying").message, message);
    editor.check_map_deletion(0).expect("an unlocked map");
    editor.delete_map(0).expect("a project needs no map");
}

#[test]
fn req_020_a_change_that_cannot_be_saved_is_refused_and_one_that_fills_the_file_is_not() {
    let saved = |editor: &Editor| editor.project().to_json().expect("save").len();
    for edit in [(|editor| editor.set_tile_size(0, Some((2, 2)))) as fn(&mut Editor) -> Result<ChangeSet, Rejection>, |editor| editor.add_map(FOREST)] {
        let mut small = Editor::new(Project::new("Star", 2, 2, &COLORS).expect("a project"));
        let before = saved(&small);
        edit(&mut small).expect("enough room");
        let needed = saved(&small) - before;
        let message = assert_refused(&mut editor_with_json_room(needed - 1), EditorError::ResourceLimit, edit);
        assert!(message.contains("16 MiB"), "{message}");
        let mut exact = editor_with_json_room(needed);
        edit(&mut exact).expect("exactly 16 MiB is allowed");
        assert_eq!(saved(&exact), LARGEST_JSON, "the file is full");
    }
}

#[test]
fn req_024_an_image_added_from_another_project_brings_no_tile_numbers() {
    let mut editor = placed(&town(), json!([[1, 5, 9], [0, 0, 0]]));
    let own = town().project().images()[0].clone();
    editor.add_drawn_image(own).expect("a fourth image");
    assert_eq!(numbers(&editor)[3], None);
    Project::from_json(editor.project().to_json().expect("save")).expect("no number is used twice");
}

#[test]
fn req_011_an_image_saved_from_another_tab_keeps_the_saved_tiles_and_the_maps_that_use_them() {
    let here = town();
    let mut mine = Editor::new(here.project().clone());
    mine.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((3, 3), 1)])).expect("draw");
    let mut elsewhere = Editor::new(here.project().clone());
    elsewhere.set_tile_size(1, Some((1, 1))).expect("another size");
    elsewhere.set_tile_size(1, Some((2, 1))).expect("other numbers");
    elsewhere.add_map(NewMap { name: "River", tile_size: (2, 1), ..FOREST }).expect("a map of that size");
    let saved = edited(&elsewhere, |document| document["maps"][1]["cells"][0]["rows"][0][0] = json!(13)).project().clone();
    let mut merged = saved.clone();
    merged.take_contents(mine.project(), 1).expect("the image is still there");
    assert_eq!((merged.images()[1].tiles(), merged.maps()), (tiles(13, 2, 1), saved.maps()));
    assert_eq!(merged.images()[1].pixels(CelPosition::FIRST), mine.project().images()[1].pixels(CelPosition::FIRST), "the drawing of this tab");
    Project::from_json(merged.to_json().expect("save")).expect("every cell still has its tile");
}

type Placed = HashMap<(String, usize), (ImageId, u32)>;

fn placed_tiles(project: &Project) -> Placed {
    let source = |tile: u32| {
        let first = |image: &Image| image.tiles().map(|tiles| tiles.first).filter(|&first| first <= tile);
        let (first, image) = project.images().iter().filter_map(|image| Some((first(image)?, image.id()))).max_by_key(|&(first, _)| first).expect("a tile");
        (image, tile - first)
    };
    let layers = project.maps().iter().flat_map(|map| map.layers().iter().enumerate().map(move |(index, layer)| (map, index, layer.id)));
    layers
        .flat_map(|(map, index, layer)| {
            let cells = map.cells(index).expect("cells").iter().enumerate().filter(|(_, tile)| **tile != 0);
            cells.map(move |(at, &tile)| ((format!("{layer:?}"), at), source(tile)))
        })
        .collect()
}

#[test]
fn req_019_after_any_mix_of_edits_every_cell_has_the_tile_put_there_and_a_refused_edit_changes_nothing() {
    let mut seed = 0x2545_f491_u32;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let mut outcomes = [[0, 0]; 14];
    let mut editor = town();
    let mut pictures: HashMap<String, Placed> = HashMap::new();
    for _ in 0..1500 {
        let before = (editor.project().clone(), editor.change_set());
        let [images, maps] = [before.0.images().len(), before.0.maps().len()];
        let image_index = random(images);
        let map_index = random(maps.max(1));
        let size = [None, Some((1, 1)), Some((2, 2)), Some((4, 2)), Some((2, 0))][random(5)];
        let mut expected = placed_tiles(&before.0);
        let kind = random(outcomes.len());
        let result = match kind {
            0 => editor.set_tile_size(image_index, size),
            1 if images < 6 => editor.add_image(image("Meadow")),
            2 => editor.delete_image(image_index),
            3 if maps < 4 => editor.add_map(NewMap { tile_size: size.unwrap_or((2, 2)), ..FOREST }),
            4 if maps > 0 => editor.delete_map(map_index),
            5 if maps > 0 => editor.rename_map(map_index, ["Forest", " ", "River"][random(3)]),
            6 => editor.apply(image_index, Edit::Draw(CelPosition::FIRST, &[Command::point((random(4) as u32, 0), 1)])).map_err(Into::into),
            7 => editor.apply(image_index, Edit::Layer(0, [LayerEdit::AddAbove(None), LayerEdit::Delete][random(2)])).map_err(Into::into),
            8 if maps > 0 => {
                let edit = [LayerEdit::AddAbove(None), LayerEdit::Delete, LayerEdit::Reorder(1), LayerEdit::Rename("Roofs")][random(4)];
                editor.apply_to_map(map_index, MapEdit::Layer(0, edit)).map_err(Into::into)
            }
            9 => editor.step(Direction::Undo).map(|(change, ..)| change).map_err(Into::into),
            10 => editor.step(Direction::Redo).map(|(change, ..)| change).map_err(Into::into),
            11 => {
                let mut elsewhere = Editor::new(before.0.clone());
                let _ = elsewhere.set_tile_size(image_index, size);
                let mut saved = elsewhere.project().clone();
                saved.take_contents(editor.project(), image_index).expect("the same project");
                editor = Editor::new(saved);
                Ok(editor.change_set())
            }
            12 | 13 if maps > 0 => {
                let map = &before.0.maps()[map_index];
                let chosen = before.0.images()[image_index].tiles().map(|tiles| (before.0.images()[image_index].id(), tiles.first));
                let tile = chosen.filter(|_| random(4) > 0).map_or(random(40) as u32, |(_, first)| first);
                let at = random(6);
                let point = (at as u32 % 3, at as u32 / 3);
                let result = if kind == 12 {
                    editor.apply_to_map(map_index, MapEdit::Draw(0, &[Command::point(point, tile)])).map_err(Into::into)
                } else {
                    let begun = editor.begin_on_map(map_index, 0, Tool::Pencil, point, Block::new(1, vec![tile]).expect("one tile"));
                    begun
                        .and_then(|()| {
                            if random(2) == 0 {
                                return editor.commit();
                            }
                            editor.step(Direction::Undo)?;
                            assert_eq!((editor.project(), editor.change_set()), (&before.0, before.1), "a cancelled stroke");
                            Err(EditorError::HistoryEmpty)
                        })
                        .map_err(Into::into)
                };
                if result.is_ok() {
                    expected = placed_tiles(editor.project());
                    let put = (format!("{:?}", map.layers()[0].id), at);
                    let mut others = placed_tiles(&before.0);
                    let source = chosen.filter(|&(_, first)| first == tile).map(|(image, _)| (image, 0));
                    assert!(source.is_none() || expected.get(&put) == source.as_ref(), "the chosen tile is there");
                    let new = expected.get(&put).copied();
                    others.remove(&put);
                    others.extend(new.map(|new| (put, new)));
                    assert_eq!(others, expected, "no other cell changes");
                }
                result
            }
            _ => continue,
        };
        outcomes[kind][usize::from(result.is_err())] += 1;
        let saved = editor.project().to_json().expect("save");
        let now = placed_tiles(editor.project());
        if let Err(rejection) = result {
            assert_eq!((editor.project().clone(), editor.change_set()), before, "{kind}: {}", rejection.message);
        } else if [0, 1, 2, 3, 5, 6, 7, 11, 12, 13].contains(&kind) {
            assert_eq!(now, expected, "{kind}: every cell still shows what was put there");
        } else if [9, 10].contains(&kind) {
            assert_eq!(Some(&now), pictures.get(&saved), "a step returns to a state that was there");
        }
        let opened = Project::from_json(&saved).unwrap_or_else(|error| panic!("{kind}: {error}"));
        assert_eq!(&opened, editor.project(), "what is saved can be opened");
        pictures.insert(saved, now);
    }
    assert!(outcomes.iter().all(|[done, _]| *done > 0), "every kind of edit was done: {outcomes:?}");
    assert!([0, 2, 12, 13].iter().all(|&kind| outcomes[kind][1] > 0), "edits were refused: {outcomes:?}");
}

#[test]
fn req_033_an_id_leads_to_the_image_or_the_map_that_has_it() {
    let editor = town();
    let project = editor.project();
    assert_eq!(project.target(&project.images()[1].id().to_string()), Ok(Target::Image(1)));
    assert_eq!(project.target(&project.maps()[0].id().to_string()), Ok(Target::Map(0)));
    for unknown in ["00000000-0000-4000-8000-000000000999", "not an ID"] {
        let rejection = project.target(unknown).expect_err("neither has it");
        assert_eq!(rejection.error, EditorError::InvalidReference);
        assert!(rejection.message.contains(unknown), "{}", rejection.message);
    }
}
