#![cfg(test)]

#[path = "common/room.rs"]
mod room;

use editor_core::{
    Added, CelPosition, ChangeSet, Command, Direction, Edit, Editor, EditorError, FrameEdit, Image, LayerEdit, LayerId, NewImage, NewMap, Project, Rejection,
    TilemapId, Tileset, Tool,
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
    for size in [(0, 2), (2, 0), (5, 1), (1, 5), (u32::MAX, u32::MAX)] {
        let message = assert_refused(&mut editor, EditorError::InvalidDimensions, |editor| editor.set_tile_size(1, Some(size)));
        assert!(message.contains("at most 4 × 4"), "{message}");
    }
    editor.begin(0, CelPosition::FIRST, Tool::Pencil, (0, 0), 1).expect("a stroke");
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.set_tile_size(1, None));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.add_map(FOREST));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.rename_map(0, "Wood"));
    assert_refused(&mut editor, EditorError::PreviewActive, |editor| editor.delete_map(0));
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

#[test]
fn req_019_after_any_mix_of_edits_every_cell_has_its_tile_and_a_refused_edit_changes_nothing() {
    let mut seed = 0x2545_f491_u32;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    let mut outcomes = [[0, 0]; 12];
    let mut editor = town();
    for _ in 0..600 {
        if random(10) == 0 {
            editor = with_random_cells(&editor, &mut random);
        }
        let before = (editor.project().clone(), editor.change_set());
        let [images, maps] = [before.0.images().len(), before.0.maps().len()];
        let image_index = random(images);
        let size = [None, Some((1, 1)), Some((2, 2)), Some((4, 2)), Some((2, 0))][random(5)];
        let kind = random(outcomes.len());
        let result = match kind {
            0 => editor.set_tile_size(image_index, size),
            1 => editor.add_image(image("Meadow")),
            2 => editor.delete_image(image_index),
            3 => editor.add_map(NewMap { tile_size: size.unwrap_or((2, 2)), ..FOREST }),
            4 if maps > 0 => editor.delete_map(random(maps)),
            5 if maps > 0 => editor.rename_map(random(maps), ["Forest", " ", "River"][random(3)]),
            6 => editor.apply(image_index, Edit::Draw(CelPosition::FIRST, &[Command::point((random(4) as u32, 0), 1)])).map_err(Into::into),
            7 => editor.apply(image_index, Edit::Layer(0, [LayerEdit::AddAbove(None), LayerEdit::Delete][random(2)])).map_err(Into::into),
            8 => editor.apply(image_index, Edit::Frame(0, FrameEdit::AddAfter { id: None, duplicate: true })).map_err(Into::into),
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
            _ => continue,
        };
        outcomes[kind][usize::from(result.is_err())] += 1;
        if let Err(rejection) = result {
            assert_eq!((editor.project().clone(), editor.change_set()), before, "{kind}: {}", rejection.message);
        }
        let opened = Project::from_json(editor.project().to_json().expect("save")).unwrap_or_else(|error| panic!("{kind}: {error}"));
        assert_eq!(&opened, editor.project(), "what is saved can be opened");
    }
    assert!(outcomes.iter().all(|[done, _]| *done > 0), "every kind of edit was done: {outcomes:?}");
    assert!([0, 2].iter().all(|&kind| outcomes[kind][1] > 0), "tiles in use were refused: {outcomes:?}");
}

fn with_random_cells(editor: &Editor, random: &mut impl FnMut(usize) -> usize) -> Editor {
    edited(editor, |document| {
        let size = |owner: &Value, width: &str, height: &str| [owner[width].clone(), owner[height].clone()];
        let sets = document["images"].clone();
        for map in document["maps"].as_array_mut().expect("maps") {
            let wanted = size(map, "tile_width", "tile_height");
            let first = |image: &Value| image["tiles"]["first"].as_u64();
            let mut choices: Vec<_> =
                sets.as_array().expect("images").iter().filter(|image| size(&image["tiles"], "width", "height") == wanted).filter_map(first).collect();
            choices.push(0);
            map["cells"][0]["rows"] = (0..2).map(|_| (0..3).map(|_| choices[random(choices.len())]).collect::<Vec<_>>()).collect();
        }
    })
}
