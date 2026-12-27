#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;

use std::{fs, path::Path};

use calls::{at_revision, bottom, call, edit, failure, first_image, new_project, success, text};
use common::{Client, connect, within};
use editor_files::{read_project, write_sheet};
use serde_json::{Value, json};
use tempfile::TempDir;

const TOWN: &str = "town.chiyogami.json";
const PNG_IN_THE_PAGE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAYAAACzzX7wAAAANklEQVR4nIXMOw0AMBACUNKcI0TVQi1UAqLQ1M/QpMMl9xYWICQtHCRvoI+JX0Mh3tJ2WigfNgNHB9hM0gMeAAAAAElFTkSuQmCC";

async fn folder_and_client() -> (TempDir, Client) {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect(&["--dir", folder.path().to_str().expect("UTF-8")]).await;
    (folder, client)
}

async fn project(client: &Client) -> Value {
    success(client, "get_project", &json!({})).await
}

async fn add_tree(client: &Client) -> Value {
    edit(client, "add_image", json!({"name": "Tree", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"]})).await
}

async fn two_images(client: &Client) -> (Value, Value) {
    let created = success(client, "create_project", &new_project()).await;
    (first_image(&created).clone(), add_tree(client).await)
}

async fn fill(client: &Client, layer: &Value) -> Value {
    edit(client, "flood_fill", json!({"layer": layer, "at": [0, 0], "color": 1})).await
}

async fn refused(client: &Client, tool: &str, arguments: Value, error: &str, reasons: &[&str]) {
    let before = project(client).await;
    let refusal = failure(client, tool, &at_revision(arguments, &before["revision"])).await;
    assert_eq!((&refusal["error"], &refusal["revision"]), (&json!(error), &before["revision"]), "{tool}: {refusal}");
    let message = refusal["message"].as_str().expect("a message");
    for reason in reasons {
        assert!(message.contains(reason), "{tool}: {reason} is missing: {message}");
    }
    assert_eq!(project(client).await, before, "{tool} changes nothing");
}

fn listed(project: &Value) -> Vec<[Value; 2]> {
    project["images"].as_array().expect("images").iter().map(|image| [image["id"].clone(), image["name"].clone()]).collect()
}

fn sheet(folder: &Path, name: &str) -> [Vec<u8>; 2] {
    ["png", "json"].map(|kind| fs::read(folder.join(name).with_extension(kind)).expect("read"))
}

#[tokio::test]
async fn req_012_an_added_image_answers_with_its_ids_is_drawn_in_and_listed_after_the_others() {
    let client = connect(&[]).await;
    let created = success(&client, "create_project", &new_project()).await;
    let ids = ["5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b11", "5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b12", "5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b13"];
    let add = json!({"name": "Tree", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"], "id": ids[0], "layer_id": ids[1], "frame_id": ids[2]});
    let answer = call(&client, "add_image", &at_revision(add, &created["revision"])).await;
    let revision = text(&answer)["revision"].clone();
    assert_eq!(
        answer.content[0].as_text().expect("JSON text").text,
        format!(r#"{{"revision":{revision},"can_undo":false,"can_redo":false,"image_id":"{}","layer_id":"{}","frame_id":"{}"}}"#, ids[0], ids[1], ids[2]),
        "the exact fields and their order"
    );
    fill(&client, &json!(ids[1])).await;
    let after = project(&client).await;
    assert_eq!(first_image(&after), first_image(&created), "the first image stays as it was");
    let tree = json!({
        "id": ids[0], "name": "Tree", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"],
        "layers": [{"id": ids[1], "name": "Layer 1", "visible": true, "locked": false}],
        "frames": [{"id": ids[2], "duration_ms": 100}], "ranges": []
    });
    assert_eq!(after["images"][1], tree, "the same facts about every image");
}

#[tokio::test]
async fn req_012_undo_and_redo_name_the_image_they_changed_and_reach_only_the_one_edited_last() {
    let client = connect(&[]).await;
    let (star, tree) = two_images(&client).await;
    fill(&client, bottom(&json!({"images": [star]}))).await;
    let drawn = fill(&client, &tree["layer_id"]).await;
    assert_eq!((drawn.get("image_id"), &drawn["can_undo"]), (None, &json!(true)), "an edit only tells what it added");
    let revision = drawn["revision"].as_str().expect("a revision").to_owned();
    for (tool, directions) in [("undo", [false, true]), ("redo", [true, false])] {
        let current = project(&client).await["revision"].clone();
        let answer = success(&client, tool, &json!({"expected_revision": current})).await;
        let expected = json!({"revision": answer["revision"], "can_undo": directions[0], "can_redo": directions[1], "image_id": tree["image_id"]});
        assert_eq!(answer, expected, "{tool} changed the tree");
        assert_ne!(answer["revision"], revision, "the revision moves on");
    }
    edit(&client, "undo", json!({})).await;
    refused(&client, "undo", json!({}), "HistoryEmpty", &["undo"]).await;
    let kept = success(&client, "get_pixels", &json!({"layer": star["layers"][0]["id"], "x": 0, "y": 0, "width": 3, "height": 1})).await;
    assert_eq!(kept["rows"], json!(["010101"]), "the drawing in the other image can no longer be taken back");
}

#[tokio::test]
async fn req_012_an_omitted_image_is_refused_as_soon_as_there_are_two() {
    let (folder, client) = folder_and_client().await;
    let created = success(&client, "create_project", &new_project()).await;
    let changes = [
        ("set_color", json!({"index": 1, "rgba": "#FF0000FF"})),
        ("add_color", json!({"rgba": "#FF0000FF"})),
        ("export_sheet", json!({"path": "sheet.png", "overwrite": true})),
        ("delete_range", json!({"name": "walk"})),
    ];
    let frame = &first_image(&created)["frames"][0]["id"];
    let walk = json!({"name": "walk", "from": frame, "to": frame});
    edit(&client, "set_range", walk.clone()).await;
    for (tool, arguments) in &changes {
        edit(&client, tool, arguments.clone()).await;
    }
    call(&client, "preview_image", &json!({"frame": "all"})).await.content[0].as_image().expect("the only image");
    add_tree(&client).await;
    edit(&client, "set_range", walk).await;
    let written = sheet(folder.path(), "sheet.png");
    for (tool, arguments) in changes {
        refused(&client, tool, arguments, "InvalidInput", &["2 images", "pass image", "get_project"]).await;
    }
    assert_eq!(sheet(folder.path(), "sheet.png"), written, "no file is touched");
    for arguments in [json!({}), json!({"frame": "all"})] {
        let refusal = failure(&client, "preview_image", &arguments).await;
        assert_eq!(refusal["error"], "InvalidInput", "{refusal}");
        assert!(refusal["message"].as_str().is_some_and(|message| message.contains("pass image")), "{refusal}");
    }
}

#[tokio::test]
async fn req_028_every_change_to_the_list_moves_the_revision_and_counts_as_unsaved() {
    let (folder, client) = folder_and_client().await;
    let (star, tree) = two_images(&client).await;
    let image = &tree["image_id"];
    let mut save = json!({"path": TOWN});
    for (tool, arguments) in [
        ("add_image", json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]})),
        ("rename_image", json!({"image": image, "name": "Oak"})),
        ("delete_image", json!({"image": image})),
    ] {
        edit(&client, "save_project", save.take()).await;
        save = json!({});
        let before = project(&client).await;
        assert_eq!(before["unsaved_changes"], false, "saved before {tool}");
        let same = json!({"image": star["id"], "name": "Image 1"});
        let kept = edit(&client, "rename_image", same).await;
        assert_eq!((&kept["revision"], &project(&client).await), (&before["revision"], &before), "the same name is no change");
        let answer = edit(&client, tool, arguments.clone()).await;
        let after = project(&client).await;
        assert_eq!(json!([after["unsaved_changes"], after["can_undo"], after["can_redo"]]), json!([true, false, false]), "after {tool}");
        assert_eq!(answer["revision"], after["revision"], "the revision to send next");
        let late = failure(&client, tool, &at_revision(arguments, &before["revision"])).await;
        assert_eq!((&late["error"], &late["revision"]), (&json!("RevisionConflict"), &after["revision"]), "{tool} with the revision of the time before");
        let mut create = new_project();
        assert_eq!(failure(&client, "create_project", &create).await["error"], "UnsavedChanges", "{tool} would be lost");
        create["discard_changes"] = false.into();
        assert_eq!(failure(&client, "create_project", &create).await["error"], "UnsavedChanges", "{tool} would be lost");
    }
    edit(&client, "save_project", json!({})).await;
    let saved = project(&client).await;
    assert_eq!(listed(&saved).iter().map(|[_, name]| name.clone()).collect::<Vec<_>>(), ["Image 1", "Moon"], "what is left");
    let opened = success(&client, "open_project", &json!({"path": TOWN})).await;
    assert_eq!(opened["images"], saved["images"], "the file has the same images");
    assert_eq!(read_project(&folder.path().join(TOWN)).expect("a project").images().len(), 2);
}

#[tokio::test]
async fn req_028_deleting_an_image_needs_a_saved_project_or_the_word_of_the_user() {
    let (_folder, client) = folder_and_client().await;
    let (star, tree) = two_images(&client).await;
    let delete = json!({"image": tree["image_id"]});
    for arguments in [delete.clone(), json!({"image": tree["image_id"], "discard_changes": false})] {
        refused(&client, "delete_image", arguments, "UnsavedChanges", &["save_project", "discard_changes: true", "user"]).await;
    }
    edit(&client, "save_project", json!({"path": TOWN})).await;
    let saved = project(&client).await;
    edit(&client, "delete_image", delete.clone()).await;
    assert_eq!(listed(&project(&client).await), [[star["id"].clone(), json!("Image 1")]], "a saved project needs no more words");
    let opened = success(&client, "open_project", &json!({"path": TOWN, "discard_changes": true})).await;
    assert_eq!(opened["images"], saved["images"], "the file still has the image");
    fill(&client, &tree["layer_id"]).await;
    refused(&client, "delete_image", delete, "UnsavedChanges", &["save_project"]).await;
    edit(&client, "delete_image", json!({"image": tree["image_id"], "discard_changes": true})).await;
    assert_eq!(listed(&project(&client).await).len(), 1, "deleted on request");
    refused(&client, "delete_image", json!({"image": star["id"], "discard_changes": true}), "LastImage", &["add another image first"]).await;
}

#[tokio::test]
async fn req_018_the_sheet_of_the_chosen_image_is_the_one_of_the_command_line() {
    let (folder, client) = folder_and_client().await;
    let (_, tree) = two_images(&client).await;
    fill(&client, &tree["layer_id"]).await;
    edit(&client, "add_frame", json!({"after": tree["frame_id"]})).await;
    edit(&client, "save_project", json!({"path": TOWN})).await;
    let answer = edit(&client, "export_sheet", json!({"image": tree["image_id"], "path": "tree.png"})).await;
    assert_eq!(json!([answer["width"], answer["height"], answer["frame_count"]]), json!([4, 1, 2]), "the frames of the tree");
    let saved = read_project(&folder.path().join(TOWN)).expect("a project");
    let beside = tempfile::tempdir().expect("a temporary directory");
    let place = editor_files::Place { path: beside.path().join("tree.png"), name: "tree.png".into() };
    write_sheet(&place, &saved.images()[1].sheet(None).expect("a sheet"), editor_files::Existing::Refuse).expect("what chiyogami export-sheet writes");
    assert_eq!(sheet(folder.path(), "tree.png"), sheet(beside.path(), "tree.png"), "byte for byte");
    refused(&client, "export_sheet", json!({"image": tree["frame_id"], "path": "none.png"}), "InvalidReference", &["no image has the ID"]).await;
}

#[tokio::test]
async fn req_016_a_preview_of_a_chosen_image_is_the_same_png_as_in_the_page() {
    let client = connect(&[]).await;
    let (star, tree) = two_images(&client).await;
    edit(&client, "set_pixels", json!({"layer": tree["layer_id"], "x": 1, "y": 0, "rows": ["01"]})).await;
    for arguments in [json!({"image": tree["image_id"], "scale": 4}), json!({"frame": tree["frame_id"], "scale": 4})] {
        let result = call(&client, "preview_image", &arguments).await;
        let shown = result.content[0].as_image().map(|image| image.data.as_str());
        assert_eq!(shown, Some(PNG_IN_THE_PAGE), "apps/web/src/webmcp/tools.test.ts expects it too");
    }
    let refusal = failure(&client, "preview_image", &json!({"image": star["id"], "frame": tree["frame_id"]})).await;
    assert_eq!(refusal["error"], "InvalidReference", "{refusal}");
    assert!(
        [&star["id"], &tree["image_id"], &tree["frame_id"]]
            .iter()
            .all(|id| refusal["message"].as_str().is_some_and(|text| text.contains(id.as_str().expect("an ID")))),
        "{refusal}"
    );
}

#[tokio::test]
async fn req_012_the_descriptions_tell_which_edits_undo_can_take_back() {
    let client = connect(&[]).await;
    let tools = within(client.list_all_tools()).await.expect("list tools");
    let describes = |name: &str, words: &[&str]| {
        let text = tools.iter().find(|tool| tool.name == name).and_then(|tool| tool.description.clone()).expect("a described tool");
        assert!(words.iter().all(|word| text.contains(word)), "{name}: {text}");
    };
    describes("undo", &["Only the image or map edited last", "adding, renaming or deleting", "set_tile_size", "image_id or map_id"]);
    for tool in ["add_image", "rename_image", "delete_image", "set_tile_size", "add_map", "rename_map", "delete_map"] {
        describes(tool, &["clears the undo steps"]);
    }
    for tool in ["rename_image", "rename_map"] {
        describes(tool, &["the name it has changes nothing"]);
    }
    for tool in ["delete_image", "delete_map"] {
        describes(tool, &["cannot be undone", "saved file"]);
    }
    describes("delete_image", &["tiles are on a map"]);
}
