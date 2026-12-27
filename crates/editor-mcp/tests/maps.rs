#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;

use calls::{at_revision, bottom, call, edit, failure, first_image, new_project, success, text};
use common::{Client, connect};
use serde_json::{Value, json};
use tempfile::TempDir;

const TOWN: &str = "town.chiyogami.json";

async fn folder_and_client() -> (TempDir, Client) {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect(&["--dir", folder.path().to_str().expect("UTF-8")]).await;
    (folder, client)
}

async fn project(client: &Client) -> Value {
    success(client, "get_project", &json!({})).await
}

async fn refused(client: &Client, tool: &str, arguments: Value, error: &str, reason: &str) {
    let before = project(client).await;
    let refusal = failure(client, tool, &at_revision(arguments, &before["revision"])).await;
    assert_eq!((&refusal["error"], &refusal["revision"]), (&json!(error), &before["revision"]), "{tool}: {refusal}");
    assert!(refusal["message"].as_str().is_some_and(|message| message.contains(reason)), "{tool}: {reason} is missing: {refusal}");
    assert_eq!(project(client).await, before, "{tool} changes nothing");
}

#[tokio::test]
async fn req_020_an_added_image_is_cut_into_tiles_placed_on_a_map_previewed_undone_saved_and_opened_again() {
    let (_folder, client) = folder_and_client().await;
    success(&client, "create_project", &new_project()).await;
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
    edit(&client, "save_project", json!({"path": TOWN})).await;
    let saved = project(&client).await;
    let opened = success(&client, "open_project", &json!({"path": TOWN})).await;
    assert_eq!((&opened["maps"], &opened["images"]), (&saved["maps"], &saved["images"]), "the same maps and tiles");
    assert_eq!(rows().await, drawn);
    edit(&client, "set_tiles", json!({"layer": layer, "x": 0, "y": 0, "rows": rows().await})).await;
    assert_eq!(project(&client).await["unsaved_changes"], false, "what get_tiles answers is what is there");
}

#[tokio::test]
async fn req_019_deleting_a_map_or_an_image_in_use_asks_for_what_is_missing_first() {
    let (_folder, client) = folder_and_client().await;
    let created = success(&client, "create_project", &new_project()).await;
    let star = &first_image(&created)["id"];
    edit(&client, "add_image", json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]})).await;
    edit(&client, "set_tile_size", json!({"image": star, "tile_size": [1, 1]})).await;
    let village = edit(&client, "add_map", json!({"name": "Village", "width": 2, "height": 2, "tile_size": [1, 1]})).await;
    let (map, layer) = (&village["map_id"], &village["layer_id"]);
    edit(&client, "set_tiles", json!({"layer": layer, "x": 1, "y": 0, "rows": [[6]]})).await;
    refused(&client, "delete_image", json!({"image": star, "discard_changes": true}), "InvalidReference", "is used on map Village").await;
    refused(&client, "set_tile_size", json!({"image": star, "tile_size": null}), "InvalidReference", "is used on map Village").await;
    refused(&client, "set_pixels", json!({"layer": layer, "x": 0, "y": 0, "rows": ["01"]}), "InvalidReference", "set_tiles").await;
    refused(&client, "delete_map", json!({"map": map}), "UnsavedChanges", "save_project").await;
    edit(&client, "save_project", json!({"path": TOWN})).await;
    edit(&client, "delete_map", json!({"map": map})).await;
    assert_eq!(project(&client).await.get("maps"), None);
    let layers = edit(&client, "add_layer", json!({"above": bottom(&created)})).await;
    assert!(layers["layer_id"].is_string(), "the images are as they were");
    edit(&client, "delete_image", json!({"image": star, "discard_changes": true})).await;
}
