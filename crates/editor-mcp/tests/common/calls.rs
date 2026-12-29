use std::path::Path;

use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::{Value, json};

use tempfile::TempDir;

use crate::common::{Client, connect, within};

pub fn new_project() -> Value {
    json!({"name": "Star"})
}

pub async fn create_with_image(client: &Client, discard_changes: bool) -> Value {
    let mut create = new_project();
    if discard_changes {
        create["discard_changes"] = true.into();
    }
    success(client, "create_project", &create).await;
    edit(client, "add_image", json!({"name": "Image 1", "width": 3, "height": 2, "palette": ["#00000000", "#334455FF"]})).await;
    project(client).await
}

pub fn first_image(project: &Value) -> &Value {
    &project["images"][0]
}

pub fn bottom(project: &Value) -> &Value {
    &first_image(project)["layers"][0]["id"]
}

pub async fn connect_in(folder: &Path) -> Client {
    connect(&["--dir", folder.to_str().expect("UTF-8")]).await
}

pub async fn folder_and_client() -> (TempDir, Client) {
    let folder = tempfile::tempdir().expect("a temporary directory");
    let client = connect_in(folder.path()).await;
    (folder, client)
}

pub async fn call(client: &Client, tool: &str, arguments: &Value) -> CallToolResult {
    let arguments = arguments.as_object().expect("an object").clone();
    let result = within(client.call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments))).await.expect("a known tool");
    assert_eq!(result.structured_content, None, "{tool} answers with content alone");
    result
}

pub fn text(result: &CallToolResult) -> Value {
    serde_json::from_str(&result.content.last().and_then(|block| block.as_text()).expect("a text").text).expect("JSON")
}

pub async fn success(client: &Client, tool: &str, arguments: &Value) -> Value {
    let result = call(client, tool, arguments).await;
    assert_eq!((result.is_error, result.content.len()), (Some(false), 1), "{tool} succeeds: {result:?}");
    text(&result)
}

pub async fn failure(client: &Client, tool: &str, arguments: &Value) -> Value {
    let result = call(client, tool, arguments).await;
    assert_eq!((result.is_error, result.content.len()), (Some(true), 1), "{tool} is refused: {arguments}");
    let error = text(&result);
    assert!(error["message"].as_str().is_some_and(|message| !message.is_empty()), "{tool} gives a reason: {error}");
    error
}

pub fn at_revision(mut arguments: Value, revision: &Value) -> Value {
    arguments["expected_revision"] = revision.clone();
    arguments
}

pub async fn edit(client: &Client, tool: &str, arguments: Value) -> Value {
    let revision = &project(client).await["revision"];
    success(client, tool, &at_revision(arguments, revision)).await
}

pub async fn project(client: &Client) -> Value {
    success(client, "get_project", &json!({})).await
}

pub async fn refused(client: &Client, tool: &str, mut arguments: Value) -> Value {
    let before = project(client).await;
    if tool != "open_project" {
        arguments = at_revision(arguments, &before["revision"]);
    }
    let error = failure(client, tool, &arguments).await;
    assert_eq!(error["revision"], before["revision"], "{tool} {arguments}: the refusal gives the current revision");
    assert_eq!(project(client).await, before, "{tool} {arguments}: the open project is kept");
    error
}

pub async fn refused_for(client: &Client, tool: &str, arguments: Value, error: &str, reasons: &[&str]) {
    let refusal = refused(client, tool, arguments).await;
    assert_eq!(refusal["error"], error, "{tool}: {refusal}");
    for reason in reasons {
        assert!(refusal["message"].as_str().is_some_and(|message| message.contains(reason)), "{tool}: {reason} is missing: {refusal}");
    }
}
