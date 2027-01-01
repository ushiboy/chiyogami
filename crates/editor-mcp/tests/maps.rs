#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;

use calls::{bottom, call, create_with_image, edit, failure, first_image, folder_and_client, project, refused_for, success, text};
use editor_files::{Existing, Place, read_project, write_map};
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path};

const TOWN: &str = "town.chiyogami.json";
const LONG_MAP_IN_THE_PAGE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAlgAAAABCAYAAAACeNDKAAAALElEQVR4nO3FIQEAMAhEUcQaXZbZSeQsKS8ThMB+9U7+6nw3bIckRERERFw6QV2ElTv2tDYAAAAASUVORK5CYII=";

#[tokio::test]
async fn req_020_an_added_image_is_cut_into_tiles_placed_on_a_map_previewed_undone_saved_and_opened_again() {
    let (_folder, client) = folder_and_client().await;
    create_with_image(&client, false).await;
    let grass = edit(&client, "add_image", json!({"name": "Grass", "width": 4, "height": 2, "palette": ["#00000000", "#FF0000FF", "#0000FFFF"]})).await;
    edit(&client, "set_pixels", json!({"layer": grass["layer_id"], "x": 0, "y": 0, "rows": ["01010202", "01010202"]})).await;
    let cut = edit(&client, "set_tile_size", json!({"image": grass["image_id"], "tile_size": [2, 2]})).await;
    assert_eq!(cut["can_undo"], false, "cutting is no undo step and clears the others");
    assert_eq!(project(&client).await["images"][1]["tiles"], json!({"first": 1, "columns": 2, "count": 2, "tile_size": [2, 2]}), "the numbers to place");

    let village = edit(&client, "add_map", json!({"name": "Village", "width": 4, "height": 3, "tile_size": [2, 2]})).await;
    let (map, layer) = (&village["map_id"], &village["layer_id"]);
    let placed = edit(&client, "set_tiles", json!({"layer": layer, "x": 0, "y": 0, "rows": [[1, 2]], "width": 4, "height": 2})).await;
    assert_eq!(placed["can_undo"], true, "one undo step");
    edit(&client, "set_tiles", json!({"layer": layer, "x": 1, "y": 0, "rows": [[0, null], [null, 2]]})).await;
    let whole = json!({"layer": layer, "x": 0, "y": 0, "width": 4, "height": 3});
    let rows = async || success(&client, "get_tiles", &whole).await["rows"].clone();
    let drawn = json!([[1, 0, 1, 2], [1, 2, 2, 2], [0, 0, 0, 0]]);
    assert_eq!(rows().await, drawn, "0 erased one tile and null kept two");

    let preview = call(&client, "preview_image", &json!({"map": map, "scale": 4})).await;
    assert_eq!(preview.content[0].as_image().map(|image| image.mime_type.as_str()), Some("image/png"), "the picture first");
    let described = text(&preview);
    assert_eq!(json!([described["width"], described["height"], described["scale"]]), json!([4, 3, 4]), "the size in tiles");

    let undone = edit(&client, "undo", json!({})).await;
    assert_eq!((&undone["map_id"], undone.get("image_id")), (map, None), "undo names the map");
    assert_eq!(rows().await, json!([[1, 2, 1, 2], [1, 2, 1, 2], [0, 0, 0, 0]]), "only the last call is taken back");
    edit(&client, "redo", json!({})).await;
    let gap = json!({"op": "set_tiles", "layer": layer, "x": 3, "y": 0, "rows": [[0]]});
    let move_down = json!({"op": "copy_region", "layer": layer, "x": 2, "y": 0, "width": 2, "height": 1, "to": [0, 2], "erase_source": true});
    edit(&client, "apply_operations", json!({"operations": [gap, move_down]})).await;
    assert_eq!(rows().await, json!([[1, 0, 0, 0], [1, 2, 2, 2], [1, 0, 0, 0]]), "the move sees the edit before it");
    edit(&client, "undo", json!({"steps": 2})).await;
    edit(&client, "copy_region", json!({"layer": layer, "x": 0, "y": 0, "width": 2, "height": 1, "to": [2, 2]})).await;
    assert_eq!(rows().await, json!([[1, 0, 1, 2], [1, 2, 2, 2], [0, 0, 1, 0]]), "a copy by a call of its own");
    edit(&client, "undo", json!({})).await;
    edit(&client, "save_project", json!({"path": TOWN})).await;
    let saved = project(&client).await;
    let opened = success(&client, "open_project", &json!({"path": TOWN})).await;
    assert_eq!((&opened["maps"], &opened["images"]), (&saved["maps"], &saved["images"]), "the same maps and tiles");
    assert_eq!(rows().await, drawn);
    edit(&client, "set_tiles", json!({"layer": layer, "x": 0, "y": 0, "rows": rows().await})).await;
    assert_eq!(project(&client).await["unsaved_changes"], false, "what get_tiles answers is what is there");
}

#[tokio::test]
async fn req_016_a_large_map_is_previewed_whole_unless_a_scale_is_given() {
    let (_folder, client) = folder_and_client().await;
    create_with_image(&client, false).await;
    let post = edit(&client, "add_image", json!({"name": "Post", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"]})).await;
    edit(&client, "set_pixels", json!({"layer": post["layer_id"], "x": 0, "y": 0, "rows": ["0001"]})).await;
    edit(&client, "set_tile_size", json!({"image": post["image_id"], "tile_size": [2, 1]})).await;
    let road = edit(&client, "add_map", json!({"name": "Road", "width": 600, "height": 1, "tile_size": [2, 1]})).await;
    edit(&client, "set_tiles", json!({"layer": road["layer_id"], "x": 0, "y": 0, "rows": [[1]]})).await;
    let map = &road["map_id"];
    let preview = call(&client, "preview_image", &json!({"map": map})).await;
    assert_eq!(preview.content[0].as_image().map(|image| image.data.as_str()), Some(LONG_MAP_IN_THE_PAGE), "apps/web/src/webmcp/tools.test.ts expects it too");
    let described = text(&preview);
    assert_eq!(json!([described["width"], described["height"], described["scale"]]), json!([600, 1, 0.5]), "half the size");
    let refusal = failure(&client, "preview_image", &json!({"map": map, "scale": 1})).await;
    assert_eq!(refusal["error"], "ResourceLimit", "{refusal}");
    assert!(refusal["message"].as_str().is_some_and(|message| message.contains("omit scale")), "{refusal}");
}

#[tokio::test]
async fn req_019_deleting_a_map_or_an_image_in_use_asks_for_what_is_missing_first() {
    let (_folder, client) = folder_and_client().await;
    let created = create_with_image(&client, false).await;
    let star = &first_image(&created)["id"];
    edit(&client, "set_tile_size", json!({"image": star, "tile_size": [1, 1]})).await;
    let village = edit(&client, "add_map", json!({"name": "Village", "width": 2, "height": 2, "tile_size": [1, 1]})).await;
    let (map, layer) = (&village["map_id"], &village["layer_id"]);
    edit(&client, "set_tiles", json!({"layer": layer, "x": 1, "y": 0, "rows": [[6]]})).await;
    refused_for(&client, "delete_image", json!({"image": star, "discard_changes": true}), "InvalidReference", &["is used on map Village"]).await;
    refused_for(&client, "set_tile_size", json!({"image": star, "tile_size": null}), "InvalidReference", &["is used on map Village"]).await;
    refused_for(&client, "set_pixels", json!({"layer": layer, "x": 0, "y": 0, "rows": ["01"]}), "InvalidReference", &["set_tiles"]).await;
    edit(&client, "add_image", json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]})).await;
    refused_for(&client, "delete_map", json!({"map": map}), "UnsavedChanges", &["save_project"]).await;
    edit(&client, "save_project", json!({"path": TOWN})).await;
    edit(&client, "delete_map", json!({"map": map})).await;
    assert_eq!(project(&client).await.get("maps"), None);
    let layers = edit(&client, "add_layer", json!({"above": bottom(&created)})).await;
    assert!(layers["layer_id"].is_string(), "the images are as they were");
    edit(&client, "delete_image", json!({"image": star, "discard_changes": true})).await;
}

fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = fs::read_dir(folder).expect("list").map(|entry| entry.expect("entry"));
    entries.map(|entry| (entry.file_name().into_string().expect("UTF-8"), fs::read(entry.path()).expect("read"))).collect()
}

#[tokio::test]
async fn req_021_and_028_a_map_is_exported_as_the_command_line_does_and_the_session_stays_as_it_was() {
    let (folder, client) = folder_and_client().await;
    let created = create_with_image(&client, false).await;
    refused_for(&client, "export_map", json!({"path": "town.tmj"}), "InvalidInput", &["the project has no map"]).await;
    edit(&client, "set_tile_size", json!({"image": first_image(&created)["id"], "tile_size": [1, 1]})).await;
    let village = edit(&client, "add_map", json!({"name": "Village", "width": 2, "height": 1, "tile_size": [1, 1]})).await;
    edit(&client, "save_project", json!({"path": TOWN})).await;
    edit(&client, "set_tiles", json!({"layer": village["layer_id"], "x": 0, "y": 0, "rows": [[2, 0]]})).await;
    let before = project(&client).await;
    let answer = json!({"revision": before["revision"], "path": "town.tmj", "image_paths": ["town.png", "town-tiles-1.png"]});
    assert_eq!(edit(&client, "export_map", json!({"path": "town.tmj"})).await, answer);
    assert_eq!(project(&client).await, before, "the project, its history, its revision and its unsaved changes");

    edit(&client, "save_project", json!({})).await;
    let beside = tempfile::tempdir().expect("a temporary directory");
    let place = Place { path: beside.path().join("town.tmj"), name: "town.tmj".into() };
    let saved = read_project(&folder.path().join(TOWN)).expect("a project");
    write_map(&place, &saved.map_export(0).expect("an export"), Existing::Refuse).expect("what chiyogami export-map writes");
    let mut written = files(folder.path());
    written.remove(TOWN);
    assert_eq!(written, files(beside.path()), "byte for byte");

    let before = files(folder.path());
    refused_for(&client, "export_map", json!({"path": "town.tmj"}), "FileExists", &["town.png, town-tiles-1.png and town.tmj already exist; use another path"])
        .await;
    refused_for(&client, "export_map", json!({"path": "town.png", "overwrite": true}), "FileAccess", &["ends in .tmj"]).await;
    refused_for(&client, "export_map", json!({"path": "../town.tmj", "overwrite": true}), "FileAccess", &["--dir"]).await;
    edit(&client, "add_map", json!({"name": "Harbor", "width": 1, "height": 1, "tile_size": [1, 1]})).await;
    refused_for(&client, "export_map", json!({"path": "town.tmj", "overwrite": true}), "InvalidInput", &["the project has 2 maps; pass map"]).await;
    assert_eq!(files(folder.path()), before, "nothing is written");
    edit(&client, "export_map", json!({"map": village["map_id"], "path": "town.tmj", "overwrite": true})).await;
    assert_eq!(files(folder.path()), before, "the same map again");
}
