use futures_util::{SinkExt, StreamExt};
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

use crate::common::{Client, within};

pub const DEV_SERVER_ORIGIN: &str = "http://localhost:5173";
pub type Page = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub async fn connection_code(client: &Client) -> String {
    let result = within(client.call_tool(CallToolRequestParams::new("connect_browser"))).await.expect("call connect_browser");
    result.content[0].as_text().expect("a text result").text.clone()
}

pub async fn open_page(code: &str, origin: &str) -> Result<Page, tokio_tungstenite::tungstenite::Error> {
    open_page_of_version(code, origin, Some("chiyogami.bridge.2")).await
}

pub async fn open_page_of_version(code: &str, origin: &str, protocol: Option<&str>) -> Result<Page, tokio_tungstenite::tungstenite::Error> {
    let (port, token) = code.split_once('-').expect("a code of the form port-token");
    let mut request = format!("ws://127.0.0.1:{port}/{token}").into_client_request()?;
    request.headers_mut().insert("Origin", origin.parse().expect("an origin header"));
    if let Some(protocol) = protocol {
        request.headers_mut().insert("Sec-WebSocket-Protocol", protocol.parse().expect("a protocol header"));
    }
    let like_a_browser = WebSocketConfig::default().max_frame_size(None).max_message_size(None);
    within(connect_async_with_config(request, Some(like_a_browser), false)).await.map(|(page, _)| page)
}

pub async fn open_page_from_dev_server(client: &Client) -> Page {
    open_page(&connection_code(client).await, DEV_SERVER_ORIGIN).await.expect("the page connects")
}

pub async fn send(page: &mut Page, message: Value) {
    page.send(Message::text(message.to_string())).await.expect("the page sends");
}

pub async fn answer_with_text(page: &mut Page, request: &Value, text: &str, is_error: bool) {
    let value = json!({"content": [{"type": "text", "text": text}], "isError": is_error});
    send(page, json!({"type": "done", "id": request["id"], "value": value})).await;
}

pub async fn next_call(page: &mut Page) -> Value {
    let message = within(page.next()).await.expect("a message for the page").expect("a readable message");
    serde_json::from_str(message.to_text().expect("a text message")).expect("a JSON message")
}
