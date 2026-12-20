#![cfg(test)]

use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, CallToolResult},
    object,
    service::RunningService,
    transport::TokioChildProcess,
};
use std::time::Duration;

use tokio::{process::Command, time::timeout};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);

async fn connect() -> RunningService<RoleClient, ()> {
    let transport = TokioChildProcess::new(Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp"))).expect("spawn the server");
    within(().serve(transport)).await.expect("initialize over stdio")
}

async fn render_cel(client: &RunningService<RoleClient, ()>, pixels: &[u8]) -> CallToolResult {
    let arguments = object!({ "pixels": pixels, "palette": [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff]] });
    within(client.call_tool(CallToolRequestParams::new("render_cel").with_arguments(arguments))).await.expect("call render_cel")
}

async fn within<T>(step: impl Future<Output = T>) -> T {
    timeout(RESPONSE_TIMEOUT, step).await.expect("the server answers within the timeout")
}

fn text_of(result: &CallToolResult) -> &str {
    &result.content[0].as_text().expect("a text result").text
}

#[tokio::test]
async fn the_server_introduces_itself_as_chiyogami() {
    let client = connect().await;

    let info = client.peer_info().expect("the server answered initialize");

    assert_eq!(info.server_info.as_ref().map(|server| server.name.as_str()), Some("chiyogami"), "the server names itself, not the SDK");
}

#[tokio::test]
async fn a_client_over_stdio_finds_the_render_cel_tool() {
    let client = connect().await;

    let tools = within(client.list_all_tools()).await.expect("list tools");

    assert!(tools.iter().any(|tool| tool.name == "render_cel"), "render_cel is listed: {tools:?}");
}

#[tokio::test]
async fn render_cel_returns_the_rgba_the_core_makes() {
    let client = connect().await;

    let result = render_cel(&client, &[1, 0]).await;

    assert_eq!(result.is_error, Some(false), "the call succeeds");
    assert_eq!(text_of(&result), "[51,68,85,255,0,0,0,0]", "the RGBA bytes come back as a JSON array");
}

#[tokio::test]
async fn render_cel_reports_an_index_outside_the_palette_as_a_tool_error() {
    let client = connect().await;

    let result = render_cel(&client, &[2]).await;

    assert_eq!(result.is_error, Some(true), "the call is refused: {result:?}");
}
