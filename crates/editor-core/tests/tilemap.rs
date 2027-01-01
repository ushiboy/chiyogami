#![cfg(test)]

#[path = "common/project.rs"]
mod project;
#[path = "common/random.rs"]
mod random;
#[path = "common/room.rs"]
mod room;

use std::collections::HashMap;

use editor_core::{
    Added, Block, CelPosition, ChangeSet, Command, Direction, Edit, Editor, EditorError, Image, ImageId, LayerEdit, LayerId, MapEdit, NewImage, NewMap,
    Project, Rect, Region, Rejection, Target, Tilemap, TilemapId, Tileset, Tool, Transform,
};
use random::random;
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
    let mut editor = Editor::new(project::project_with_image("Town", 4, 4, &COLORS));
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

fn rows_of(editor: &Editor) -> Vec<u32> {
    editor.project().maps()[0].cells(0).expect("cells").to_vec()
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
    let mut editor = Editor::new(project::project_with_image("Town", 5, 4, &COLORS));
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
fn req_019_the_only_image_is_refused_for_a_locked_layer_or_map_use_and_deletes_once_free() {
    let mut editor = placed(&town(), json!([[5, 0, 0], [0, 0, 0]]));
    editor.delete_image(2).expect("Water is not on the map");
    editor.delete_image(0).expect("the first image is not on the map");
    let lock = |editor: &mut Editor, locked| editor.apply(0, Edit::Layer(0, LayerEdit::Locked(locked))).expect("lock or unlock");
    lock(&mut editor, true);
    assert_refused(&mut editor, EditorError::LayerLocked, |editor| editor.delete_image(0));
    lock(&mut editor, false);
    let message = assert_refused(&mut editor, EditorError::InvalidReference, |editor| editor.delete_image(0));
    assert_eq!(message, "Meadow is used on map Forest: 1 cell of layer Layer 1 (first at 0, 0). Erase them or delete the map first");
    assert_eq!(editor.check_image_deletion(0).expect_err("in use").message, message, "the page asks before the deletion");
    editor.delete_map(0).expect("the map goes");
    lock(&mut editor, true);
    assert_refused(&mut editor, EditorError::LayerLocked, |editor| editor.delete_image(0));
    lock(&mut editor, false);
    editor.delete_image(0).expect("the last unlocked unused image can be deleted");
    assert!(editor.project().images().is_empty());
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
fn req_020_a_side_of_a_map_is_at_most_4096_pixels_and_1024_tiles_and_the_refusal_tells_its_size_and_the_tiles_that_fit() {
    let mut editor = town();
    leave_an_undo_and_a_redo(&mut editor);
    for (width, height, tile_size, asked, fitting) in [
        (1025, 1, (16, 16), "16400 × 16", "256 × 256"),
        (257, 256, (16, 16), "4112 × 4096", "256 × 256"),
        (1, 513, (3, 8), "3 × 4104", "1024 × 512"),
        (1, 1025, (1, 1), "1 × 1025", "1024 × 1024"),
        (u32::MAX, u32::MAX, (1024, 1024), "4398046510080 × 4398046510080", "4 × 4"),
    ] {
        let added = NewMap { width, height, tile_size, ..FOREST };
        let (tile_width, tile_height) = tile_size;
        let expected = format!(
            "the map would be {asked} pixels; a side is at most 1024 tiles and 4096 pixels, so at most {fitting} tiles of {tile_width} × {tile_height} pixels fit"
        );
        assert_eq!(assert_refused(&mut editor, EditorError::ResourceLimit, |editor| editor.add_map(added)), expected);
    }
    for (width, height, tile_size) in [(256, 256, (16, 16)), (512, 1, (8, 8)), (1, 4, (1024, 1024))] {
        editor.add_map(NewMap { width, height, tile_size, ..FOREST }).expect("exactly 4096 pixels");
    }
}

#[test]
fn req_020_a_map_beyond_the_limits_or_with_an_id_of_the_project_is_not_added() {
    let mut editor = town();
    leave_an_undo_and_a_redo(&mut editor);
    let [own, map] = [editor.project().images()[1].id().to_string(), editor.project().maps()[0].id().to_string()].map(|id| json!(id));
    let long = "x".repeat(301);
    for (added, error, reason) in [
        (NewMap { width: 0, ..FOREST }, EditorError::InvalidDimensions, "from 1 to 1024 tiles"),
        (NewMap { width: 0, height: 1025, ..FOREST }, EditorError::ResourceLimit, "from 1 to 1024 tiles"),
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
    assert_eq!(
        editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: Some(id(1)), name: None })),
        Err(EditorError::InvalidReference),
        "a layer of the map has it"
    );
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

    editor.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a second layer");
    for layer in 0..2 {
        let mut locked = edited(&editor, |document| document["maps"][0]["layers"][layer]["locked"] = json!(true));
        let message = assert_refused(&mut locked, EditorError::LayerLocked, |editor| editor.delete_map(0));
        assert_eq!(message, format!("a map cannot be deleted while a layer is locked (\"Layer {}\"); unlock it first", layer + 1));
        assert_eq!(locked.check_map_deletion(0).expect_err("known without trying").message, message);
    }
    editor.check_map_deletion(0).expect("an unlocked map");
    editor.delete_map(0).expect("a project needs no map");
}

#[test]
fn req_020_a_change_that_cannot_be_saved_is_refused_and_one_that_fills_the_file_is_not() {
    let saved = |editor: &Editor| editor.project().to_json().expect("save").len();
    for edit in [(|editor| editor.set_tile_size(0, Some((2, 2)))) as fn(&mut Editor) -> Result<ChangeSet, Rejection>, |editor| editor.add_map(FOREST)] {
        let mut small = Editor::new(project::project_with_image("Star", 2, 2, &COLORS));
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
    merged.take_contents(mine.project(), Target::Image(1)).expect("the image is still there");
    assert_eq!((merged.images()[1].tiles(), merged.maps()), (tiles(13, 2, 1), saved.maps()));
    assert_eq!(merged.images()[1].pixels(CelPosition::FIRST), mine.project().images()[1].pixels(CelPosition::FIRST), "the drawing of this tab");
    Project::from_json(merged.to_json().expect("save")).expect("every cell still has its tile");
}

#[test]
fn req_011_a_map_edited_here_goes_into_the_saved_project_without_taking_back_what_others_saved() {
    let here = placed(&town(), json!([[1, 5, 0], [0, 0, 0]]));
    let mut elsewhere = Editor::new(here.project().clone());
    elsewhere.rename_map(0, "Wood").expect("rename the map that is edited here");
    elsewhere.add_map(NewMap { name: "River", ..FOREST }).expect("another map");
    elsewhere.apply(0, Edit::Draw(CelPosition::FIRST, &[Command::point((3, 3), 1)])).expect("draw");
    elsewhere.set_tile_size(2, Some((1, 1))).expect("a size of tiles that this map does not use");
    let mut mine = Editor::new(here.project().clone());
    mine.apply_to_map(0, MapEdit::Draw(0, &[Command::point((2, 1), 6)])).expect("place a tile");
    mine.apply_to_map(0, MapEdit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("a layer");

    let mut saved = elsewhere.project().clone();
    saved.take_contents(mine.project(), Target::Map(0)).expect("the map and its tiles are still there");
    mine.rename_map(0, "Wood").expect("compare the contents");
    assert_eq!(saved.maps(), [mine.project().maps()[0].clone(), elsewhere.project().maps()[1].clone()]);
    assert_eq!(saved.images(), elsewhere.project().images(), "what the others saved");
    Project::from_json(saved.to_json().expect("save")).expect("every cell still has its tile");
}

#[test]
fn req_011_a_map_does_not_go_where_its_tiles_were_changed_or_where_it_is_gone() {
    let here = town();
    let mine = placed(&here, json!([[5, 0, 0], [0, 0, 0]]));
    let refused = |elsewhere: &dyn Fn(&mut Editor), reason: &str| {
        let mut other = Editor::new(here.project().clone());
        elsewhere(&mut other);
        let mut saved = other.project().clone();
        let rejection = saved.take_contents(mine.project(), Target::Map(0)).expect_err(reason);
        assert_eq!((rejection.error, rejection.message.as_str()), (EditorError::InvalidReference, reason));
        assert_eq!(&saved, other.project(), "nothing changes");
    };
    let changed = "This map uses tiles that were changed or deleted in another tab";
    refused(
        &|other| {
            other.delete_image(1).expect("an unused image");
            other.add_image(image("House")).expect("an image in its place");
            other.set_tile_size(2, Some((2, 2))).expect("the same numbers");
            assert_eq!(numbers(other)[2], tiles(5, 2, 2), "the numbers alone do not tell the difference");
        },
        changed,
    );
    refused(&|other| assert!(other.set_tile_size(1, Some((1, 1))).expect("another size").revision > 0), changed);
    refused(&|other| assert!(other.set_tile_size(1, None).expect("no tiles").revision > 0), changed);
    refused(&|other| assert!(other.delete_map(0).expect("delete it").revision > 0), "the saved project no longer has this map");
}

#[test]
fn req_011_a_map_goes_on_in_the_project_of_other_tabs_with_its_history_and_the_stroke_in_progress() {
    let mut editor = town();
    for x in 0..2 {
        editor.apply_to_map(0, MapEdit::Draw(0, &[Command::point((x, 0), 5)])).expect("place a tile");
    }
    editor.step(Direction::Undo).expect("leave a redo");
    editor.begin_on_map(0, 0, Tool::Pencil, (2, 1), Block::new(1, vec![6]).expect("one tile")).expect("a stroke");
    let mut elsewhere = Editor::new(editor.project().clone());
    elsewhere.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("draw on a tile of the map");
    elsewhere.add_image(image("House")).expect("an image");
    elsewhere.set_tile_size(3, Some((2, 2))).expect("more tiles");
    elsewhere.add_map(NewMap { name: "River", ..FOREST }).expect("a map after it");
    let before = editor.change_set();
    editor.renew(elsewhere.project().clone());
    assert_eq!(editor.change_set(), ChangeSet { revision: before.revision + 1, ..before }, "one revision, with an undo and a redo");
    assert_eq!(editor.project(), elsewhere.project());
    assert_eq!(rows_of(&editor), [5, 0, 0, 0, 0, 0]);
    editor.commit().expect("the stroke goes on");
    assert_eq!(rows_of(&editor), [5, 0, 0, 0, 0, 6]);
    for expected in [[5, 0, 0, 0, 0, 0], [0; 6]] {
        editor.step(Direction::Undo).expect("undo");
        assert_eq!(rows_of(&editor), expected);
    }
    editor.step(Direction::Redo).expect("redo");
    assert_eq!(editor.project(), elsewhere.project(), "what the others saved stays");
}

#[test]
fn req_019_no_undo_and_no_stroke_brings_back_a_tile_or_a_map_that_other_tabs_changed() {
    let two_maps = || {
        let mut editor = town();
        editor.add_map(NewMap { name: "River", ..FOREST }).expect("a second map");
        for value in [5, 0] {
            editor.apply_to_map(1, MapEdit::Draw(0, &[Command::point((0, 0), value)])).expect("place and erase a tile");
        }
        editor.begin_on_map(1, 0, Tool::Pencil, (1, 0), Block::new(1, vec![6]).expect("one tile")).expect("a stroke");
        editor
    };
    let elsewhere: [&dyn Fn(&mut Editor); 3] =
        [&|other| assert!(other.set_tile_size(1, Some((1, 1))).is_ok()), &|other| assert!(other.delete_image(1).is_ok()), &|other| {
            assert!(other.delete_map(0).is_ok())
        }];
    for edit in elsewhere {
        let mut editor = two_maps();
        let mut other = Editor::new(editor.project().clone());
        edit(&mut other);
        editor.renew(other.project().clone());
        editor.commit().expect("no stroke is left");
        assert_eq!((editor.change_set().can_undo, editor.change_set().can_redo), (false, false));
        assert_eq!(editor.project(), other.project());
    }
}

const TWO_CELLS: Rect = Rect { x: 0, y: 0, width: 2, height: 1 };

fn float_two_cells(editor: &mut Editor) {
    let block = editor.project().copy_tiles(0, 0, TWO_CELLS).expect("copy");
    editor.preview_on_map(0, 0, Region::Move(TWO_CELLS, (0, 0), &block)).expect("float");
}

#[test]
fn req_004_and_020_tiles_float_over_a_map_until_they_are_placed_as_one_change() {
    let mut editor = placed(&town(), json!([[5, 0, 1], [2, 3, 4]]));
    let map = Target::Map(0).id(editor.project());
    let before = editor.project().clone();
    float_two_cells(&mut editor);
    editor.move_to((-1, 1)).expect("beyond the map");
    assert_eq!(editor.floating(), Some(((-1, 1), (2, 1))), "its size stays whole");
    editor.move_to((1, 1)).expect("back");
    assert_eq!(editor.transform(Transform::FlipX), Err(EditorError::InvalidReference), "tiles have no turned form");
    assert_eq!(editor.take_dirty(), Some((map, Rect { x: 0, y: 0, width: 2, height: 2 })), "the source and where it is now");
    assert_eq!((editor.project(), editor.revision()), (&before, 0), "only shown");
    assert_eq!(editor.apply_to_map(0, MapEdit::Draw(0, &[])), Err(EditorError::PreviewActive), "one at a time");
    assert_eq!(editor.commit().expect("place").revision, 1, "one change");
    assert_eq!(rows_of(&editor), [0, 0, 1, 2, 5, 4], "the empty cell keeps the tile under it");
    assert_eq!(editor.floating(), None);
    editor.step(Direction::Undo).expect("undo");
    assert_eq!(editor.project(), &before, "both parts at once");

    for cancel in [|editor: &mut Editor| editor.cancel(), |editor: &mut Editor| assert!(editor.step(Direction::Undo).is_ok())] {
        float_two_cells(&mut editor);
        editor.move_to((1, 1)).expect("move");
        cancel(&mut editor);
        assert_eq!((editor.floating(), editor.project()), (None, &before));
    }
}

#[test]
fn req_004_and_020_copied_tiles_are_placed_on_another_layer_which_must_be_shown_and_unlocked() {
    let mut editor = placed(&town(), json!([[5, 0, 1], [0, 0, 0]]));
    let block = editor.project().copy_tiles(0, 0, TWO_CELLS).expect("copy");
    editor.edit_layer(Target::Map(0), 0, LayerEdit::AddAbove { id: None, name: None }).expect("a layer above");
    for (edit, error) in [(LayerEdit::Locked(true), EditorError::LayerLocked), (LayerEdit::Visible(false), EditorError::LayerHidden)] {
        editor.edit_layer(Target::Map(0), 1, edit).expect("protect");
        assert_eq!(editor.preview_on_map(0, 1, Region::Paste((1, 1), &block)), Err(error));
        editor.step(Direction::Undo).expect("unprotect");
    }
    editor.preview_on_map(0, 1, Region::Paste((1, 1), &block)).expect("float");
    editor.commit().expect("place");
    assert_eq!(rows_of(&editor), [5, 0, 1, 0, 0, 0], "the layer copied from stays");
    assert_eq!(editor.project().maps()[0].cells(1), Some([0, 0, 0, 0, 5, 0].as_slice()));
    assert_eq!(editor.project().copy_tiles(0, 2, TWO_CELLS), Err(EditorError::InvalidReference), "no such layer");
}

#[test]
fn req_004_and_020_tiles_that_would_make_the_file_too_large_no_longer_float_and_are_painted_over() {
    let with_a_map = |room| {
        let mut editor = editor_with_json_room(room);
        editor.set_tile_size(0, Some((100, 100))).expect("ninety tiles");
        editor.add_map(NewMap { tile_size: (100, 100), ..FOREST }).expect("a map");
        editor.apply_to_map(0, MapEdit::Draw(0, &[Command::point((0, 0), 12)])).expect("a tile of two digits");
        let left = LARGEST_JSON - editor.project().to_json().expect("measure").len();
        (editor, left)
    };
    let (_, left) = with_a_map(1000);
    let (mut editor, left) = with_a_map(1000 - left);
    assert_eq!(left, 0, "the file is full");
    let before = editor.project().clone();
    let block = editor.project().copy_tiles(0, 0, TWO_CELLS).expect("copy");
    editor.preview_on_map(0, 0, Region::Paste((1, 1), &block)).expect("float");
    editor.take_dirty();
    assert_eq!(editor.commit(), Err(EditorError::ResourceLimit));
    assert_eq!((editor.floating(), editor.project()), (None, &before));
    assert_eq!(editor.take_dirty().map(|(_, area)| area), Some(Rect { x: 1, y: 1, width: 1, height: 1 }));
}

#[test]
fn req_011_tiles_go_on_floating_in_the_project_of_other_tabs_unless_the_history_is_forgotten() {
    for is_kept in [true, false] {
        let mut editor = placed(&town(), json!([[1, 0, 0], [0, 0, 0]]));
        float_two_cells(&mut editor);
        let mut other = Editor::new(editor.project().clone());
        if is_kept {
            other.apply(1, Edit::Draw(CelPosition::FIRST, &[Command::point((0, 0), 1)])).expect("draw");
        } else {
            other.delete_image(1).expect("an unused image");
        }
        assert_eq!(editor.renew(other.project().clone()), is_kept, "tells whether it was kept");
        assert_eq!(editor.floating().is_some(), is_kept);
    }
}

#[test]
fn req_020_a_tile_is_picked_from_the_top_visible_layer_and_placed_from_an_area_of_its_image() {
    let mut editor = placed(&town(), json!([[1, 6, 0], [0, 0, 0]]));
    editor.edit_layer(Target::Map(0), 0, LayerEdit::AddAbove { id: None, name: None }).expect("a layer above");
    editor.apply_to_map(0, MapEdit::Draw(1, &[Command::point((0, 0), 11)])).expect("cover a tile");
    let pick = |editor: &Editor, at| editor.project().pick_tile(0, at);
    assert_eq!(pick(&editor, (0, 0)), Ok(Some((2, 0, 1))), "the third tile of the third image");
    assert_eq!(pick(&editor, (1, 0)), Ok(Some((1, 1, 0))), "seen through an empty cell");
    assert_eq!(pick(&editor, (2, 0)), Ok(None));
    assert_eq!(pick(&editor, (3, 0)), Err(EditorError::OutsideImage));
    editor.edit_layer(Target::Map(0), 1, LayerEdit::Visible(false)).expect("hide it");
    assert_eq!(pick(&editor, (0, 0)), Ok(Some((0, 0, 0))));

    let area = |x, y, width, height| editor.project().tiles_in(1, Rect { x, y, width, height });
    assert_eq!(area(0, 0, 2, 2), Block::new(2, vec![5, 6, 7, 8]));
    assert_eq!(area(1, 0, 1, 2), Block::new(1, vec![6, 8]));
    assert_eq!(area(1, 0, 2, 1), Err(EditorError::OutsideImage));
    let mut plain = Editor::new(editor.project().clone());
    plain.add_image(image("Plain")).expect("an image without tiles");
    assert_eq!(plain.project().tiles_in(3, Rect { x: 0, y: 0, width: 1, height: 1 }), Err(EditorError::InvalidReference));
}

type Placed = HashMap<(String, usize), (ImageId, u32)>;

fn placed_tiles(project: &Project) -> Placed {
    project.maps().iter().flat_map(|map| placed_on(project, map)).collect()
}

fn placed_on(project: &Project, map: &Tilemap) -> Placed {
    let source = |tile: u32| {
        let first = |image: &Image| image.tiles().map(|tiles| tiles.first).filter(|&first| first <= tile);
        let (first, image) = project.images().iter().filter_map(|image| Some((first(image)?, image.id()))).max_by_key(|&(first, _)| first).expect("a tile");
        (image, tile - first)
    };
    map.layers()
        .iter()
        .enumerate()
        .flat_map(|(index, layer)| {
            let cells = map.cells(index).expect("cells").iter().enumerate().filter(|(_, tile)| **tile != 0);
            cells.map(move |(at, &tile)| ((format!("{:?}", layer.id), at), source(tile)))
        })
        .collect()
}

#[test]
fn req_019_after_any_mix_of_edits_every_cell_has_the_tile_put_there_and_a_refused_edit_changes_nothing() {
    let mut random = random(0x2545_f491);
    let mut outcomes = [[0, 0]; 15];
    let mut editor = town();
    let mut pictures: HashMap<String, Placed> = HashMap::new();
    let mut is_renewed = false;
    let mut steps_after_renewal = 0;
    for step in 0..2000 {
        let is_on_a_map = step % 40 >= 20;
        let before = (editor.project().clone(), editor.change_set());
        let [images, maps] = [before.0.images().len(), before.0.maps().len()];
        let map_index = if is_on_a_map { 0 } else { random(maps.max(1)) };
        let fits = |image: &Image| before.0.maps().first().is_some_and(|map| image.tiles().is_some_and(|tiles| (tiles.width, tiles.height) == map.tile_size()));
        let fitting = before.0.images().iter().position(fits).filter(|_| is_on_a_map);
        let image_index = fitting.unwrap_or_else(|| random(images.max(1)));
        let size = [None, Some((1, 1)), Some((2, 2)), Some((4, 2)), Some((2, 0))][random(5)];
        let mut expected = placed_tiles(&before.0);
        let kind = if is_on_a_map { [8, 9, 9, 10, 12, 12, 13, 13, 14][random(9)] } else { random(outcomes.len()) };
        let result = match kind {
            0 if images > 0 => editor.set_tile_size(image_index, size),
            1 if images < 6 => editor.add_image(image("Meadow")),
            2 if images > 0 => editor.delete_image(image_index),
            3 if maps < 4 => editor.add_map(NewMap { tile_size: size.unwrap_or((2, 2)), ..FOREST }),
            4 if maps > 0 => editor.delete_map(map_index),
            5 if maps > 0 => editor.rename_map(map_index, ["Forest", " ", "River"][random(3)]),
            6 if images > 0 => editor.apply(image_index, Edit::Draw(CelPosition::FIRST, &[Command::point((random(4) as u32, 0), 1)])).map_err(Into::into),
            7 if images > 0 => {
                editor.apply(image_index, Edit::Layer(0, [LayerEdit::AddAbove { id: None, name: None }, LayerEdit::Delete][random(2)])).map_err(Into::into)
            }
            8 if maps > 0 => {
                let edit = [LayerEdit::AddAbove { id: None, name: None }, LayerEdit::Delete, LayerEdit::Reorder(1), LayerEdit::Rename("Roofs")][random(4)];
                editor.apply_to_map(map_index, MapEdit::Layer(0, edit)).map_err(Into::into)
            }
            9 => editor.step(Direction::Undo).map(|(change, ..)| change).map_err(Into::into),
            10 => editor.step(Direction::Redo).map(|(change, ..)| change).map_err(Into::into),
            11 | 14 if images > 0 => {
                let mut elsewhere = Editor::new(before.0.clone());
                if random(2) == 0 {
                    for map in 0..maps {
                        let erase: Vec<_> = (0..6).map(|at| Command::point((at % 3, at / 3), 0)).collect();
                        for layer in 0..before.0.maps()[map].layers().len() {
                            elsewhere.apply_to_map(map, MapEdit::Draw(layer, &erase)).expect("erase the map");
                        }
                    }
                }
                let _ = match random(4) {
                    0 if before.0.images()[image_index].tiles().is_some() => elsewhere.delete_image(image_index),
                    1 if maps > 0 => elsewhere.delete_map(map_index),
                    2 if images < 6 => elsewhere.add_image(image("House")),
                    _ => elsewhere.set_tile_size(random(images), size),
                };
                let own: Vec<_> = if kind == 14 {
                    let is_left = |&map: &usize| elsewhere.project().maps().iter().any(|other| other.id() == before.0.maps()[map].id());
                    (0..maps).filter(is_left).map(Target::Map).collect()
                } else {
                    vec![if maps > 0 && random(2) == 0 { Target::Map(map_index) } else { Target::Image(image_index) }]
                };
                expected = placed_tiles(elsewhere.project());
                for target in &own {
                    let Target::Map(map) = *target else { continue };
                    let layers: Vec<_> = before.0.maps()[map].layers().iter().map(|layer| format!("{:?}", layer.id)).collect();
                    expected.retain(|(layer, _), _| !layers.contains(layer));
                    expected.extend(placed_on(&before.0, &before.0.maps()[map]));
                }
                let mut saved = elsewhere.project().clone();
                own.into_iter().try_for_each(|target| saved.take_contents(editor.project(), target)).map(|()| {
                    if kind == 14 {
                        let chosen = &before.0.images()[image_index];
                        if let (Some(tiles), true) = (chosen.tiles(), maps > 0) {
                            let block = Block::new(1, vec![tiles.first]).expect("one tile");
                            let _ = editor.begin_on_map(map_index, 0, Tool::Pencil, (0, 0), block);
                        }
                        editor.renew(saved);
                        editor.commit().expect("room for a tile");
                        let put = (before.0.maps().get(map_index).map_or(String::new(), |map| format!("{:?}", map.layers()[0].id)), 0);
                        if placed_tiles(editor.project()).get(&put) == Some(&(chosen.id(), 0)) {
                            expected.insert(put, (chosen.id(), 0));
                        }
                    } else {
                        editor = Editor::new(saved);
                    }
                    editor.change_set()
                })
            }
            12 | 13 if maps > 0 && images > 0 => {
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
        } else if [0, 1, 2, 3, 5, 6, 7, 11, 12, 13, 14].contains(&kind) {
            assert_eq!(now, expected, "{kind}: every cell still shows what was put there");
        } else if [9, 10].contains(&kind) {
            for map in editor.project().maps() {
                assert_eq!(Some(&placed_on(editor.project(), map)), pictures.get(&format!("{map:?}")), "a step returns to a state that was there");
            }
            steps_after_renewal += usize::from(is_renewed);
        }
        let opened = Project::from_json(&saved).unwrap_or_else(|error| panic!("{kind}: {error}"));
        assert_eq!(&opened, editor.project(), "what is saved can be opened");
        pictures.extend(editor.project().maps().iter().map(|map| (format!("{map:?}"), placed_on(editor.project(), map))));
        is_renewed = kind == 14 || is_renewed && [9, 10].contains(&kind);
    }
    assert!(outcomes.iter().all(|[done, _]| *done > 0), "every kind of edit was done: {outcomes:?}");
    assert!([0, 2, 11, 12, 13, 14].iter().all(|&kind| outcomes[kind][1] > 0), "edits were refused: {outcomes:?}");
    assert!(steps_after_renewal >= 10, "steps went over the changes of other tabs: {steps_after_renewal}");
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
