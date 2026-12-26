use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use rmcp::model::{CallToolResult, ContentBlock, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
        http::StatusCode,
    },
};

const PAGE_ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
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
    Call { id: u64, name: &'a str, input: &'a JsonObject },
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
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(Arc::clone(&doorway).serve(stream));
            }
        });
        Ok(Self { code, page })
    }

    /// The code a person pastes into the page: the port, a hyphen, and the token.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Runs the tool `name` in the connected page. Returns `None` when no page is connected.
    pub async fn call(&self, name: &str, input: &JsonObject) -> Option<CallToolResult> {
        let answer = {
            let mut page = self.page.lock().ok()?;
            let page = page.as_mut()?;
            page.next_call_id += 1;
            let id = page.next_call_id;
            let (answer, answered) = oneshot::channel();
            page.answers.insert(id, answer);
            let request = serde_json::to_string(&ToPage::Call { id, name, input }).ok()?;
            let _ = page.calls.send(request);
            answered
        };
        Some(match timeout(PAGE_ANSWER_TIMEOUT, answer).await {
            Ok(Ok(Ok(value))) => result_of(value),
            Ok(Ok(Err(reason))) => CallToolResult::error(vec![ContentBlock::text(reason)]),
            Ok(Err(_)) | Err(_) => CallToolResult::error(vec![ContentBlock::text("the page did not answer")]),
        })
    }
}

impl Doorway {
    async fn serve(self: Arc<Self>, stream: TcpStream) {
        let (calls, mut pending_calls) = mpsc::unbounded_channel();
        let admit = |request: &Request, response: Response| self.admit(request, response, &calls);
        let Ok(socket) = accept_hdr_async(stream, admit).await else {
            return;
        };
        let (mut outgoing, mut incoming) = socket.split();
        loop {
            tokio::select! {
                message = incoming.next() => match message {
                    Some(Ok(Message::Text(text))) => self.receive(&text),
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                },
                Some(request) = pending_calls.recv() => {
                    if outgoing.send(Message::text(request)).await.is_err() {
                        break;
                    }
                }
            }
        }
        if let Ok(mut page) = self.page.lock()
            && page.as_ref().is_some_and(|page| page.calls.same_channel(&calls))
        {
            *page = None;
        }
    }

    fn admit(&self, request: &Request, response: Response, calls: &mpsc::UnboundedSender<String>) -> Result<Response, ErrorResponse> {
        let origin = request.headers().get("Origin").and_then(|origin| origin.to_str().ok()).unwrap_or_default();
        let is_allowed_origin =
            LOOPBACK_ORIGIN_PREFIXES.iter().any(|prefix| origin.starts_with(prefix)) || self.allowed_origins.iter().any(|allowed| allowed == origin);
        let has_token = request.uri().path().strip_prefix('/') == Some(self.token.as_str());
        if is_allowed_origin
            && has_token
            && let Ok(mut page) = self.page.lock()
        {
            *page = Some(Page { calls: calls.clone(), answers: HashMap::new(), next_call_id: 0 });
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

fn result_of(value: Value) -> CallToolResult {
    serde_json::from_value(value).unwrap_or_else(|error| CallToolResult::error(vec![ContentBlock::text(format!("the page answered in another form: {error}"))]))
}

fn random_u64() -> std::io::Result<u64> {
    getrandom::u64().map_err(std::io::Error::other)
}
