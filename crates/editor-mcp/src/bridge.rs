use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use editor_core::Project;
use futures_util::{SinkExt, StreamExt};
use rmcp::model::{CallToolResult, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream, accept_hdr_async_with_config,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::{HeaderValue, StatusCode, header::SEC_WEBSOCKET_PROTOCOL},
        protocol::WebSocketConfig,
    },
};

const PROTOCOL: &str = "chiyogami.bridge.2";
const PAGE_ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
const MAX_ESCAPED_BYTES_PER_BYTE: usize = 2;
const MAX_ENVELOPE_BYTES: usize = 64 * 1024;
const MAX_MESSAGE_BYTES: usize = MAX_ESCAPED_BYTES_PER_BYTE * Project::MAX_JSON_BYTES + MAX_ENVELOPE_BYTES;
const LOOPBACK_ORIGIN_PREFIXES: [&str; 2] = ["http://localhost:", "http://127.0.0.1:"];

pub struct Bridge {
    code: String,
    page: Arc<Mutex<Option<Page>>>,
    next_call_id: AtomicU64,
}

type Answer = oneshot::Sender<Result<Value, String>>;

struct Page {
    calls: mpsc::UnboundedSender<String>,
    answers: HashMap<u64, Answer>,
    _ends_connection_when_dropped: oneshot::Sender<Infallible>,
}

struct Doorway {
    token: String,
    allowed_origins: Vec<String>,
    page: Arc<Mutex<Option<Page>>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum FromPage {
    Done { id: u64, value: Value },
    Failed { id: u64, error: String },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ToPage<'a> {
    Call { id: u64, name: &'a str, input: String },
}

impl Bridge {
    /// Waits on a free loopback port for one chiyogami page at a time.
    /// A page must send the token of [`Bridge::code`], ask for the same version of the messages, and come from a loopback origin or one of `allowed_origins`.
    pub async fn open(allowed_origins: Vec<String>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let token = format!("{:016x}{:016x}", random_u64()?, random_u64()?);
        let code = format!("{}-{token}", listener.local_addr()?.port());
        let page = Arc::new(Mutex::new(None));
        let doorway = Arc::new(Doorway { token, allowed_origins, page: Arc::clone(&page) });
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => drop(tokio::spawn(Arc::clone(&doorway).serve(stream))),
                    Err(_) => sleep(ACCEPT_RETRY_DELAY).await,
                }
            }
        });
        Ok(Self { code, page, next_call_id: AtomicU64::new(1) })
    }

    /// The code a person pastes into the page: the port, a hyphen, and the token.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn has_page(&self) -> bool {
        self.page.lock().is_ok_and(|page| page.is_some())
    }

    /// Sends the tool `name` to the connected page at once, and gives its answer or why there is none.
    /// A page that does not answer in time is disconnected, which tells it to give up what it has not done yet.
    pub fn call(&self, name: &str, input: &JsonObject) -> impl Future<Output = Result<CallToolResult, String>> + use<> {
        let connection = Arc::clone(&self.page);
        let id = self.next_call_id.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.send(id, name, input, answer);
        async move {
            match timeout(PAGE_ANSWER_TIMEOUT, answered).await {
                Ok(Ok(answer)) => serde_json::from_value(answer?).map_err(|error| format!("the page answered in another form: {error}")),
                Ok(Err(_)) => Err("the page went away before it answered".into()),
                Err(_) => {
                    disconnect(&connection, id);
                    Err(format!("the page did not answer in {} seconds", PAGE_ANSWER_TIMEOUT.as_secs()))
                }
            }
        }
    }

    fn send(&self, id: u64, name: &str, input: &JsonObject, answer: Answer) -> Option<()> {
        let input = serde_json::to_string(input).ok()?;
        let request = serde_json::to_string(&ToPage::Call { id, name, input }).ok()?;
        let mut page = self.page.lock().ok()?;
        let page = page.as_mut()?;
        page.answers.insert(id, answer);
        page.calls.send(request).ok()
    }
}

impl Doorway {
    async fn serve(self: Arc<Self>, stream: TcpStream) {
        let (calls, mut pending_calls) = mpsc::unbounded_channel();
        let (_ends_connection_when_dropped, replaced) = oneshot::channel();
        let page = Page { calls, answers: HashMap::new(), _ends_connection_when_dropped };
        let admit = |request: &Request, response: Response| self.admit(request, response, page);
        let limits = WebSocketConfig::default().max_frame_size(Some(MAX_MESSAGE_BYTES)).max_message_size(Some(MAX_MESSAGE_BYTES));
        if let Ok(socket) = accept_hdr_async_with_config(stream, admit, Some(limits)).await {
            tokio::select! {
                biased;
                _ = replaced => {}
                () = self.exchange(socket, &mut pending_calls) => {}
            }
        }
        let is_replaced = pending_calls.is_closed();
        if !is_replaced && let Ok(mut page) = self.page.lock() {
            *page = None;
        }
    }

    async fn exchange(&self, socket: WebSocketStream<TcpStream>, pending_calls: &mut mpsc::UnboundedReceiver<String>) {
        let (mut outgoing, mut incoming) = socket.split();
        loop {
            tokio::select! {
                biased;
                Some(request) = pending_calls.recv() => {
                    if outgoing.send(Message::text(request)).await.is_err() {
                        break;
                    }
                }
                message = incoming.next() => match message {
                    Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                        Ok(answer) => self.receive(answer),
                        Err(_) => break,
                    },
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                },
            }
        }
    }

    fn admit(&self, request: &Request, mut response: Response, admitted: Page) -> Result<Response, ErrorResponse> {
        let origin = request.headers().get("Origin").and_then(|origin| origin.to_str().ok()).unwrap_or_default();
        let is_same_version = request.headers().get(SEC_WEBSOCKET_PROTOCOL).is_some_and(|asked| asked == PROTOCOL);
        let is_allowed_origin =
            LOOPBACK_ORIGIN_PREFIXES.iter().any(|prefix| origin.starts_with(prefix)) || self.allowed_origins.iter().any(|allowed| allowed == origin);
        let has_token = request.uri().path().strip_prefix('/') == Some(self.token.as_str());
        if is_allowed_origin
            && has_token
            && is_same_version
            && let Ok(mut page) = self.page.lock()
        {
            *page = Some(admitted);
            response.headers_mut().insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(PROTOCOL));
            return Ok(response);
        }
        let mut refusal = ErrorResponse::new(None);
        *refusal.status_mut() = StatusCode::FORBIDDEN;
        Err(refusal)
    }

    fn receive(&self, message: FromPage) {
        let (id, outcome) = match message {
            FromPage::Done { id, value } => (id, Ok(value)),
            FromPage::Failed { id, error } => (id, Err(error)),
        };
        if let Some(answer) = take_answer(&self.page, id) {
            let _ = answer.send(outcome);
        }
    }
}

fn take_answer(page: &Mutex<Option<Page>>, id: u64) -> Option<Answer> {
    page.lock().ok()?.as_mut()?.answers.remove(&id)
}

fn disconnect(page: &Mutex<Option<Page>>, unanswered: u64) {
    if let Ok(mut page) = page.lock() {
        page.take_if(|page| page.answers.contains_key(&unanswered));
    }
}

fn random_u64() -> std::io::Result<u64> {
    getrandom::u64().map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio_tungstenite::{MaybeTlsStream, connect_async, tungstenite::client::IntoClientRequest};

    type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

    async fn connect(bridge: &Bridge) -> Socket {
        let (port, token) = bridge.code().split_once('-').expect("port-token");
        let mut request = format!("ws://127.0.0.1:{port}/{token}").into_client_request().expect("a request");
        request.headers_mut().insert("Origin", "http://localhost:5173".parse().expect("an origin"));
        request.headers_mut().insert("Sec-WebSocket-Protocol", "chiyogami.bridge.2".parse().expect("a protocol"));
        connect_async(request).await.expect("the page connects").0
    }

    async fn next_call(page: &mut Socket) -> Option<Value> {
        let message = page.next().await?.ok()?;
        serde_json::from_str(message.to_text().ok()?).ok()
    }

    #[tokio::test]
    async fn req_028_a_page_that_does_not_answer_in_time_is_disconnected_so_that_it_does_nothing_later() {
        let bridge = Bridge::open(vec![]).await.expect("a free port");
        let mut late = connect(&bridge).await;
        let input = JsonObject::new();

        tokio::time::pause();
        let asked = tokio::time::Instant::now();
        let unanswered = bridge.call("replace_project", &input);
        let waiting = async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            bridge.call("rename_project", &input).await
        };
        let (unanswered, waiting) = tokio::join!(unanswered, waiting);
        let waited_ms = asked.elapsed().as_millis();
        assert!((30_000..30_100).contains(&waited_ms), "after 30 seconds, before the client gives up on the server: {waited_ms}");
        assert!(!bridge.has_page(), "no more calls go to it");
        tokio::time::resume();
        assert_eq!(unanswered.err().as_deref(), Some("the page did not answer in 30 seconds"), "it gives up");
        assert_eq!(waiting.err().as_deref(), Some("the page went away before it answered"), "the calls after it end with the connection");
        for name in ["replace_project", "rename_project"] {
            assert_eq!(next_call(&mut late).await.expect("a call")["name"], name, "in order");
        }
        assert_eq!(next_call(&mut late).await, None, "the page is told that the connection ended");

        let mut page = connect(&bridge).await;
        let page_side = async {
            let call = next_call(&mut page).await.expect("a call");
            let value = json!({"content": [{"type": "text", "text": "in time"}], "isError": false});
            page.send(Message::text(json!({"type": "done", "id": call["id"], "value": value}).to_string())).await.expect("answer");
        };
        let (answered, ()) = tokio::join!(bridge.call("preview_image", &input), page_side);
        assert_eq!(answered.expect("an answer").content[0].as_text().map(|text| text.text.as_str()), Some("in time"), "a page can connect again");
    }

    #[tokio::test]
    async fn req_028_edits_that_wait_to_be_sent_never_reach_a_page_that_gave_way_to_another_one() {
        const MORE_THAN_A_SOCKET_HOLDS: usize = 16;
        let bridge = Bridge::open(vec![]).await.expect("a free port");
        let mut first = connect(&bridge).await;
        let large = json!({"name": "a".repeat(4 << 20)}).as_object().expect("an object").clone();
        let filling: Vec<_> = (0..MORE_THAN_A_SOCKET_HOLDS).map(|_| bridge.call("rename_project", &large)).collect();
        let edit = bridge.call("undo", &JsonObject::new());
        tokio::time::sleep(Duration::from_millis(50)).await;

        let mut second = connect(&bridge).await;
        assert_eq!(edit.await.err().as_deref(), Some("the page went away before it answered"), "given up at once");
        drop(filling);
        let mut last_id = 0;
        while let Some(call) = next_call(&mut first).await {
            assert_ne!(call["name"], "undo", "an edit reported as failed is not made later");
            last_id = call["id"].as_u64().expect("an id");
        }
        let read = bridge.call("get_project", &JsonObject::new());
        let call = next_call(&mut second).await.expect("a call");
        assert_eq!(call["name"], "get_project", "the new page gets the calls from now on");
        assert!(call["id"].as_u64() > Some(last_id), "with an id no page had before");
        drop(read);
    }
}
