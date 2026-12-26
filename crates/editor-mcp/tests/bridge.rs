#![cfg(test)]

mod common;

use common::{Client, connect, within};
use futures_util::{SinkExt, StreamExt};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

const DEV_SERVER_ORIGIN: &str = "http://localhost:5173";
const PAGES_ORIGIN: &str = "https://chiyogami.example";
const PNG_BASE64: &str = "iVBORw0KGgo=";
type Page = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn connection_code(client: &Client) -> String {
    let result = within(client.call_tool(CallToolRequestParams::new("connect_browser"))).await.expect("call connect_browser");
    result.content[0].as_text().expect("a text result").text.clone()
}

async fn open_page(code: &str, origin: &str) -> Result<Page, tokio_tungstenite::tungstenite::Error> {
    let (port, token) = code.split_once('-').expect("a code of the form port-token");
    let mut request = format!("ws://127.0.0.1:{port}/{token}").into_client_request()?;
    request.headers_mut().insert("Origin", origin.parse().expect("an origin header"));
    within(connect_async(request)).await.map(|(page, _)| page)
}

async fn open_page_from_dev_server(client: &Client) -> Page {
    open_page(&connection_code(client).await, DEV_SERVER_ORIGIN).await.expect("the page connects")
}

async fn tool_names(client: &Client) -> Vec<String> {
    within(client.list_all_tools()).await.expect("list tools").into_iter().map(|tool| tool.name.into_owned()).collect()
}

async fn preview_image(client: &Client) -> CallToolResult {
    within(client.call_tool(CallToolRequestParams::new("preview_image").with_arguments(rmcp::object!({ "scale": 2 })))).await.expect("call preview_image")
}

async fn send(page: &mut Page, message: Value) {
    page.send(Message::text(message.to_string())).await.expect("the page sends");
}

async fn next_call(page: &mut Page) -> Value {
    let message = within(page.next()).await.expect("a message for the page").expect("a readable message");
    serde_json::from_str(message.to_text().expect("a text message")).expect("a JSON message")
}

async fn call_through(client: &Client, page: &mut Page, answer: impl FnOnce(&Value) -> Value) -> (Value, CallToolResult) {
    let page_side = async {
        let request = next_call(page).await;
        send(page, answer(&request)).await;
        request
    };
    let (result, request) = within(async { tokio::join!(preview_image(client), page_side) }).await;
    (request, result)
}

#[tokio::test]
async fn connect_browser_gives_the_same_code_while_the_server_runs() {
    let client = connect(&[]).await;

    assert_eq!(connection_code(&client).await, connection_code(&client).await, "one server waits for one page");
}

#[tokio::test]
async fn the_tool_list_stays_the_same_when_a_page_connects() {
    let client = connect(&[]).await;
    let before = tool_names(&client).await;

    let _page = open_page_from_dev_server(&client).await;

    assert_eq!(tool_names(&client).await, before, "clients that never ask again still see every tool");
}

#[tokio::test]
async fn req_016_a_call_while_a_page_is_connected_returns_the_result_of_the_page_unchanged() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;
    let image = json!({ "type": "image", "mimeType": "image/png", "data": PNG_BASE64 });
    let text = |text: &str| json!({ "type": "text", "text": text });

    for (content, is_error) in [(json!([image, text(r#"{"scale":2}"#)]), false), (json!([text(r#"{"error":"NoProject"}"#)]), true)] {
        let value = json!({ "content": content, "isError": is_error });
        let (request, result) = call_through(&client, &mut page, |request| json!({ "type": "done", "id": request["id"], "value": value })).await;

        assert_eq!((&request["type"], &request["name"]), (&json!("call"), &json!("preview_image")), "the page is asked to call the same tool");
        assert_eq!(request["input"], json!({ "scale": 2 }), "with the client's input");
        assert_eq!(result.is_error, Some(is_error), "the page decides whether it failed");
        assert_eq!(serde_json::to_value(&result.content).expect("JSON"), content, "every block in the page's order");
    }
}

#[tokio::test]
async fn a_page_that_cannot_run_a_tool_or_answers_in_another_form_gives_a_tool_error() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;

    let (_, failed) = call_through(&client, &mut page, |request| json!({ "type": "failed", "id": request["id"], "error": "no such tool" })).await;
    let (_, other) = call_through(&client, &mut page, |request| json!({ "type": "done", "id": request["id"], "value": { "type": "image" } })).await;

    assert_eq!(failed.content[0].as_text().map(|text| text.text.as_str()), Some("no such tool"), "with the page's reason");
    assert_eq!((failed.is_error, other.is_error), (Some(true), Some(true)), "neither is a success");
}

#[tokio::test]
async fn connect_browser_still_answers_in_the_server_while_a_page_is_connected() {
    let client = connect(&[]).await;
    let code = connection_code(&client).await;
    let _page = open_page(&code, DEV_SERVER_ORIGIN).await.expect("the page connects");

    assert_eq!(connection_code(&client).await, code, "the code comes from the server, not the page");
}

#[tokio::test]
async fn after_the_page_closes_calls_run_in_the_server_again() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;

    page.close(None).await.expect("the page closes");

    let own_answer = within(async {
        loop {
            let result = preview_image(&client).await;
            match result.content[0].as_text() {
                Some(text) if text.text.contains("NoProject") => break result,
                _ => tokio::task::yield_now().await,
            }
        }
    })
    .await;
    assert_eq!(own_answer.is_error, Some(true), "the server has no project of its own open");
}

#[tokio::test]
async fn a_page_without_the_token_is_refused() {
    let client = connect(&[]).await;
    let code = connection_code(&client).await;
    let (port, _) = code.split_once('-').expect("a code of the form port-token");

    assert!(open_page(&format!("{port}-guessed"), DEV_SERVER_ORIGIN).await.is_err(), "the token is required");
}

#[tokio::test]
async fn a_page_from_an_origin_not_allowed_is_refused() {
    let client = connect(&[]).await;

    assert!(open_page(&connection_code(&client).await, PAGES_ORIGIN).await.is_err(), "only loopback origins by default");
}

#[tokio::test]
async fn an_origin_given_on_the_command_line_is_allowed() {
    let client = connect(&["--allow-origin", PAGES_ORIGIN]).await;

    assert!(open_page(&connection_code(&client).await, PAGES_ORIGIN).await.is_ok(), "the published page may connect");
}
