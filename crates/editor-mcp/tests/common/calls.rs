use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::{Value, json};

use crate::common::{Client, within};

pub fn new_project() -> Value {
    json!({"name": "Star", "width": 3, "height": 2, "palette": ["#00000000", "#334455FF"]})
}

pub fn first_image(project: &Value) -> &Value {
    &project["images"][0]
}

pub fn bottom(project: &Value) -> &Value {
    &first_image(project)["layers"][0]["id"]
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
    let revision = &success(client, "get_project", &json!({})).await["revision"];
    success(client, tool, &at_revision(arguments, revision)).await
}
