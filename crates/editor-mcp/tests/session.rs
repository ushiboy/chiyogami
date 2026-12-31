#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;
#[path = "common/page.rs"]
mod page;

use base64::{Engine, engine::general_purpose::STANDARD};
use calls::{at_revision, bottom, call, create_with_image, edit, failure, first_image, folder_and_client, new_project, project, refused_for, success, text};
use common::{Client, connect, within};
use page::{next_call, open_page_from_dev_server, send};
use rmcp::{
    ServiceError,
    model::{CallToolRequestParams, Tool},
};
use serde_json::{Value, json};

const CODEX_DEFINITION_BYTES: usize = 5_000;
const PNG_IN_THE_PAGE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAYAAACzzX7wAAAANklEQVR4nIXMOw0AMBACUNKcI0TVQi1UAqLQ1M/QpMMl9xYWICQtHCRvoI+JX0Mh3tJ2WigfNgNHB9hM0gMeAAAAAElFTkSuQmCC";
const EVERY_FRAME_IN_THE_PAGE: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAECAYAAACHtL/sAAAARElEQVR4nKWOywkAIAxDg3SjruAKrqAruIIjdKjO5Ocg1IKnvksIgSQkIhMbZj6C1gcstWTYXFUfnxCEfLPnt3x9+MEC7BEScDEy6X4AAAAASUVORK5CYII=";
const WITHOUT_UNDO_STEP: [&str; 14] = [
    "apply_operations",
    "undo",
    "redo",
    "save_project",
    "export_sheet",
    "export_map",
    "rename_project",
    "add_image",
    "rename_image",
    "delete_image",
    "set_tile_size",
    "add_map",
    "rename_map",
    "delete_map",
];
const WITHOUT_PROJECT: [&str; 4] = ["get_console", "connect_browser", "create_project", "open_project"];

fn example(tool: &str, project: &Value) -> Value {
    let (image, frame, layer) = (&first_image(project)["id"], &first_image(project)["frames"][0]["id"], bottom(project));
    let (map, map_layer) = (&project["maps"][0]["id"], &project["maps"][0]["layers"][0]["id"]);
    match tool {
        "get_project" | "undo" | "redo" | "connect_browser" => json!({}),
        "get_pixels" => json!({"frame": frame, "layer": layer, "x": 0, "y": 0, "width": 3, "height": 2}),
        "get_tiles" => json!({"layer": map_layer, "x": 0, "y": 0, "width": 2, "height": 1}),
        "preview_image" => json!({"image": image, "frame": frame, "scale": 2}),
        "get_console" => json!({"console": "nes"}),
        "check_console" => json!({"console": "nes", "image": image, "frame": frame}),
        "create_project" => new_project(),
        "open_project" | "save_project" => json!({"path": "star.chiyogami.json"}),
        "export_sheet" => json!({"image": image, "path": "star.png", "columns": 1}),
        "export_map" => json!({"map": map, "path": "town.tmj"}),
        "set_pixels" => json!({"frame": frame, "layer": layer, "x": 1, "y": 0, "rows": ["01..", "..01"]}),
        "draw_line" => json!({"frame": frame, "layer": layer, "from": [0, 1], "to": [2, 1], "color": 1}),
        "draw_rectangle" => json!({"frame": frame, "layer": layer, "from": [0, 0], "to": [2, 1], "color": 1}),
        "flood_fill" => json!({"frame": frame, "layer": layer, "at": [2, 1], "color": 1}),
        "copy_region" => json!({"frame": frame, "layer": layer, "x": 0, "y": 0, "width": 1, "height": 1, "to": [2, 1]}),
        "add_frame" => json!({"after": frame, "duplicate": true}),
        "delete_frame" => json!({"frame": frame}),
        "update_frame" => json!({"frame": frame, "change": {"position": 1}}),
        "set_range" => json!({"previous_name": "walk", "name": "run", "from": frame, "to": frame}),
        "delete_range" => json!({"image": image, "name": "walk"}),
        "add_layer" => json!({"above": layer}),
        "delete_layer" => json!({"layer": layer}),
        "update_layer" => json!({"layer": layer, "change": {"name": "Sky"}}),
        "set_color" => json!({"image": image, "index": 1, "rgba": "#FF0000FF"}),
        "add_color" => json!({"image": image, "rgba": "#FF0000FF"}),
        "delete_color" => json!({"image": image, "index": 2}),
        "rename_project" => json!({"name": "Galaxy"}),
        "add_image" => json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"], "id": null, "layer_id": null, "frame_id": null}),
        "rename_image" => json!({"image": image, "name": "Moon"}),
        "delete_image" => json!({"image": image, "discard_changes": true}),
        "set_tile_size" => json!({"image": image, "tile_size": [1, 1]}),
        "add_map" => json!({"name": "Village", "width": 2, "height": 1, "tile_size": [3, 2], "id": null, "layer_id": null}),
        "rename_map" => json!({"map": map, "name": "Harbor"}),
        "delete_map" => json!({"map": map, "discard_changes": true}),
        "set_tiles" => json!({"layer": map_layer, "x": 0, "y": 0, "rows": [[1]], "width": 2}),
        "apply_operations" => json!({"operations": [{"op": "rename_project", "name": "Galaxy"}]}),
        _ => panic!("give an example of the arguments of {tool}, so that it is checked too"),
    }
}

async fn state(client: &Client) -> (Value, Value) {
    let project = project(client).await;
    let pixels = success(client, "get_pixels", &example("get_pixels", &project)).await;
    (project, pixels)
}

async fn project_with_undo_and_redo(client: &Client) -> (Value, Value) {
    let created = create_with_image(client, true).await;
    let layer = bottom(&created);
    edit(client, "add_color", json!({"rgba": "#FF0000FF"})).await;
    edit(client, "add_image", example("add_image", &created)).await;
    edit(client, "set_tile_size", json!({"image": first_image(&created)["id"], "tile_size": [3, 2]})).await;
    edit(client, "add_map", example("add_map", &created)).await;
    edit(client, "add_layer", example("add_layer", &created)).await;
    let added = edit(client, "add_frame", example("add_frame", &created)).await;
    edit(client, "set_range", json!({"name": "walk", "from": added["frame_id"], "to": added["frame_id"]})).await;
    edit(client, "draw_line", json!({"frame": first_image(&created)["frames"][0]["id"], "layer": layer, "from": [0, 0], "to": [0, 0], "color": 1})).await;
    edit(client, "draw_line", json!({"frame": first_image(&created)["frames"][0]["id"], "layer": layer, "from": [1, 1], "to": [1, 1], "color": 1})).await;
    edit(client, "undo", json!({})).await;
    let state = state(client).await;
    assert_eq!((&state.0["can_undo"], &state.0["can_redo"]), (&json!(true), &json!(true)), "both directions are possible");
    state
}

async fn tools(client: &Client) -> Vec<Tool> {
    within(client.list_all_tools()).await.expect("list tools")
}

fn is_read_only(tool: &Tool) -> bool {
    tool.annotations.as_ref().and_then(|hints| hints.read_only_hint) == Some(true)
}

fn works_on_files(tool: &Tool) -> bool {
    ["create_project", "open_project", "save_project", "export_sheet", "export_map"].contains(&tool.name.as_ref())
}

fn is_change(tool: &Tool) -> bool {
    !WITHOUT_PROJECT.contains(&tool.name.as_ref()) && !is_read_only(tool)
}

async fn until_the_server_answers_itself(client: &Client) {
    within(async { while call(client, "get_project", &json!({})).await.is_error == Some(true) {} }).await;
}

#[tokio::test]
async fn req_012_a_client_creates_draws_undoes_and_reads_back_a_project() {
    let client = connect(&[]).await;
    let empty = success(&client, "create_project", &new_project()).await;
    assert_eq!(json!([empty["name"], empty["images"]]), json!(["Star", []]), "the new project starts empty");
    assert_eq!(json!([empty["can_undo"], empty["can_redo"], empty["unsaved_changes"]]), json!([false, false, false]), "nothing is drawn yet");
    for (tool, arguments) in [("preview_image", json!({})), ("check_console", json!({"console": "nes"}))] {
        let error = failure(&client, tool, &arguments).await;
        assert_eq!(error["error"], "InvalidInput", "{tool}: {error}");
        assert!(
            error["message"].as_str().is_some_and(|message| message.contains("the project has no image") && message.contains("add_image")),
            "{tool}: {error}"
        );
    }
    refused_for(&client, "add_color", json!({"rgba": "#FF0000FF"}), "InvalidInput", &["the project has no image", "add_image"]).await;
    edit(&client, "add_image", json!({"name": "Image 1", "width": 3, "height": 2, "palette": ["#00000000", "#334455FF"]})).await;
    let created = project(&client).await;
    let image = first_image(&created);
    assert_eq!(
        json!([created["name"], created["images"].as_array().map(Vec::len), image["name"], image["width"], image["height"], image["palette"]]),
        json!(["Star", 1, "Image 1", 3, 2, ["#00000000", "#334455FF"]]),
        "the added image"
    );
    let revision = created["revision"].as_str().expect("a revision");

    let drawn =
        success(&client, "set_pixels", &at_revision(json!({"layer": bottom(&created), "x": 0, "y": 0, "rows": ["010101", "00..01"]}), &json!(revision))).await;
    assert_eq!(json!([drawn["can_undo"], drawn["can_redo"]]), json!([true, false]), "the edit can be undone");
    assert_ne!(drawn["revision"], created["revision"], "the revision moves on");
    let rows = async || state(&client).await.1["rows"].clone();
    assert_eq!(rows().await, json!(["010101", "000001"]), "every pixel of the call");

    let undone = success(&client, "undo", &json!({"expected_revision": drawn["revision"]})).await;
    assert_eq!((rows().await, &undone["can_undo"]), (json!(["000000", "000000"]), &json!(false)), "one undo takes the whole call back");
    success(&client, "redo", &json!({"expected_revision": undone["revision"]})).await;
    assert_eq!(rows().await, json!(["010101", "000001"]), "redo brings it back");
    assert_eq!(project(&client).await["unsaved_changes"], true, "the project was edited");
}

#[tokio::test]
async fn req_012_added_layers_and_colors_are_named_in_the_answer() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let layer = edit(&client, "add_layer", json!({"above": bottom(&created)})).await;
    let color = edit(&client, "add_color", json!({"rgba": "#FF0000FF"})).await;
    let layers = first_image(&project(&client).await)["layers"].clone();
    assert_eq!((&layer["layer_id"], &color["color_index"]), (&layers[1]["id"], &json!(2)), "ready to be used in the next call");
    let chosen = json!("5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b11");
    let given = edit(&client, "add_layer", json!({"above": bottom(&created), "id": chosen})).await;
    let layers = first_image(&project(&client).await)["layers"].clone();
    assert_eq!((&given["layer_id"], &layers[1]["id"], &layers[2]["id"]), (&chosen, &chosen, &layer["layer_id"]), "the caller's ID, directly above");
    let between = edit(&client, "add_layer", json!({"above": chosen})).await;
    let layers = first_image(&project(&client).await)["layers"].clone();
    assert_eq!((&between["layer_id"], &layers[3]["id"]), (&layers[2]["id"], &layer["layer_id"]), "the third of four layers");
    let filled = edit(&client, "flood_fill", json!({"layer": layer["layer_id"], "at": [0, 0], "color": color["color_index"]})).await;
    assert_eq!((filled.get("layer_id"), filled.get("color_index")), (None, None), "other edits add nothing");
}

#[tokio::test]
async fn req_012_additions_end_the_answer_with_the_new_id_or_index_and_history_steps_with_the_image() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let layer = bottom(&created);
    let id = "5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b11";
    let changed = format!(r#","image_id":{},"steps":1"#, first_image(&created)["id"]);
    let mut revision = created["revision"].clone();
    for (tool, args, added, redo) in [
        ("add_layer", json!({"above":layer,"id":id}), format!(r#","layer_id":"{id}""#), false),
        ("add_color", example("add_color", &created), String::from(r#","color_index":2"#), false),
        ("add_color", example("add_color", &created), String::from(r#","color_index":3"#), false),
        ("add_frame", json!({"after":first_image(&created)["frames"][0]["id"],"id":id}), format!(r#","frame_id":"{id}""#), false),
        ("undo", json!({}), changed.clone(), true),
        ("redo", json!({}), changed, false),
    ] {
        let answer = call(&client, tool, &at_revision(args, &revision)).await;
        revision = text(&answer)["revision"].clone();
        assert_eq!(
            answer.content[0].as_text().expect("JSON text").text,
            format!(r#"{{"revision":{revision},"can_undo":true,"can_redo":{redo}{added}}}"#),
            "the exact fields and their order after {tool}"
        );
    }
    let refused = failure(&client, "add_layer", &at_revision(json!({"above":layer,"id":id}), &revision)).await;
    assert_eq!(refused["error"], "InvalidReference", "a duplicate layer ID");
    assert_eq!((refused.get("layer_id"), refused.get("color_index")), (None, None), "a refusal adds nothing");
}

#[tokio::test]
async fn req_028_every_changing_tool_refuses_revisions_that_are_not_the_current_one() {
    let (folder, client) = folder_and_client().await;
    let changes: Vec<_> = tools(&client).await.into_iter().filter(is_change).collect();
    assert_eq!(changes.len(), 31, "twenty-five edits, several at once, undo, redo, save and two exports");
    for tool in changes {
        let name = tool.name.as_ref();
        let other_session = project_with_undo_and_redo(&client).await.0["revision"].clone();
        let before = project_with_undo_and_redo(&client).await;
        let current = &before.0["revision"];
        let file_count = || folder.path().read_dir().expect("list").count();
        let files_before = file_count();
        let number = |revision: &Value| revision.as_str().and_then(|text| text.split_once('-')).expect("session-number").1.to_owned();
        assert_eq!(number(&other_session), number(current), "both sessions are at the same number");
        let earlier = json!(current.as_str().expect("a revision").replace("-11", "-10"));
        assert_ne!(&earlier, current, "an earlier revision");
        for stale in [&earlier, &other_session, &json!("7"), &json!("")] {
            let error = failure(&client, name, &at_revision(example(name, &before.0), stale)).await;
            assert_eq!((&error["error"], &error["revision"]), (&json!("RevisionConflict"), current), "{name} at {stale}");
            assert_eq!(state(&client).await, before, "{name} at {stale} changes nothing");
            assert_eq!(file_count(), files_before, "{name} at {stale} writes nothing");
        }
        for absent in [example(name, &before.0), at_revision(example(name, &before.0), &json!(4)), at_revision(example(name, &before.0), &Value::Null)] {
            let error = failure(&client, name, &absent).await;
            assert_eq!(error["error"], "InvalidInput", "{name} needs a revision: {error}");
            assert!(error["message"].as_str().is_some_and(|message| message.contains("expected_revision")), "the argument is named: {error}");
            assert_eq!(state(&client).await, before, "{name} without a revision changes nothing");
        }
        let accepted = success(&client, name, &at_revision(example(name, &before.0), current)).await;
        assert_eq!(
            &accepted["revision"] == current,
            ["save_project", "export_sheet", "export_map"].contains(&name),
            "{name} works at the current revision, and only writing files keeps it"
        );
    }
}

#[tokio::test]
async fn req_028_files_are_refused_while_a_page_is_connected_and_the_other_tools_work_on_its_project_until_it_closes() {
    const PAGE_REVISION: &str = "11111111-4";
    let (folder, client) = folder_and_client().await;
    project_with_undo_and_redo(&client).await;
    edit(&client, "save_project", json!({"path": "star.chiyogami.json"})).await;
    edit(&client, "undo", json!({})).await;
    let before = state(&client).await;
    let file = folder.path().join("star.chiyogami.json");
    let saved = std::fs::read(&file).expect("the saved project");
    let mut page = open_page_from_dev_server(&client).await;

    let tools = tools(&client).await;
    let (forwarded, refused): (Vec<_>, Vec<_>) = tools.iter().filter(|tool| tool.name != "connect_browser").partition(|tool| !works_on_files(tool));
    assert_eq!((forwarded.len(), refused.len()), (34, 5), "every reading and editing tool, and save, two exports, create and open");
    for tool in refused {
        let mut possible = example(&tool.name, &before.0);
        possible[if is_change(tool) { "expected_revision" } else { "discard_changes" }] =
            if is_change(tool) { before.0["revision"].clone() } else { true.into() };
        for arguments in [possible, json!({})] {
            let error = failure(&client, &tool.name, &arguments).await;
            assert_eq!((&error["error"], error.get("revision")), (&json!("PageConnected"), None), "{} with {arguments}: {error}", tool.name);
            assert!(error["message"].as_str().is_some_and(|message| message.contains("Disconnect")), "the way out: {error}");
        }
    }
    let unknown = within(client.call_tool(CallToolRequestParams::new("format_disk"))).await;
    assert!(matches!(unknown, Err(ServiceError::McpError(_))), "still a protocol error: {unknown:?}");

    let answer = json!({"revision": PAGE_REVISION}).to_string();
    for (id, tool) in (1..).zip(forwarded) {
        let page_side = async {
            let request = next_call(&mut page).await;
            send(&mut page, json!({"type": "done", "id": request["id"], "value": {"content": [{"type": "text", "text": answer}], "isError": false}})).await;
            request
        };
        let arguments = example(&tool.name, &before.0);
        let (answered, request) = within(async { tokio::join!(success(&client, &tool.name, &arguments), page_side) }).await;
        assert_eq!((request["name"].as_str(), &request["id"]), (Some(tool.name.as_ref()), &json!(id)), "the page gets the reads and edits, and nothing else");
        assert_eq!(answered["revision"], PAGE_REVISION, "the project of the page");
    }

    page.close(None).await.expect("the page closes");
    until_the_server_answers_itself(&client).await;
    assert_eq!(state(&client).await, before, "the project, its history and its unsaved change are still there");
    assert_eq!((std::fs::read(&file).expect("the file"), folder.path().read_dir().expect("list").count()), (saved, 1), "no file was touched");
    let fill = |revision: &Value| at_revision(example("flood_fill", &before.0), revision);
    let error = failure(&client, "flood_fill", &fill(&json!(PAGE_REVISION))).await;
    assert_eq!((&error["error"], &error["revision"]), (&json!("RevisionConflict"), &before.0["revision"]), "a revision of the page does not fit here");
    success(&client, "flood_fill", &fill(&before.0["revision"])).await;
}

#[tokio::test]
async fn req_028_a_read_the_page_leaves_unanswered_fails_when_the_page_closes() {
    let client = connect(&[]).await;
    create_with_image(&client, false).await;
    let before = state(&client).await;
    let mut page = open_page_from_dev_server(&client).await;
    let page_side = async {
        next_call(&mut page).await;
        assert_eq!(failure(&client, "save_project", &json!({})).await["error"], "PageConnected", "refused at once while the page is still busy");
        page.close(None).await.expect("the page closes");
    };
    let arguments = example("get_pixels", &before.0);
    let (unanswered, ()) = tokio::join!(call(&client, "get_pixels", &arguments), page_side);
    assert_eq!(
        (unanswered.is_error, &text(&unanswered)["error"]),
        (Some(true), &json!("PageFailed")),
        "the server does not answer for the page with its own project"
    );
    assert_eq!(state(&client).await, before, "the next reads come from the server's own project");
}

#[tokio::test]
async fn req_028_edits_sent_as_a_page_connects_and_leaves_are_made_once_or_refused() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    for round in 0..10 {
        let before = project(&client).await["revision"].clone();
        let fill = at_revision(json!({"layer": bottom(&created), "at": [0, 0], "color": (round + 1) % 2}), &before);
        let edits = async { tokio::join!(call(&client, "flood_fill", &fill), call(&client, "flood_fill", &fill), call(&client, "flood_fill", &fill)) };
        let visit = async { open_page_from_dev_server(&client).await.close(None).await.expect("the page closes") };
        let ((first, second, third), ()) = tokio::join!(edits, visit);
        until_the_server_answers_itself(&client).await;

        let (made, refused): (Vec<_>, Vec<_>) = [&first, &second, &third].into_iter().map(text).partition(|answer| answer.get("error").is_none());
        assert!(refused.iter().all(|answer| answer["error"] == "PageFailed" || answer["error"] == "RevisionConflict"), "{refused:?}");
        let after = project(&client).await["revision"].clone();
        assert!(made.len() <= 1, "one revision allows one edit");
        assert_eq!(&after, made.first().map_or(&before, |answer| &answer["revision"]), "only what was reported as made is there");
    }
}

#[tokio::test]
async fn req_028_of_two_edits_sent_with_one_revision_only_one_is_made() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let edit = at_revision(json!({"layer": bottom(&created), "at": [0, 0], "color": 1}), &created["revision"]);
    let (first, second) = tokio::join!(call(&client, "flood_fill", &edit), call(&client, "flood_fill", &edit));
    let mut refused = [first.is_error, second.is_error];
    refused.sort();
    assert_eq!(refused, [Some(false), Some(true)], "the later one is refused");
}

#[tokio::test]
async fn req_012_every_project_tool_says_when_no_project_is_open() {
    let client = connect(&[]).await;
    let tools: Vec<_> = tools(&client).await.into_iter().filter(|tool| !WITHOUT_PROJECT.contains(&tool.name.as_ref())).collect();
    assert_eq!(tools.len(), 36, "five reads, twenty-five edits, several at once, undo, redo, save and two exports");
    for tool in &tools {
        let id = json!("5b0f7a52-3c1e-4f0a-9a57-0c5d1f0e6b11");
        let mut arguments =
            example(&tool.name, &json!({"images": [{"id": id, "layers": [{"id": id}], "frames": [{"id": id}]}], "maps": [{"id": id, "layers": [{"id": id}]}]}));
        if is_change(tool) {
            arguments = at_revision(arguments, &json!("00000000-0"));
        }
        let error = failure(&client, &tool.name, &arguments).await;
        assert_eq!((&error["error"], error.get("revision")), (&json!("NoProject"), None), "{}", tool.name);
    }
}

#[tokio::test]
async fn req_012_and_022_the_limits_and_colors_of_a_console_can_be_read_before_and_after_a_project_is_open() {
    let client = connect(&[]).await;
    for is_open in [false, true] {
        if is_open {
            success(&client, "create_project", &new_project()).await;
        }
        let nes = success(&client, "get_console", &json!({"console": "nes"})).await;
        assert_eq!((&nes["tile_limit"], nes["colors"].as_array().map(Vec::len), nes.get("revision")), (&json!(4), Some(54), None), "open: {is_open}");
        for (console, limits) in
            [("game_boy", json!({"tile_limit": 4, "image_limit": 4})), ("game_boy_color", json!({"tile_limit": 4})), ("snes", json!({"tile_limit": 16}))]
        {
            assert_eq!(success(&client, "get_console", &json!({"console": console})).await, limits, "{console}, open: {is_open}");
        }
        for arguments in [json!({}), json!({"console": "mega_drive"}), json!({"console": "nes", "image": null})] {
            assert_eq!(failure(&client, "get_console", &arguments).await["error"], "InvalidInput", "{arguments}, open: {is_open}");
        }
    }
    let nes = success(&client, "get_console", &json!({"console": "nes"})).await;
    let palette: Vec<_> = std::iter::once(json!("#00000000")).chain(nes["colors"].as_array().expect("colors").iter().cloned()).collect();
    let image = edit(&client, "add_image", json!({"name": "Hero", "width": 8, "height": 8, "palette": palette})).await;
    assert!(image["image_id"].is_string(), "add_image takes the colors as they are");
}

#[tokio::test]
async fn req_028_creating_a_project_keeps_unsaved_changes_unless_told_to_discard_them() {
    let client = connect(&[]).await;
    success(&client, "create_project", &new_project()).await;
    let create = |name: &str, discard: Option<bool>| {
        let mut arguments = json!({"name": name});
        if let Some(discard) = discard {
            arguments["discard_changes"] = discard.into();
        }
        arguments
    };
    let replaced = success(&client, "create_project", &create("Second", None)).await;
    assert_eq!(replaced["name"], "Second", "an untouched project is replaced");
    edit(&client, "add_image", json!({"name": "Image 1", "width": 3, "height": 2, "palette": ["#00000000", "#334455FF"]})).await;
    let before = state(&client).await;
    for discard in [None, Some(false)] {
        let error = failure(&client, "create_project", &create("Third", discard)).await;
        assert_eq!((&error["error"], &error["revision"]), (&json!("UnsavedChanges"), &before.0["revision"]), "the drawing would be lost");
        assert!(error["message"].as_str().is_some_and(|message| message.contains("discard_changes")), "the way out: {error}");
    }
    let error = failure(&client, "create_project", &create(&"a".repeat(301), Some(true))).await;
    assert_eq!(error["error"], "NameTooLong", "an overlong project name");
    assert_eq!(state(&client).await, before, "every refusal keeps the open project");
    let created = success(&client, "create_project", &create("Third", Some(true))).await;
    assert_eq!(
        json!([created["name"], created["images"], created["unsaved_changes"], created["can_undo"]]),
        json!(["Third", [], false, false]),
        "a fresh empty project"
    );
}

#[tokio::test]
async fn req_012_arguments_that_do_not_match_the_definition_change_nothing() {
    let client = connect(&[]).await;
    let before = project_with_undo_and_redo(&client).await;
    for tool in &tools(&client).await {
        let mut valid = example(&tool.name, &before.0);
        if is_change(tool) {
            valid = at_revision(valid, &before.0["revision"]);
        }
        if ["create_project", "open_project"].contains(&tool.name.as_ref()) {
            valid["discard_changes"] = true.into();
        }
        let mut wrong = vec![];
        for unknown in ["colour", "op"] {
            let mut arguments = valid.clone();
            arguments[unknown] = tool.name.as_ref().into();
            wrong.push(arguments);
        }
        for given in valid.as_object().expect("an object").keys() {
            let mut arguments = valid.clone();
            arguments[given] = json!([{}]);
            wrong.push(arguments);
        }
        for required in tool.input_schema.get("required").and_then(Value::as_array).into_iter().flatten() {
            let mut arguments = valid.clone();
            arguments.as_object_mut().expect("an object").remove(required.as_str().expect("a name")).expect("the example gives every required argument");
            wrong.push(arguments);
        }
        for arguments in wrong {
            let error = failure(&client, &tool.name, &arguments).await;
            assert_eq!((&error["error"], &error["revision"]), (&json!("InvalidInput"), &before.0["revision"]), "{} with {arguments}", tool.name);
            assert_eq!(state(&client).await, before, "{} with {arguments}", tool.name);
        }
    }
}

#[tokio::test]
async fn req_012_a_refused_edit_gives_the_core_reason_and_the_current_revision() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let edit = at_revision(json!({"layer": bottom(&created), "change": {"position": 3}}), &created["revision"]);
    assert_eq!(
        failure(&client, "update_layer", &edit).await,
        json!({"error": "InvalidReference", "message": "position 3 is out of range; use 0 (bottom) to 0 (top)", "revision": created["revision"]}),
        "the shared error JSON"
    );
}

#[tokio::test]
async fn req_017_a_range_is_set_by_frame_id_read_back_and_named_when_it_is_in_the_way() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let first = &first_image(&created)["frames"][0]["id"];
    let second = edit(&client, "add_frame", json!({"after": first})).await["frame_id"].clone();
    let ranges = async || first_image(&project(&client).await)["ranges"].clone();
    edit(&client, "set_range", json!({"name": "walk", "from": first, "to": second})).await;
    assert_eq!(ranges().await, json!([{"name": "walk", "from": first, "to": second}]));
    refused_for(&client, "delete_frame", json!({"frame": first}), "InvalidReference", &["\"walk\""]).await;
    edit(&client, "set_range", json!({"previous_name": "walk", "name": "stand", "from": second, "to": second})).await;
    assert_eq!(ranges().await, json!([{"name": "stand", "from": second, "to": second}]));
    edit(&client, "delete_frame", json!({"frame": first})).await;
    edit(&client, "delete_range", json!({"name": "stand"})).await;
    assert_eq!(ranges().await, json!([]));
}

#[tokio::test]
async fn req_012_only_an_unknown_tool_is_a_protocol_error() {
    let client = connect(&[]).await;
    let error = within(client.call_tool(CallToolRequestParams::new("paint"))).await.expect_err("no such tool");
    assert!(matches!(error, ServiceError::McpError(_)), "a JSON-RPC error: {error:?}");
}

#[tokio::test]
async fn req_016_a_preview_puts_the_image_before_its_description() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let result = call(&client, "preview_image", &json!({"x": 1, "scale": 4})).await;
    assert_eq!((result.is_error, result.content.len()), (Some(false), 2), "an image and a text");
    let image = result.content[0].as_image().expect("the image comes first");
    let png = STANDARD.decode(&image.data).expect("base64");
    assert_eq!((image.mime_type.as_str(), &png[..8], &png[16..24]), ("image/png", &b"\x89PNG\r\n\x1a\n"[..], &[0, 0, 0, 8, 0, 0, 0, 8][..]), "8x8 pixels");
    assert_eq!(text(&result), json!({"revision": created["revision"], "x": 1, "y": 0, "width": 2, "height": 2, "scale": 4}), "what it shows");
}

#[tokio::test]
async fn req_016_a_preview_is_the_same_png_as_in_the_page() {
    let client = connect(&[]).await;
    success(&client, "create_project", &json!({"name": "Test"})).await;
    let added = edit(&client, "add_image", json!({"name": "Image 1", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"]})).await;
    edit(&client, "set_pixels", json!({"layer": added["layer_id"], "x": 1, "y": 0, "rows": ["01"]})).await;
    let result = call(&client, "preview_image", &json!({"scale": 4})).await;
    assert_eq!(result.content[0].as_image().map(|image| image.data.as_str()), Some(PNG_IN_THE_PAGE), "apps/web/src/webmcp/tools.test.ts expects it too");
}

#[tokio::test]
async fn req_016_a_preview_of_every_frame_is_the_same_as_in_the_page() {
    let client = connect(&[]).await;
    success(&client, "create_project", &json!({"name": "Test"})).await;
    let added = edit(&client, "add_image", json!({"name": "Image 1", "width": 2, "height": 1, "palette": ["#00000000", "#334455FF"]})).await;
    let first = &added["frame_id"];
    edit(&client, "set_pixels", json!({"layer": added["layer_id"], "x": 1, "y": 0, "rows": ["01"]})).await;
    let second = edit(&client, "add_frame", json!({"after": first})).await["frame_id"].clone();
    edit(&client, "update_frame", json!({"frame": second, "change": {"duration_ms": 250}})).await;
    let revision = project(&client).await["revision"].clone();
    let result = call(&client, "preview_image", &json!({"frame": "all", "scale": 4})).await;
    assert_eq!(
        result.content[0].as_image().map(|image| image.data.as_str()),
        Some(EVERY_FRAME_IN_THE_PAGE),
        "apps/web/src/webmcp/tools.test.ts expects it too"
    );
    let frames = json!([{"id": first, "position": 0, "at": [0, 0], "duration_ms": 100}, {"id": second, "position": 1, "at": [8, 0], "duration_ms": 250}]);
    assert_eq!(text(&result), json!({"revision": revision, "x": 0, "y": 0, "width": 2, "height": 1, "scale": 4, "frames": frames}), "where each frame is");
}

#[tokio::test]
async fn req_012_the_tool_list_states_what_each_tool_changes_and_stays_small() {
    let client = connect(&[]).await;
    let tools = tools(&client).await;
    let hints = |tool: &Tool| {
        let hints = tool.annotations.clone().unwrap_or_default();
        (tool.name.to_string(), hints.read_only_hint, hints.destructive_hint, hints.open_world_hint)
    };
    let mut expected: Vec<_> = ["get_project", "get_pixels", "get_tiles", "preview_image", "check_console", "get_console"]
        .map(|name| (name.to_owned(), Some(true), None, Some(false)))
        .to_vec();
    let edits = [
        "set_pixels",
        "draw_line",
        "draw_rectangle",
        "flood_fill",
        "copy_region",
        "add_frame",
        "delete_frame",
        "update_frame",
        "set_range",
        "delete_range",
        "add_layer",
        "delete_layer",
        "update_layer",
        "set_color",
        "add_color",
        "delete_color",
        "rename_project",
        "add_image",
        "rename_image",
        "set_tile_size",
        "add_map",
        "rename_map",
        "set_tiles",
        "apply_operations",
        "undo",
        "redo",
        "connect_browser",
    ];
    expected.extend(edits.map(|name| (name.to_owned(), Some(false), Some(false), Some(false))));
    expected.extend(
        ["create_project", "open_project", "save_project", "export_sheet", "export_map", "delete_image", "delete_map"]
            .map(|name| (name.to_owned(), Some(false), Some(true), Some(false))),
    );
    expected.sort();
    let mut listed: Vec<_> = tools.iter().map(hints).collect();
    listed.sort();
    assert_eq!(listed, expected, "names and hints");
    for tool in &tools {
        let bytes = serde_json::to_string(tool).expect("JSON").len();
        assert!(bytes <= CODEX_DEFINITION_BYTES, "{} takes {bytes} bytes", tool.name);
        assert_eq!(tool.input_schema.get("additionalProperties"), Some(&json!(false)), "{} refuses unknown arguments", tool.name);
        for (argument, schema) in tool.input_schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
            assert!(schema["description"].as_str().is_some_and(|text| !text.is_empty()), "{} explains {argument}", tool.name);
            let is_id = match argument.as_str() {
                "frame" => tool.name != "preview_image",
                "image" | "map" | "layer" | "above" | "after" | "id" | "layer_id" | "frame_id" => true,
                "from" | "to" => tool.name == "set_range",
                _ => false,
            };
            assert_eq!(schema.get("format") == Some(&json!("uuid")), is_id, "{} announces a UUID for an ID, {argument}", tool.name);
        }
        let revision_type = tool.input_schema["properties"].get("expected_revision").map(|schema| &schema["type"]);
        assert_eq!(revision_type, is_change(tool).then_some(&json!("string")), "{} takes the revision as the answers write it", tool.name);
        let is_required = tool.input_schema.get("required").and_then(Value::as_array).is_some_and(|names| names.contains(&json!("expected_revision")));
        assert_eq!(is_required, is_change(tool), "{} asks for a revision only to change the project", tool.name);
        let can_discard = tool.input_schema["properties"].get("discard_changes").map(|schema| &schema["type"]);
        let is_discarding = ["create_project", "open_project", "delete_image", "delete_map"].contains(&tool.name.as_ref());
        assert_eq!(can_discard, is_discarding.then_some(&json!("boolean")), "{} can throw away unsaved changes", tool.name);
        let is_undo_step = is_change(tool) && !WITHOUT_UNDO_STEP.contains(&tool.name.as_ref());
        assert_eq!(tool.description.as_ref().is_some_and(|text| text.contains("at most one undo step")), is_undo_step, "{}", tool.name);
    }
}

#[tokio::test]
async fn req_027_the_limits_in_the_descriptions_are_the_ones_that_are_kept() {
    let client = connect(&[]).await;
    let tools = tools(&client).await;
    let create = |field: &str, value: Value| {
        let mut arguments = new_project();
        arguments[field] = value;
        arguments["discard_changes"] = true.into();
        arguments
    };
    let colors = |count: usize| json!(vec!["#00000000"; count]);
    success(&client, "create_project", &json!({"name": "Star"})).await;
    edit(&client, "add_image", json!({"name": "Image 1", "width": 137, "height": 100, "palette": colors(255)})).await;
    let created = project(&client).await;
    let area = |width: u32, height: u32| json!({"layer": bottom(&created), "x": 0, "y": 0, "width": width, "height": height});
    let block = |width: usize, height: usize| json!({"layer": bottom(&created), "x": 0, "y": 0, "rows": vec!["01".repeat(width); height]});
    let rename = |bytes: usize| json!({"layer": bottom(&created), "change": {"name": "a".repeat(bytes)}});
    let range =
        |bytes: usize| json!({"name": "a".repeat(bytes), "from": first_image(&created)["frames"][0]["id"], "to": first_image(&created)["frames"][0]["id"]});
    let color = json!({"image": first_image(&created)["id"], "rgba": "#FFFFFFFF"});
    let rename_image = |bytes: usize| json!({"image": first_image(&created)["id"], "name": "a".repeat(bytes)});
    let add = |field: &str, value: Value| {
        let mut arguments = json!({"name": "Moon", "width": 1, "height": 1, "palette": ["#00000000"]});
        arguments[field] = value;
        arguments
    };
    edit(&client, "set_tile_size", json!({"image": first_image(&created)["id"], "tile_size": [1, 1]})).await;
    let map = edit(&client, "add_map", json!({"name": "World", "width": 137, "height": 100, "tile_size": [1, 1]})).await;
    let tiles_area = |width: u32, height: u32| json!({"layer": map["layer_id"], "x": 0, "y": 0, "width": width, "height": height});
    let tiles_block = |width: u32, height: u32| {
        let mut arguments = tiles_area(width, height);
        arguments["rows"] = json!([[1]]);
        arguments
    };
    let rename_map = |bytes: usize| json!({"map": map["map_id"], "name": "a".repeat(bytes)});
    let add_map = |field: &str, value: Value| {
        let mut arguments = json!({"name": "Sky", "width": 1, "height": 1, "tile_size": [1, 1]});
        arguments[field] = value;
        arguments
    };
    let duration = |duration_ms: u32| json!({"frame": first_image(&created)["frames"][0]["id"], "change": {"duration_ms": duration_ms}});
    let operations = |count: usize| json!({"operations": vec![json!({"op": "rename_project", "name": "Star"}); count]});
    for (tool, limit, within_limit, over_limit) in [
        ("apply_operations", "up to 10000", operations(10_000), operations(10_001)),
        ("preview_image", "at most 1024 pixels on each side", json!({"width": 1, "height": 1, "scale": 1024}), json!({"width": 1, "height": 1, "scale": 1025})),
        ("get_pixels", "at most 10000 pixels", area(100, 100), area(137, 73)),
        ("set_pixels", "up to 10000 pixels", block(100, 100), block(137, 73)),
        ("update_layer", "up to 300 bytes", rename(300), rename(301)),
        ("add_color", "up to 256 colors", color.clone(), color),
        ("update_frame", "1 to 60000", duration(60_000), duration(60_001)),
        ("update_frame", "1 to 60000", duration(1), duration(0)),
        ("set_range", "up to 300 bytes", range(300), range(301)),
        ("add_image", "up to 300 bytes", add("name", "a".repeat(300).into()), add("name", "a".repeat(301).into())),
        ("add_image", "1 to 256 colors", add("palette", colors(256)), add("palette", colors(257))),
        ("add_image", "Width in pixels, 1 to 1024", add("width", 1024.into()), add("width", 1025.into())),
        ("add_image", "Height in pixels, 1 to 1024", add("height", 1024.into()), add("height", 1025.into())),
        ("rename_project", "up to 300 bytes", json!({"name": "a".repeat(300)}), json!({"name": "a".repeat(301)})),
        ("rename_image", "up to 300 bytes", rename_image(300), rename_image(301)),
        ("get_tiles", "at most 10000 tiles", tiles_area(100, 100), tiles_area(137, 73)),
        ("set_tiles", "up to 10000 tiles", tiles_block(100, 100), tiles_block(137, 73)),
        ("rename_map", "up to 300 bytes", rename_map(300), rename_map(301)),
        ("add_map", "up to 300 bytes", add_map("name", "a".repeat(300).into()), add_map("name", "a".repeat(301).into())),
        ("add_map", "Width in tiles, 1 to 1024", add_map("width", 1024.into()), add_map("width", 1025.into())),
        ("add_map", "Height in tiles, 1 to 1024", add_map("height", 1024.into()), add_map("height", 1025.into())),
        (
            "add_map",
            "at most 4096 pixels on each side",
            add_map("tile_size", json!([1024, 1])),
            json!({"name": "Sky", "width": 257, "height": 1, "tile_size": [16, 1]}),
        ),
        ("create_project", "up to 300 bytes", create("name", "a".repeat(300).into()), create("name", "a".repeat(301).into())),
    ] {
        let definition = tools.iter().find(|listed| listed.name == tool).expect("a listed tool");
        assert!(serde_json::to_string(definition).expect("JSON").contains(limit), "{tool} states {limit}");
        for (arguments, is_error) in [(within_limit, false), (over_limit, true)] {
            let revision = project(&client).await["revision"].clone();
            let arguments = if is_change(definition) { at_revision(arguments, &revision) } else { arguments };
            assert_eq!(call(&client, tool, &arguments).await.is_error, Some(is_error), "{tool} keeps {limit}");
        }
    }
}
