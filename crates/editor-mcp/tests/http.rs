#![cfg(test)]

#[path = "common/after_page.rs"]
mod after_page;
#[path = "common/calls.rs"]
mod calls;
mod common;
#[path = "common/page.rs"]
mod page;

use std::{fs, process::Stdio};

use after_page::until_the_server_answers_itself;
use calls::{at_revision, bottom, call, create_with_image, edit, failure, folder_and_client, project, refused_for, success, text};
use common::{Client, within};
use editor_core::Project;
use page::{DEV_SERVER_ORIGIN, Page, answer_with_text, connection_code, next_call, open_page, open_page_from_dev_server};
use rmcp::{
    ServiceExt,
    transport::{StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::{Child, ChildStdout, Command},
};

const TOKEN_VARIABLE: &str = "CHIYOGAMI_MCP_TOKEN";
const TOKEN: &str = "a-token-only-for-these-tests";
const PAGES_ORIGIN: &str = "https://chiyogami.example";
const STAR: &str = "star.chiyogami.json";

struct Server {
    process: Child,
    output: BufReader<ChildStdout>,
    port: String,
}

impl Server {
    async fn start(arguments: &[&str]) -> Self {
        let mut process = command(&["--http", "0"]).args(arguments).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("spawn the server");
        let mut output = BufReader::new(process.stdout.take().expect("its output"));
        let mut line = String::new();
        within(output.read_line(&mut line)).await.expect("the line that tells it is ready");
        let port = line.strip_prefix("chiyogami-mcp is ready at http://127.0.0.1:").and_then(|rest| rest.strip_suffix("/mcp\n"));
        let port = port.unwrap_or_else(|| panic!("the address of the server: {line:?}")).to_owned();
        Self { process, output, port }
    }

    async fn client(&self) -> Client {
        let config = StreamableHttpClientTransportConfig::with_uri(format!("http://127.0.0.1:{}/mcp", self.port)).auth_header(TOKEN);
        within(().serve(StreamableHttpClientTransport::from_config(config))).await.expect("initialize over HTTP")
    }

    async fn post(&self, headers: &[(&str, &str)], body: &str) -> TcpStream {
        let mut head = format!("POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
        for (name, value) in [("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream"), ("Connection", "close")] {
            head += &format!("{name}: {value}\r\n");
        }
        for (name, value) in headers {
            head += &format!("{name}: {value}\r\n");
        }
        let mut connection = TcpStream::connect(format!("127.0.0.1:{}", self.port)).await.expect("connect");
        within(connection.write_all(format!("{head}\r\n{body}").as_bytes())).await.expect("send the request");
        connection
    }

    async fn answer(&self, headers: &[(&str, &str)], body: &str) -> String {
        let mut answer = String::new();
        within(self.post(headers, body).await.read_to_string(&mut answer)).await.expect("read the answer");
        answer
    }
}

fn command(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp"));
    command.args(arguments).env(TOKEN_VARIABLE, TOKEN).stdin(Stdio::null()).kill_on_drop(true);
    command
}

fn request(tool: &str, arguments: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}).to_string()
}

fn authorized() -> String {
    format!("Bearer {TOKEN}")
}

async fn end(client: Client) {
    within(client.cancel()).await.expect("the client ends");
}

async fn answer_next(page: &mut Page, answer: &Value) -> Value {
    let request = next_call(page).await;
    answer_with_text(page, &request, &answer.to_string(), false).await;
    request
}

async fn call_through(client: &Client, page: &mut Page, tool: &str, arguments: &Value, answer: &Value) -> Value {
    let (result, request) = tokio::join!(call(client, tool, arguments), answer_next(page, answer));
    assert_eq!((request["name"].as_str(), text(&result)), (Some(tool), answer.clone()), "the page answers");
    serde_json::from_str(request["input"].as_str().expect("JSON text")).expect("JSON")
}

fn opened(name: &str, revision: &str) -> Value {
    json!({"revision": revision, "name": name, "can_undo": false, "can_redo": false, "images": []})
}

#[tokio::test]
async fn req_012_014_and_028_a_page_connected_with_the_code_of_one_client_serves_the_next_client() {
    let server = Server::start(&[]).await;
    let first = server.client().await;
    let code = connection_code(&first).await;
    end(first).await;
    let mut page = open_page(&code, DEV_SERVER_ORIGIN).await.expect("the page connects after the client ended");

    let second = server.client().await;
    assert_eq!(connection_code(&second).await, code, "no other code to paste");
    call_through(&second, &mut page, "get_project", &json!({}), &opened("Shown", "1-2")).await;
    let edit = json!({"name": "Town", "expected_revision": "1-2"});
    let input = call_through(&second, &mut page, "rename_project", &edit, &json!({"revision": "1-3"})).await;
    assert_eq!(input, edit, "the page makes the edit");
}

#[tokio::test]
async fn req_012_and_028_the_project_and_its_history_outlive_the_clients_and_the_connection_of_a_page() {
    let server = Server::start(&[]).await;
    let first = server.client().await;
    let layer = bottom(&create_with_image(&first, false).await).clone();
    edit(&first, "flood_fill", json!({"layer": layer, "at": [0, 0], "color": 1})).await;
    let before = project(&first).await;
    end(first).await;

    let second = server.client().await;
    assert_eq!(project(&second).await, before, "the same unsaved project");
    let mut page = open_page_from_dev_server(&second).await;
    call_through(&second, &mut page, "get_project", &json!({}), &opened("Shown", "1-2")).await;
    page.close(None).await.expect("the page closes");
    until_the_server_answers_itself(&second).await;
    end(second).await;

    let third = server.client().await;
    assert_eq!(project(&third).await, before, "back after the page went away");
    edit(&third, "undo", json!({})).await;
    let pixels = success(&third, "get_pixels", &json!({"layer": layer, "x": 0, "y": 0, "width": 3, "height": 2})).await;
    assert_eq!(pixels["rows"], json!(["000000", "000000"]), "the edit of the first client is undone");
}

#[tokio::test]
async fn req_012_and_028_of_two_clients_that_edit_from_one_revision_only_one_succeeds() {
    let server = Server::start(&[]).await;
    let (first, second) = (server.client().await, server.client().await);
    let revision = success(&first, "create_project", &json!({"name": "Star"})).await["revision"].clone();
    let rename = |name: &str| at_revision(json!({"name": name}), &revision);
    let (moon, sun) = (rename("Moon"), rename("Sun"));

    let (moon, sun) = tokio::join!(call(&first, "rename_project", &moon), call(&second, "rename_project", &sun));

    let (name, done, stale) = if moon.is_error == Some(false) { ("Moon", moon, sun) } else { ("Sun", sun, moon) };
    assert_eq!(done.is_error, Some(false), "one edit is made: {done:?}");
    let (done, refusal) = (text(&done), text(&stale));
    assert_eq!((stale.is_error, &refusal["error"]), (Some(true), &json!("RevisionConflict")));
    assert_eq!(refusal["revision"], done["revision"], "the refusal gives the current revision");
    let after = project(&second).await;
    assert_eq!((&after["name"], &after["revision"]), (&json!(name), &done["revision"]), "the stale edit changed nothing");
}

#[tokio::test]
async fn req_012_and_028_what_the_page_opened_is_remembered_as_saved_though_the_client_left_before_the_answer() {
    let folder = tempfile::tempdir().expect("a temporary directory");
    fs::write(folder.path().join(STAR), Project::new("Star").expect("a project").to_json().expect("JSON")).expect("write");
    let server = Server::start(&["--dir", folder.path().to_str().expect("UTF-8")]).await;
    let next = server.client().await;
    let mut page = open_page_from_dev_server(&next).await;

    let open = request("open_project", &json!({"path": STAR, "discard_changes": true}));
    let mut leaving = server.post(&[("Host", "127.0.0.1"), ("Authorization", &authorized())], &open).await;
    let replacement = next_call(&mut page).await;
    assert_eq!(replacement["name"], "replace_project");
    leaving.shutdown().await.expect("the client leaves");
    let mut answer = String::new();
    within(leaving.read_to_string(&mut answer)).await.expect("the server closes the connection");
    assert_eq!(answer, "", "the server gave up the request without an answer");
    answer_with_text(&mut page, &replacement, &opened("Star", "5-1").to_string(), false).await;

    let (arguments, created) = (json!({"name": "New"}), opened("New", "6-1"));
    let (_, request) = tokio::join!(success(&next, "create_project", &arguments), answer_next(&mut page, &created));
    let input: Value = serde_json::from_str(request["input"].as_str().expect("JSON text")).expect("JSON");
    assert_eq!(input["expected_revision"], "5-1", "the revision at which the page was last opened");
}

#[tokio::test]
async fn req_012_the_resident_server_uses_the_files_of_its_directory() {
    let (parent, independent) = folder_and_client().await;
    let folder = parent.path().join("projects");
    fs::create_dir(&folder).expect("make the directory of the resident server");
    let saved = format!("projects/{STAR}");
    let server = Server::start(&["--dir", folder.to_str().expect("UTF-8")]).await;
    let resident = server.client().await;
    create_with_image(&resident, false).await;
    edit(&resident, "save_project", json!({"path": STAR})).await;

    create_with_image(&independent, false).await;
    refused_for(&independent, "save_project", json!({"path": saved}), "FileExists", &["overwrite: true"]).await;
    let opened = success(&independent, "open_project", &json!({"path": saved, "discard_changes": true})).await;
    assert_eq!(opened["images"], project(&resident).await["images"], "the file that the resident server saved");
    edit(&independent, "save_project", json!({"path": STAR})).await;
    let through_parent = format!("../{STAR}");
    let absolute = parent.path().join(STAR);
    for outside in [through_parent.as_str(), absolute.to_str().expect("UTF-8")] {
        refused_for(&resident, "open_project", json!({"path": outside, "discard_changes": true}), "FileAccess", &[]).await;
    }
}

#[tokio::test]
async fn req_028_a_request_without_the_token_is_unauthorized_and_calls_no_tool() {
    let server = Server::start(&[]).await;
    let create = request("create_project", &json!({"name": "Intruder"}));
    let (longer, other_scheme) = (format!("Bearer {TOKEN}s"), format!("Basic {TOKEN}"));
    for authorization in
        [None, Some(""), Some("Bearer"), Some("Bearer "), Some(TOKEN), Some("Bearer b-token-only-for-these-tests"), Some(&longer), Some(&other_scheme)]
    {
        let mut headers = vec![("Host", "127.0.0.1")];
        headers.extend(authorization.map(|value| ("Authorization", value)));
        let answer = server.answer(&headers, &create).await;
        assert!(answer.starts_with("HTTP/1.1 401 "), "{authorization:?}: {answer}");
        assert!(answer.to_ascii_lowercase().contains("\r\nwww-authenticate: bearer realm=\"chiyogami-mcp\"\r\n"), "{authorization:?}: {answer}");
    }
    let client = server.client().await;
    assert_eq!(failure(&client, "get_project", &json!({})).await["error"], "NoProject", "nothing was created");
}

#[tokio::test]
async fn req_028_the_bearer_scheme_is_accepted_in_any_case_and_with_several_spaces_after_it() {
    let server = Server::start(&[]).await;
    for scheme in ["bearer", "BEARER", "bEaReR", "Bearer ", "Bearer  "] {
        let create = request("create_project", &json!({"name": scheme, "discard_changes": true}));
        let answer = server.answer(&[("Host", "127.0.0.1"), ("Authorization", &format!("{scheme} {TOKEN}"))], &create).await;
        assert!(answer.starts_with("HTTP/1.1 200 ") && answer.contains(scheme), "{scheme}: {answer}");
    }
}

#[tokio::test]
async fn req_028_every_loopback_host_is_accepted_with_the_port() {
    let server = Server::start(&[]).await;
    for name in ["127.0.0.1", "localhost", "[::1]"] {
        let create = request("create_project", &json!({"name": name, "discard_changes": true}));
        let answer = server.answer(&[("Host", &format!("{name}:{}", server.port)), ("Authorization", &authorized())], &create).await;
        assert!(answer.starts_with("HTTP/1.1 200 ") && answer.contains(name), "{name}: {answer}");
    }
}

#[tokio::test]
async fn req_028_an_origin_is_forbidden_before_the_token_is_looked_at() {
    let server = Server::start(&[]).await;
    let create = request("create_project", &json!({"name": "Intruder"}));
    for authorization in [None, Some("Bearer b-token-only-for-these-tests")] {
        let mut headers = vec![("Host", "127.0.0.1"), ("Origin", "https://example.org")];
        headers.extend(authorization.map(|value| ("Authorization", value)));
        let answer = server.answer(&headers, &create).await;
        assert!(answer.starts_with("HTTP/1.1 403 "), "{authorization:?}: {answer}");
    }
}

#[tokio::test]
async fn req_028_a_foreign_host_and_any_origin_are_forbidden_even_with_the_token() {
    let server = Server::start(&["--allow-origin", PAGES_ORIGIN]).await;
    let create = request("create_project", &json!({"name": "Intruder"}));
    let authorized = authorized();
    let host = format!("127.0.0.1:{}", server.port);
    let local = format!("http://{host}");
    for headers in [
        &[("Host", "chiyogami.example")][..],
        &[("Host", &host), ("Origin", PAGES_ORIGIN)],
        &[("Host", &host), ("Origin", DEV_SERVER_ORIGIN)],
        &[("Host", &host), ("Origin", &local)],
        &[("Host", &host), ("Origin", "null")],
    ] {
        let answer = server.answer(&[headers, &[("Authorization", &authorized)]].concat(), &create).await;
        assert!(answer.starts_with("HTTP/1.1 403 "), "{headers:?}: {answer}");
    }
    let client = server.client().await;
    assert_eq!(failure(&client, "get_project", &json!({})).await["error"], "NoProject", "nothing was created");
    assert!(open_page(&connection_code(&client).await, PAGES_ORIGIN).await.is_ok(), "the page of that origin still connects to the bridge");
}

#[tokio::test]
async fn req_028_a_request_is_read_up_to_16_mib_with_its_envelope() {
    const MAX_BODY_BYTES: usize = 16 << 20;
    let server = Server::start(&[]).await;
    let authorized = authorized();
    let headers = [("Host", "127.0.0.1"), ("Authorization", authorized.as_str())];
    let sized = |name: &str, bytes: usize| {
        let request = request("create_project", &json!({"name": name, "discard_changes": true}));
        format!("{}{request}", " ".repeat(bytes - request.len()))
    };

    for bytes in [5 << 20, MAX_BODY_BYTES] {
        let answer = server.answer(&headers, &sized("Large", bytes)).await;
        assert!(answer.starts_with("HTTP/1.1 200 ") && answer.contains("Large"), "{bytes}: {answer}");
    }
    let answer = server.answer(&headers, &sized("Larger", MAX_BODY_BYTES + 1)).await;
    assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
    assert_eq!(project(&server.client().await).await["name"], "Large", "the refused request changed nothing");
}

#[tokio::test]
async fn req_012_and_028_the_resident_server_says_only_where_it_is_and_never_its_token() {
    let mut server = Server::start(&[]).await;
    end(server.client().await).await;
    server.answer(&[("Host", "127.0.0.1")], "").await;
    server.answer(&[("Host", "127.0.0.1"), ("Authorization", "Bearer b-token-only-for-these-tests")], "").await;
    server.process.start_kill().expect("stop the server");

    let mut rest = String::new();
    within(server.output.read_to_string(&mut rest)).await.expect("its output");
    let errors = within(server.process.wait_with_output()).await.expect("its errors").stderr;
    assert_eq!((rest.as_str(), errors.as_slice()), ("", &b""[..]), "nothing after the line that tells it is ready");
}

#[tokio::test]
async fn req_012_and_028_the_resident_server_does_not_start_without_a_free_port_and_a_token() {
    let taken = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let port = taken.local_addr().expect("its address").port().to_string();
    let cases = [
        (&["--http"][..], Some(TOKEN), "usage"),
        (&["--http", "0", "--http", "0"], Some(TOKEN), "usage"),
        (&["--http", "65536"], Some(TOKEN), "--http 65536"),
        (&["--http", "-1"], Some(TOKEN), "--http -1"),
        (&["--http", "port"], Some(TOKEN), "--http port"),
        (&["--http", ""], Some(TOKEN), "--http"),
        (&["--http", &port], Some(TOKEN), &port),
        (&["--http", "0"], None, TOKEN_VARIABLE),
        (&["--http", "0"], Some(""), TOKEN_VARIABLE),
        (&["--http", "0"], Some(" \t"), TOKEN_VARIABLE),
        (&["--http", "0"], Some("hunter2 hunter2"), TOKEN_VARIABLE),
        (&["--http", "0"], Some("hunter2é"), TOKEN_VARIABLE),
    ];
    for (arguments, token, reason) in cases {
        let mut command = command(arguments);
        match token {
            Some(token) => command.env(TOKEN_VARIABLE, token),
            None => command.env_remove(TOKEN_VARIABLE),
        };
        let output = within(command.output()).await.expect("run");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8");
        assert!(!output.status.success() && stderr.contains(reason), "{arguments:?} {token:?}: {stderr}");
        assert!(!stderr.contains(TOKEN) && !stderr.contains("hunter2"), "the token is not shown: {stderr}");
        assert_eq!(output.stdout, b"", "{arguments:?}: it is not ready");
    }
}
