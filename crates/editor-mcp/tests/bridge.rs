#![cfg(test)]

#[path = "common/call.rs"]
mod call;
mod common;
#[path = "common/page.rs"]
mod page;

use call::{call, text};
use common::{Client, connect, connect_to, within};
use futures_util::StreamExt;
use page::{DEV_SERVER_ORIGIN, Page, connection_code, next_call, open_page, open_page_from_dev_server, open_page_of_version, send};
use rmcp::model::{CallToolRequestParams, CallToolResult};
use serde_json::{Value, json};
use tokio::{net::TcpStream, process::Command};
use tokio_tungstenite::tungstenite::{Error, Message, http::StatusCode};

const PAGES_ORIGIN: &str = "https://chiyogami.example";
const PNG_BASE64: &str = "iVBORw0KGgo=";

async fn tool_names(client: &Client) -> Vec<String> {
    within(client.list_all_tools()).await.expect("list tools").into_iter().map(|tool| tool.name.into_owned()).collect()
}

async fn call_through(client: &Client, page: &mut Page, answer: impl FnOnce(&Value) -> Value) -> (Value, CallToolResult) {
    let page_side = async {
        let request = next_call(page).await;
        send(page, answer(&request)).await;
        request
    };
    let input = json!({ "scale": 2, "tile_numbers": true });
    let (result, request) = within(async { tokio::join!(call(client, "preview_image", &input), page_side) }).await;
    (request, result)
}

fn assert_page_failed(result: &CallToolResult, reasons: &[&str]) {
    let error = text(result);
    assert_eq!((result.is_error, &error["error"], error.get("revision")), (Some(true), &json!("PageFailed"), None), "{error}");
    for reason in reasons {
        assert!(error["message"].as_str().is_some_and(|message| message.contains(reason)), "{reason} is missing: {error}");
    }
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
    let block = |text: &str| json!({ "type": "text", "text": text });

    for (content, is_error) in [(json!([image, block(r#"{"scale":2}"#)]), false), (json!([block(r#"{"error":"NoProject"}"#)]), true)] {
        let value = json!({ "content": content, "isError": is_error });
        let (request, result) = call_through(&client, &mut page, |request| json!({ "type": "done", "id": request["id"], "value": value })).await;

        assert_eq!((&request["type"], &request["name"]), (&json!("call"), &json!("preview_image")), "the page is asked to call the same tool");
        assert_eq!(request["input"], json!(r#"{"scale":2,"tile_numbers":true}"#), "with the client's input as JSON text");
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

    assert_eq!((&asked["name"], &asked["input"]), (&json!("get_console"), &json!(r#"{"console":"snes"}"#)));
    assert_eq!(result.expect("an answer").content[0].as_text().map(|text| text.text.as_str()), Some("from the page"));
}

#[tokio::test]
async fn req_028_a_page_that_cannot_run_a_tool_or_answers_in_another_form_gives_page_failed() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;

    let (_, failed) = call_through(&client, &mut page, |request| json!({ "type": "failed", "id": request["id"], "error": "no such tool" })).await;
    let (_, other) = call_through(&client, &mut page, |request| json!({ "type": "done", "id": request["id"], "value": { "type": "image" } })).await;

    for (result, reason) in [(failed, "no such tool"), (other, "another form")] {
        assert_page_failed(&result, &[reason, "try again"]);
    }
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

#[tokio::test]
async fn req_014_every_edit_goes_to_the_connected_page_with_its_arguments_as_they_were_written() {
    let client = connect(&[]).await;
    let mut page = open_page_from_dev_server(&client).await;
    let arguments = json!({"layer": "a", "at": [2.0, 1], "note": "\"é\"", "expected_revision": "1-2"});
    let answer = json!({"content": [{"type": "text", "text": r#"{"revision":"1-3"}"#}], "isError": false});
    for tool in ["flood_fill", "rename_project", "delete_image", "apply_operations", "undo", "redo"] {
        let page_side = async {
            let request = next_call(&mut page).await;
            send(&mut page, json!({"type": "done", "id": request["id"], "value": answer})).await;
            request
        };
        let (result, request) = within(async { tokio::join!(call(&client, tool, &arguments), page_side) }).await;
        assert_eq!((request["name"].as_str(), text(&result)), (Some(tool), json!({"revision": "1-3"})));
        let input = request["input"].as_str().expect("JSON text");
        assert!(input.contains("[2.0,1]"), "2.0 is not made 2, which would be accepted: {input}");
        assert_eq!(serde_json::from_str::<Value>(input).expect("JSON"), arguments);
    }
}

#[tokio::test]
async fn req_028_an_edit_that_fails_after_it_was_sent_says_that_it_may_have_been_made() {
    let client = connect(&[]).await;
    for (outcome, reason) in [(Some(json!({"error": "Storage is busy"})), "Storage is busy"), (None, "went away")] {
        let mut page = open_page_from_dev_server(&client).await;
        let page_side = async {
            let request = next_call(&mut page).await;
            match outcome {
                Some(outcome) => send(&mut page, json!({"type": "failed", "id": request["id"], "error": outcome["error"]})).await,
                None => page.close(None).await.expect("the page closes"),
            }
        };
        let arguments = json!({"expected_revision": "1-2"});
        let (result, ()) = within(async { tokio::join!(call(&client, "undo", &arguments), page_side) }).await;
        assert_page_failed(&result, &[reason, "unknown whether", "get_project"]);
    }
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

#[tokio::test]
async fn req_028_a_page_of_another_version_is_refused_at_once() {
    let client = connect(&[]).await;
    let code = connection_code(&client).await;
    for protocol in [None, Some("chiyogami.bridge.1")] {
        assert!(is_forbidden(open_page_of_version(&code, DEV_SERVER_ORIGIN, protocol).await), "{protocol:?}");
    }
}

#[tokio::test]
async fn req_028_a_page_whose_answer_cannot_be_read_is_disconnected_and_gives_page_failed_at_once() {
    let client = connect(&[]).await;
    for answer in [json!({"type": "done", "value": {}}), json!({"type": "finished", "id": 1}), json!("done")] {
        let mut page = open_page_from_dev_server(&client).await;
        let (_, result) = call_through(&client, &mut page, |_| answer.clone()).await;
        assert_page_failed(&result, &["went away", "connect it again"]);
        assert!(!matches!(within(page.next()).await, Some(Ok(Message::Text(_)))), "no more calls come");
    }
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
