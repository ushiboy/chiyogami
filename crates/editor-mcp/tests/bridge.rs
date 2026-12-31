#![cfg(test)]

mod common;
#[path = "common/page.rs"]
mod page;

use common::{Client, connect, connect_to, within};
use futures_util::StreamExt;
use page::{DEV_SERVER_ORIGIN, Page, connection_code, next_call, open_page, open_page_from_dev_server, send};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::{Value, json};
use tokio::{net::TcpStream, process::Command};
use tokio_tungstenite::tungstenite::{Error, http::StatusCode};

const PAGES_ORIGIN: &str = "https://chiyogami.example";
const PNG_BASE64: &str = "iVBORw0KGgo=";
async fn tool_names(client: &Client) -> Vec<String> {
    within(client.list_all_tools()).await.expect("list tools").into_iter().map(|tool| tool.name.into_owned()).collect()
}

async fn preview_image(client: &Client) -> CallToolResult {
    within(client.call_tool(CallToolRequestParams::new("preview_image").with_arguments(rmcp::object!({ "scale": 2 })))).await.expect("call preview_image")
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
async fn req_022_the_limits_of_a_console_come_from_the_page_while_one_is_connected() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;
    let page_side = async {
        let request = next_call(&mut page).await;
        let content = json!([{ "type": "text", "text": "from the page" }]);
        send(&mut page, json!({ "type": "done", "id": request["id"], "value": { "content": content, "isError": false } })).await;
        request
    };

    let request = CallToolRequestParams::new("get_console").with_arguments(rmcp::object!({ "console": "snes" }));
    let (result, asked) = within(async { tokio::join!(client.call_tool(request), page_side) }).await;

    assert_eq!((&asked["name"], &asked["input"]), (&json!("get_console"), &json!({ "console": "snes" })));
    assert_eq!(result.expect("an answer").content[0].as_text().map(|text| text.text.as_str()), Some("from the page"));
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
async fn req_028_a_page_that_gives_way_to_another_one_is_disconnected() {
    let client = connect(&[]).await;
    let mut first = open_page_from_dev_server(&client).await;
    let mut second = open_page_from_dev_server(&client).await;

    assert!(!matches!(within(first.next()).await, Some(Ok(_))), "it is told that no more calls come");
    let (request, _) = call_through(&client, &mut second, |request| json!({ "type": "failed", "id": request["id"], "error": "busy" })).await;
    assert_eq!(request["name"], "preview_image", "calls keep going to the new page");
}

fn is_forbidden(refusal: Result<Page, Error>) -> bool {
    matches!(refusal, Err(Error::Http(response)) if response.status() == StatusCode::FORBIDDEN)
}

#[tokio::test]
async fn a_page_without_the_token_is_refused() {
    let (client, other) = (connect(&[]).await, connect(&[]).await);
    let (code, other_code) = (connection_code(&client).await, connection_code(&other).await);
    let ((port, token), (_, other_token)) = (code.split_once('-').expect("port-token"), other_code.split_once('-').expect("port-token"));

    assert_ne!(token, other_token, "every server has its own token");
    for wrong in ["guessed", "", other_token] {
        assert!(is_forbidden(open_page(&format!("{port}-{wrong}"), DEV_SERVER_ORIGIN).await), "{wrong:?} is not the token");
    }
}

#[tokio::test]
async fn a_page_from_an_origin_not_allowed_is_refused() {
    for (arguments, origin) in [(&[][..], PAGES_ORIGIN), (&["--allow-origin", PAGES_ORIGIN], "https://chiyogami.example.evil")] {
        let client = connect(arguments).await;

        assert!(is_forbidden(open_page(&connection_code(&client).await, origin).await), "{origin} with {arguments:?}");
    }
}

#[tokio::test]
async fn an_origin_given_on_the_command_line_is_allowed() {
    let client = connect(&["--allow-origin", PAGES_ORIGIN]).await;

    assert!(open_page(&connection_code(&client).await, PAGES_ORIGIN).await.is_ok(), "the published page may connect");
}

#[cfg(unix)]
#[tokio::test]
async fn a_page_can_connect_after_the_server_ran_out_of_file_descriptors() {
    let mut command = Command::new("sh");
    command.args(["-c", r#"ulimit -n 24; exec "$0""#, env!("CARGO_BIN_EXE_chiyogami-mcp")]);
    let client = connect_to(command).await;
    let code = connection_code(&client).await;
    let (port, _) = code.split_once('-').expect("port-token");
    let mut waiting = vec![];
    for _ in 0..40 {
        waiting.push(TcpStream::connect(format!("127.0.0.1:{port}")).await.expect("the system accepts for the server"));
    }
    connection_code(&client).await;
    drop(waiting);

    assert!(open_page(&code, DEV_SERVER_ORIGIN).await.is_ok(), "the server still waits for the page");
}
