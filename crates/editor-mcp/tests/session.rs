#![cfg(test)]

mod common;

use base64::{Engine, engine::general_purpose::STANDARD};
use common::{Client, connect, within};
use rmcp::{
    ServiceError,
    model::{CallToolRequestParams, CallToolResult, Tool},
};
use serde_json::{Value, json};

const CODEX_DEFINITION_BYTES: usize = 5_000;
const WITHOUT_PROJECT: [&str; 3] = ["connect_browser", "create_project", "preview_cel"];

fn new_project() -> Value {
    json!({"name": "Star", "width": 3, "height": 2, "palette": ["#00000000", "#334455FF"]})
}

fn example(tool: &str) -> Value {
    match tool {
        "get_project" | "undo" | "redo" | "connect_browser" => json!({}),
        "get_pixels" => json!({"layer": "layer-1", "x": 0, "y": 0, "width": 3, "height": 2}),
        "preview_image" => json!({"scale": 2}),
        "create_project" => new_project(),
        "set_pixels" => json!({"layer": "layer-1", "x": 1, "y": 0, "rows": ["01..", "..01"]}),
        "draw_line" => json!({"layer": "layer-1", "from": [0, 1], "to": [2, 1], "color": 1}),
        "draw_rectangle" => json!({"layer": "layer-1", "from": [0, 0], "to": [2, 1], "color": 1}),
        "flood_fill" => json!({"layer": "layer-1", "at": [2, 1], "color": 1}),
        "copy_region" => json!({"layer": "layer-1", "x": 0, "y": 0, "width": 1, "height": 1, "to": [2, 1]}),
        "add_layer" => json!({"above": "layer-1"}),
        "delete_layer" => json!({"layer": "layer-2"}),
        "update_layer" => json!({"layer": "layer-1", "change": {"name": "Sky"}}),
        "set_color" => json!({"index": 1, "rgba": "#FF0000FF"}),
        "add_color" => json!({"rgba": "#FF0000FF"}),
        _ => panic!("give an example of the arguments of {tool}, so that it is checked too"),
    }
}

async fn call(client: &Client, tool: &str, arguments: &Value) -> CallToolResult {
    let arguments = arguments.as_object().expect("an object").clone();
    let result = within(client.call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments))).await.expect("a known tool");
    assert_eq!(result.structured_content, None, "{tool} answers with content alone");
    result
}

fn text(result: &CallToolResult) -> Value {
    serde_json::from_str(&result.content.last().and_then(|block| block.as_text()).expect("a text").text).expect("JSON")
}

async fn success(client: &Client, tool: &str, arguments: &Value) -> Value {
    let result = call(client, tool, arguments).await;
    assert_eq!((result.is_error, result.content.len()), (Some(false), 1), "{tool} succeeds: {result:?}");
    text(&result)
}

async fn failure(client: &Client, tool: &str, arguments: &Value) -> Value {
    let result = call(client, tool, arguments).await;
    assert_eq!((result.is_error, result.content.len()), (Some(true), 1), "{tool} is refused: {arguments}");
    let error = text(&result);
    assert!(error["message"].as_str().is_some_and(|message| !message.is_empty()), "{tool} gives a reason: {error}");
    error
}

fn at_revision(mut arguments: Value, revision: &Value) -> Value {
    arguments["expected_revision"] = revision.clone();
    arguments
}

async fn edit(client: &Client, tool: &str, arguments: Value) -> Value {
    let revision = &success(client, "get_project", &json!({})).await["revision"];
    success(client, tool, &at_revision(arguments, revision)).await
}

async fn state(client: &Client) -> (Value, Value) {
    (success(client, "get_project", &json!({})).await, success(client, "get_pixels", &example("get_pixels")).await)
}

async fn project_with_undo_and_redo(client: &Client) -> (Value, Value) {
    let mut create = new_project();
    create["discard_changes"] = true.into();
    success(client, "create_project", &create).await;
    edit(client, "add_layer", example("add_layer")).await;
    edit(client, "draw_line", json!({"layer": "layer-1", "from": [0, 0], "to": [0, 0], "color": 1})).await;
    edit(client, "draw_line", json!({"layer": "layer-1", "from": [1, 1], "to": [1, 1], "color": 1})).await;
    edit(client, "undo", json!({})).await;
    let state = state(client).await;
    assert_eq!((&state.0["can_undo"], &state.0["can_redo"]), (&json!(true), &json!(true)), "both directions are possible");
    state
}

async fn tools(client: &Client) -> Vec<Tool> {
    within(client.list_all_tools()).await.expect("list tools")
}

fn is_change(tool: &Tool) -> bool {
    !WITHOUT_PROJECT.contains(&tool.name.as_ref()) && tool.annotations.as_ref().and_then(|hints| hints.read_only_hint) != Some(true)
}

#[tokio::test]
async fn req_012_a_client_creates_draws_undoes_and_reads_back_a_project() {
    let client = connect(&[]).await;
    let created = success(&client, "create_project", &new_project()).await;
    assert_eq!(
        json!([created["name"], created["width"], created["height"], created["palette"], created["next_layer_id"]]),
        json!(["Star", 3, 2, ["#00000000", "#334455FF"], "layer-2"]),
        "the new project"
    );
    assert_eq!(json!([created["can_undo"], created["can_redo"], created["unsaved_changes"]]), json!([false, false, false]), "nothing is drawn yet");
    let revision = created["revision"].as_str().expect("a revision");

    let drawn = success(&client, "set_pixels", &at_revision(json!({"layer": "layer-1", "x": 0, "y": 0, "rows": ["010101", "00..01"]}), &json!(revision))).await;
    assert_eq!(json!([drawn["can_undo"], drawn["can_redo"]]), json!([true, false]), "the edit can be undone");
    assert_ne!(drawn["revision"], created["revision"], "the revision moves on");
    let rows = async || success(&client, "get_pixels", &example("get_pixels")).await["rows"].clone();
    assert_eq!(rows().await, json!(["010101", "000001"]), "every pixel of the call");

    let undone = success(&client, "undo", &json!({"expected_revision": drawn["revision"]})).await;
    assert_eq!((rows().await, &undone["can_undo"]), (json!(["000000", "000000"]), &json!(false)), "one undo takes the whole call back");
    success(&client, "redo", &json!({"expected_revision": undone["revision"]})).await;
    assert_eq!(rows().await, json!(["010101", "000001"]), "redo brings it back");
    assert_eq!(success(&client, "get_project", &json!({})).await["unsaved_changes"], true, "the project was edited");
}

#[tokio::test]
async fn req_012_added_layers_and_colors_are_named_in_the_answer() {
    let client = connect(&[]).await;
    success(&client, "create_project", &new_project()).await;
    let layer = edit(&client, "add_layer", json!({"above": "layer-1"})).await;
    let color = edit(&client, "add_color", json!({"rgba": "#FF0000FF"})).await;
    assert_eq!((&layer["layer_id"], &color["color_index"]), (&json!("layer-2"), &json!(2)), "ready to be used in the next call");
    let filled = edit(&client, "flood_fill", json!({"layer": layer["layer_id"], "at": [0, 0], "color": color["color_index"]})).await;
    assert_eq!((filled.get("layer_id"), filled.get("color_index")), (None, None), "other edits add nothing");
}

#[tokio::test]
async fn req_028_every_changing_tool_refuses_revisions_that_are_not_the_current_one() {
    let client = connect(&[]).await;
    let changes: Vec<_> = tools(&client).await.into_iter().filter(is_change).collect();
    assert_eq!(changes.len(), 12, "ten edits, undo and redo");
    for tool in changes {
        let name = tool.name.as_ref();
        let other_session = project_with_undo_and_redo(&client).await.0["revision"].clone();
        let before = project_with_undo_and_redo(&client).await;
        let current = &before.0["revision"];
        let number = |revision: &Value| revision.as_str().and_then(|text| text.split_once('-')).expect("session-number").1.to_owned();
        assert_eq!(number(&other_session), number(current), "both sessions are at the same number");
        let earlier = json!(current.as_str().expect("a revision").replace("-4", "-3"));
        assert_ne!(&earlier, current, "an earlier revision");
        for stale in [&earlier, &other_session, &json!("4"), &json!("")] {
            let error = failure(&client, name, &at_revision(example(name), stale)).await;
            assert_eq!((&error["error"], &error["revision"]), (&json!("RevisionConflict"), current), "{name} at {stale}");
            assert_eq!(state(&client).await, before, "{name} at {stale} changes nothing");
        }
        for absent in [example(name), at_revision(example(name), &json!(4)), at_revision(example(name), &Value::Null)] {
            let error = failure(&client, name, &absent).await;
            assert_eq!(error["error"], "InvalidInput", "{name} needs a revision: {error}");
            assert!(error["message"].as_str().is_some_and(|message| message.contains("expected_revision")), "the argument is named: {error}");
            assert_eq!(state(&client).await, before, "{name} without a revision changes nothing");
        }
        let accepted = success(&client, name, &at_revision(example(name), current)).await;
        assert_ne!(&accepted["revision"], current, "{name} works at the current revision");
    }
}

#[tokio::test]
async fn req_028_of_two_edits_sent_with_one_revision_only_one_is_made() {
    let client = connect(&[]).await;
    let created = success(&client, "create_project", &new_project()).await;
    let edit = at_revision(json!({"layer": "layer-1", "at": [0, 0], "color": 1}), &created["revision"]);
    let (first, second) = tokio::join!(call(&client, "flood_fill", &edit), call(&client, "flood_fill", &edit));
    let mut refused = [first.is_error, second.is_error];
    refused.sort();
    assert_eq!(refused, [Some(false), Some(true)], "the later one is refused");
}

#[tokio::test]
async fn req_012_every_project_tool_says_when_no_project_is_open() {
    let client = connect(&[]).await;
    let tools: Vec<_> = tools(&client).await.into_iter().filter(|tool| !WITHOUT_PROJECT.contains(&tool.name.as_ref())).collect();
    assert_eq!(tools.len(), 15, "three reads, ten edits, undo and redo");
    for tool in &tools {
        let mut arguments = example(&tool.name);
        if is_change(tool) {
            arguments = at_revision(arguments, &json!("00000000-0"));
        }
        let error = failure(&client, &tool.name, &arguments).await;
        assert_eq!((&error["error"], error.get("revision")), (&json!("NoProject"), None), "{}", tool.name);
    }
}

#[tokio::test]
async fn req_028_creating_a_project_keeps_unsaved_changes_unless_told_to_discard_them() {
    let client = connect(&[]).await;
    success(&client, "create_project", &new_project()).await;
    let create = |name: &str, width: u32, discard: Option<bool>| {
        let mut arguments = new_project();
        arguments["name"] = name.into();
        arguments["width"] = width.into();
        if let Some(discard) = discard {
            arguments["discard_changes"] = discard.into();
        }
        arguments
    };
    let replaced = success(&client, "create_project", &create("Second", 3, None)).await;
    assert_eq!(replaced["name"], "Second", "an untouched project is replaced");
    edit(&client, "flood_fill", example("flood_fill")).await;
    let before = state(&client).await;
    for discard in [None, Some(false)] {
        let error = failure(&client, "create_project", &create("Third", 3, discard)).await;
        assert_eq!((&error["error"], &error["revision"]), (&json!("UnsavedChanges"), &before.0["revision"]), "the drawing would be lost");
        assert!(error["message"].as_str().is_some_and(|message| message.contains("discard_changes")), "the way out: {error}");
    }
    let error = failure(&client, "create_project", &create("Third", 0, Some(true))).await;
    assert_eq!(error["error"], "InvalidDimensions", "an impossible size");
    assert_eq!(state(&client).await, before, "every refusal keeps the open project");
    let created = success(&client, "create_project", &create("Third", 3, Some(true))).await;
    assert_eq!(json!([created["name"], created["unsaved_changes"], created["can_undo"]]), json!(["Third", false, false]), "a fresh project");
}

#[tokio::test]
async fn req_012_arguments_that_do_not_match_the_definition_change_nothing() {
    let client = connect(&[]).await;
    let before = project_with_undo_and_redo(&client).await;
    for tool in tools(&client).await.iter().filter(|tool| tool.name != "preview_cel") {
        let mut valid = example(&tool.name);
        if is_change(tool) {
            valid = at_revision(valid, &before.0["revision"]);
        }
        if tool.name == "create_project" {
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
    let created = success(&client, "create_project", &new_project()).await;
    let edit = at_revision(json!({"layer": "layer-1", "change": {"position": 3}}), &created["revision"]);
    assert_eq!(
        failure(&client, "update_layer", &edit).await,
        json!({"error": "InvalidReference", "message": "position 3 is out of range; use 0 (bottom) to 0 (top)", "revision": created["revision"]}),
        "the shared error JSON"
    );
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
    let created = success(&client, "create_project", &new_project()).await;
    let result = call(&client, "preview_image", &json!({"x": 1, "scale": 4})).await;
    assert_eq!((result.is_error, result.content.len()), (Some(false), 2), "an image and a text");
    let image = result.content[0].as_image().expect("the image comes first");
    let png = STANDARD.decode(&image.data).expect("base64");
    assert_eq!((image.mime_type.as_str(), &png[..8], &png[16..24]), ("image/png", &b"\x89PNG\r\n\x1a\n"[..], &[0, 0, 0, 8, 0, 0, 0, 8][..]), "8x8 pixels");
    assert_eq!(text(&result), json!({"revision": created["revision"], "x": 1, "y": 0, "width": 2, "height": 2, "scale": 4}), "what it shows");
}

#[tokio::test]
async fn req_012_the_tool_list_states_what_each_tool_changes_and_stays_small() {
    let client = connect(&[]).await;
    let tools = tools(&client).await;
    let hints = |tool: &Tool| {
        let hints = tool.annotations.clone().unwrap_or_default();
        (tool.name.to_string(), hints.read_only_hint, hints.destructive_hint, hints.open_world_hint)
    };
    let mut expected: Vec<_> = ["get_project", "get_pixels", "preview_image"].map(|name| (name.to_owned(), Some(true), None, Some(false))).to_vec();
    let edits = [
        "set_pixels",
        "draw_line",
        "draw_rectangle",
        "flood_fill",
        "copy_region",
        "add_layer",
        "delete_layer",
        "update_layer",
        "set_color",
        "add_color",
        "undo",
        "redo",
        "connect_browser",
    ];
    expected.extend(edits.map(|name| (name.to_owned(), Some(false), Some(false), Some(false))));
    expected.push(("create_project".to_owned(), Some(false), Some(true), Some(false)));
    expected.sort();
    let mut listed: Vec<_> = tools.iter().filter(|tool| tool.name != "preview_cel").map(hints).collect();
    listed.sort();
    assert_eq!(listed, expected, "names and hints");
    for tool in &tools {
        let bytes = serde_json::to_string(tool).expect("JSON").len();
        assert!(bytes <= CODEX_DEFINITION_BYTES, "{} takes {bytes} bytes", tool.name);
        if tool.name == "preview_cel" {
            continue;
        }
        assert_eq!(tool.input_schema.get("additionalProperties"), Some(&json!(false)), "{} refuses unknown arguments", tool.name);
        for (argument, schema) in tool.input_schema.get("properties").and_then(Value::as_object).into_iter().flatten() {
            assert!(schema["description"].as_str().is_some_and(|text| !text.is_empty()), "{} explains {argument}", tool.name);
        }
        let is_required = tool.input_schema.get("required").and_then(Value::as_array).is_some_and(|names| names.contains(&json!("expected_revision")));
        assert_eq!(is_required, is_change(tool), "{} asks for a revision only to change the project", tool.name);
    }
}
