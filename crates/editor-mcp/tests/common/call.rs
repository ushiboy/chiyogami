use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::Value;

use crate::common::{Client, within};

pub async fn call(client: &Client, tool: &str, arguments: &Value) -> CallToolResult {
    let arguments = arguments.as_object().expect("an object").clone();
    let result = within(client.call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments))).await.expect("a known tool");
    assert_eq!(result.structured_content, None, "{tool} answers with content alone");
    result
}

pub fn text(result: &CallToolResult) -> Value {
    serde_json::from_str(&result.content.last().and_then(|block| block.as_text()).expect("a text").text).expect("JSON")
}
