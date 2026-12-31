use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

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
    WebSocketStream, accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::StatusCode,
    },
};

const PAGE_ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
const LOOPBACK_ORIGIN_PREFIXES: [&str; 2] = ["http://localhost:", "http://127.0.0.1:"];

pub struct Bridge {
    code: String,
    page: Arc<Mutex<Option<Page>>>,
}

struct Page {
    calls: mpsc::UnboundedSender<String>,
    answers: HashMap<u64, oneshot::Sender<Result<Value, String>>>,
    next_call_id: u64,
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
    /// A page must send the token of [`Bridge::code`] and come from a loopback origin or one of `allowed_origins`.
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
        Ok(Self { code, page })
    }

    /// The code a person pastes into the page: the port, a hyphen, and the token.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn has_page(&self) -> bool {
        self.page.lock().is_ok_and(|page| page.is_some())
    }

    /// Sends the tool `name` to the connected page at once, and gives its answer or why there is none.
    /// Returns `None` when no page is connected.
    pub fn call(&self, name: &str, input: &JsonObject) -> Option<impl Future<Output = Result<CallToolResult, String>> + use<>> {
        let input = serde_json::to_string(input).ok()?;
        let mut page = self.page.lock().ok()?;
        let page = page.as_mut()?;
        page.next_call_id += 1;
        let id = page.next_call_id;
        let request = serde_json::to_string(&ToPage::Call { id, name, input }).ok()?;
        let (answer, answered) = oneshot::channel();
        page.answers.insert(id, answer);
        let _ = page.calls.send(request);
        Some(async {
            match timeout(PAGE_ANSWER_TIMEOUT, answered).await {
                Ok(Ok(answer)) => serde_json::from_value(answer?).map_err(|error| format!("the page answered in another form: {error}")),
                Ok(Err(_)) => Err("the page went away before it answered".into()),
                Err(_) => Err(format!("the page did not answer in {} seconds", PAGE_ANSWER_TIMEOUT.as_secs())),
            }
        })
    }
}

impl Doorway {
    async fn serve(self: Arc<Self>, stream: TcpStream) {
        let (calls, mut pending_calls) = mpsc::unbounded_channel();
        let admit = |request: &Request, response: Response| self.admit(request, response, calls);
        if let Ok(socket) = accept_hdr_async(stream, admit).await {
            self.exchange(socket, &mut pending_calls).await;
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
                request = pending_calls.recv() => {
                    let Some(request) = request else { break };
                    if outgoing.send(Message::text(request)).await.is_err() {
                        break;
                    }
                }
                message = incoming.next() => match message {
                    Some(Ok(Message::Text(text))) => self.receive(&text),
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                },
            }
        }
    }

    fn admit(&self, request: &Request, response: Response, calls: mpsc::UnboundedSender<String>) -> Result<Response, ErrorResponse> {
        let origin = request.headers().get("Origin").and_then(|origin| origin.to_str().ok()).unwrap_or_default();
        let is_allowed_origin =
            LOOPBACK_ORIGIN_PREFIXES.iter().any(|prefix| origin.starts_with(prefix)) || self.allowed_origins.iter().any(|allowed| allowed == origin);
        let has_token = request.uri().path().strip_prefix('/') == Some(self.token.as_str());
        if is_allowed_origin
            && has_token
            && let Ok(mut page) = self.page.lock()
        {
            *page = Some(Page { calls, answers: HashMap::new(), next_call_id: 0 });
            return Ok(response);
        }
        let mut refusal = ErrorResponse::new(None);
        *refusal.status_mut() = StatusCode::FORBIDDEN;
        Err(refusal)
    }

    fn receive(&self, text: &str) {
        let Ok(message) = serde_json::from_str::<FromPage>(text) else {
            return;
        };
        let (id, outcome) = match message {
            FromPage::Done { id, value } => (id, Ok(value)),
            FromPage::Failed { id, error } => (id, Err(error)),
        };
        if let Ok(mut page) = self.page.lock()
            && let Some(answer) = page.as_mut().and_then(|page| page.answers.remove(&id))
        {
            let _ = answer.send(outcome);
        }
    }
}

fn random_u64() -> std::io::Result<u64> {
    getrandom::u64().map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

    #[tokio::test]
    async fn req_028_a_page_that_never_answers_gives_an_error_and_its_late_answer_reaches_no_other_call() {
        let bridge = Bridge::open(vec![]).await.expect("a free port");
        let (port, token) = bridge.code().split_once('-').expect("port-token");
        let mut request = format!("ws://127.0.0.1:{port}/{token}").into_client_request().expect("a request");
        request.headers_mut().insert("Origin", "http://localhost:5173".parse().expect("an origin"));
        let (mut page, _) = connect_async(request).await.expect("the page connects");
        let input = JsonObject::new();

        tokio::time::pause();
        let asked = tokio::time::Instant::now();
        let unanswered = bridge.call("get_project", &input).expect("a page is connected").await;
        let waited_ms = asked.elapsed().as_millis();
        assert!((30_000..30_100).contains(&waited_ms), "after 30 seconds, before the client gives up on the server: {waited_ms}");
        tokio::time::resume();
        assert_eq!(unanswered.err().as_deref(), Some("the page did not answer in 30 seconds"), "it gives up");
        assert!(bridge.has_page(), "the page may still answer the next call");

        let page_side = async {
            for (id, name) in [(1, "get_project"), (2, "preview_image")] {
                let call = page.next().await.expect("a call").expect("readable");
                assert_eq!(serde_json::from_str::<Value>(call.to_text().expect("text")).expect("JSON")["name"], name, "in order");
                let value = json!({"content": [{"type": "text", "text": name}], "isError": false});
                page.send(Message::text(json!({"type": "done", "id": id, "value": value}).to_string())).await.expect("answer");
            }
        };
        let (answered, ()) = tokio::join!(bridge.call("preview_image", &input).expect("a page is connected"), page_side);
        assert_eq!(answered.expect("an answer").content[0].as_text().map(|text| text.text.as_str()), Some("preview_image"), "its own answer");
    }
}
