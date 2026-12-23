#![cfg(test)]

mod common;

use base64::{Engine, engine::general_purpose::STANDARD};
use common::{Client, connect, within};
use rmcp::{
    model::{CallToolRequestParams, CallToolResult},
    object,
};

const PALETTE: [[u8; 4]; 2] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff]];

async fn preview_cel(client: &Client, width: u32, pixels: &[u8]) -> CallToolResult {
    let arguments = object!({ "width": width, "pixels": pixels, "palette": PALETTE });
    within(client.call_tool(CallToolRequestParams::new("preview_cel").with_arguments(arguments))).await.expect("call preview_cel")
}

#[tokio::test]
async fn the_server_introduces_itself_as_chiyogami() {
    let client = connect(&[]).await;

    let info = client.peer_info().expect("the server answered initialize");

    assert_eq!(info.server_info.as_ref().map(|server| server.name.as_str()), Some("chiyogami"), "the server names itself, not the SDK");
}

#[tokio::test]
async fn a_client_over_stdio_finds_the_preview_cel_tool() {
    let client = connect(&[]).await;

    let tools = within(client.list_all_tools()).await.expect("list tools");

    assert!(tools.iter().any(|tool| tool.name == "preview_cel"), "preview_cel is listed: {tools:?}");
}

#[tokio::test]
async fn preview_cel_returns_the_png_the_core_makes_as_image_content() {
    let client = connect(&[]).await;

    let result = preview_cel(&client, 2, &[1, 0, 0, 1]).await;

    assert_eq!(result.is_error, Some(false), "the call succeeds");
    let image = result.content[0].as_image().expect("an image result");
    assert_eq!(image.mime_type, "image/png", "the image is a PNG");
    assert_eq!(
        STANDARD.decode(&image.data).expect("base64 data"),
        editor_core::cel_to_png(2, &[1, 0, 0, 1], &PALETTE).expect("the core encodes the cel"),
        "the bytes are the core's PNG",
    );
}

#[tokio::test]
async fn preview_cel_reports_a_cel_it_cannot_draw_as_a_tool_error() {
    let client = connect(&[]).await;

    let result = preview_cel(&client, 2, &[2, 0]).await;

    assert_eq!(result.is_error, Some(true), "the call is refused: {result:?}");
}
