mod bridge;
mod folder;
mod http;
mod session;
mod tools;

use std::{
    error::Error,
    ffi::OsString,
    io::{self, Write},
    path::Path,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use bridge::Bridge;
use editor_core::{EXPECTED_REVISION, EditorError, Refusal};
use editor_files::parse_project;
use folder::Folder;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool,
    },
    object,
    service::RequestContext,
    transport::stdio,
};
use serde::Deserialize;
use serde_json::{Value, json};
use session::{Answer, Reason, Session};
use tokio::sync::{Mutex, OnceCell};
use tools::{Kind, OpenTool, PageTool, Request, SaveTool, definitions};

const INSTRUCTIONS: &str = "Draws retro game art in palette colors. Start with create_project or open_project, or with get_project if a project is open. \
    A project holds one or more images, each with its own size, palette, layers and frames. \
    It may also hold tilemaps: cut an image into tiles with set_tile_size, add_map with the same tile_size, then place the tiles by number with set_tiles. \
    Pixels are palette indices, and index 0 is transparent. For the look of an old console, read its limits and colors with get_console before you choose a palette. Coordinates start at [0, 0] in the top-left corner; x grows to the right and y downwards. \
    Answers about the open project have its revision; pass the latest one as expected_revision to edit, undo, redo, save or export. A call of one editing tool is at most one undo step, and undo reaches only the image or map edited last. \
    Send edits that follow each other in one call with apply_operations; its operations make the same undo steps as calls of their own, and undo and redo take several at once with steps. \
    Look at the result with preview_image. The project is only in memory until save_project writes it to a file; export_sheet writes the frames of an image as a PNG for a game, and export_map a map with its tiles. \
    To work together with the user in a chiyogami page in the browser, call connect_browser; while the page is connected, every tool works on its project.";
const GIVE_PROJECT: &str = "give_project";
const REPLACE_PROJECT: &str = "replace_project";
const PROJECT: &str = "project";
const TRY_AGAIN: &str = "try again, and if it fails again, ask the user to look at the page and connect it again with the code of connect_browser";
const LOOK_BEFORE_RETRY: &str = "it is unknown whether the change was made in the page, so look with get_project before you retry. If its answer is not the project of the page, the page has gone; ask the user to connect it again with the code of connect_browser first";
const USAGE: &str = "usage: chiyogami-mcp --version | [--http PORT] [--dir DIRECTORY] [--allow-origin ORIGIN]...";

struct EditorServer {
    tools: Vec<(Kind, Tool)>,
    allowed_origins: Vec<String>,
    bridge: OnceCell<Bridge>,
    session: Mutex<Session>,
}

impl EditorServer {
    fn new(allowed_origins: Vec<String>, folder: Option<Folder>) -> serde_json::Result<Self> {
        let session = Mutex::new(Session::new(folder));
        Ok(Self { tools: definitions()?, allowed_origins, bridge: OnceCell::new(), session })
    }

    async fn connect_browser(&self) -> Result<CallToolResult, ErrorData> {
        match self.bridge.get_or_try_init(|| Bridge::open(self.allowed_origins.clone())).await {
            Ok(bridge) => Ok(CallToolResult::success(vec![ContentBlock::text(bridge.code())])),
            Err(error) => refused(Reason::page_failed(format!("cannot wait for the page: {error}; try again")), None),
        }
    }

    async fn run(&self, kind: Kind, tool: &Tool, arguments: JsonObject) -> Result<CallToolResult, ErrorData> {
        if kind == Kind::Page && Request::parse(kind, &tool.name, arguments.clone()).is_ok() {
            return self.connect_browser().await;
        }
        let mut session = self.session.lock().await;
        let page = self.bridge.get().filter(|bridge| kind != Kind::Page && bridge.has_page());
        if let Some(bridge) = page
            && !kind.uses_files()
        {
            let answer = bridge.call(&tool.name, &arguments);
            drop(session);
            return from_page(answer, if kind == Kind::Read { TRY_AGAIN } else { LOOK_BEFORE_RETRY }).await;
        }
        let own_revision = if page.is_some() { None } else { session.revision() };
        let answer = match (Request::parse(kind, &tool.name, arguments), page) {
            (Err(rejection), _) => return refused(rejection.into(), own_revision),
            (Ok(Request::Page(PageTool::ConnectBrowser {})), _) => return self.connect_browser().await,
            (Ok(Request::Save { expected_revision, tool }), Some(bridge)) => return save_from_page(bridge, &mut session, expected_revision, tool).await,
            (Ok(Request::Open { tool, discard_changes }), Some(bridge)) => return open_in_page(bridge, &mut session, tool, discard_changes).await,
            (Ok(Request::Read(read)), _) => session.read(read),
            (Ok(Request::Edit { expected_revision, call }), _) => session.edit(&expected_revision, call),
            (Ok(Request::Save { expected_revision, tool }), None) => session.save(expected_revision, tool),
            (Ok(Request::Open { tool, discard_changes }), None) => {
                session.open(tool, discard_changes, getrandom::u32().map_err(|error| ErrorData::internal_error(error.to_string(), None))?)
            }
        };
        answered(answer, own_revision)
    }
}

impl ServerHandler for EditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("chiyogami", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.iter().map(|(_, tool)| tool.clone()).collect()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let (kind, tool) = self.tools.iter().find(|(_, tool)| tool.name == request.name).ok_or(ErrorData::invalid_params("tool not found", None))?;
        Ok(self.run(*kind, tool, request.arguments.unwrap_or_default()).await?.into())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--version" || argument == "-V") {
        if arguments.len() > 1 {
            return Err(USAGE.into());
        }
        writeln!(io::stdout(), "chiyogami-mcp {}", env!("CARGO_PKG_VERSION"))?;
        return Ok(());
    }
    let Options { http_port, allowed_origins, folder } = Options::parse(arguments.into_iter())?;
    let server = EditorServer::new(allowed_origins, folder)?;
    if let Some(port) = http_port {
        return http::serve(server, port).await;
    }
    server.serve(stdio()).await?.waiting().await?;
    Ok(())
}

async fn save_from_page(bridge: &Bridge, session: &mut Session, revision: String, tool: SaveTool) -> Result<CallToolResult, ErrorData> {
    if let Err(failure) = session.folder() {
        return refused(failure.into(), None);
    }
    let answer = bridge.call(GIVE_PROJECT, &object!({ EXPECTED_REVISION: revision }));
    let read_project = |text: &str| parse_project(text.as_bytes(), "the project of the page").ok();
    match checked(answer, read_project, TRY_AGAIN).await {
        Ok(PageAnswer::Done(project, _)) => {
            let answer = session.save_from_page(&project, revision.clone(), tool);
            answered(answer, Some(revision))
        }
        Ok(PageAnswer::Refused(_, result)) => Ok(result),
        Err(reason) => refused(reason, None),
    }
}

async fn open_in_page(bridge: &Bridge, session: &mut Session, tool: OpenTool, discard_changes: bool) -> Result<CallToolResult, ErrorData> {
    let (project, file) = match session.load(tool) {
        Ok(loaded) => loaded,
        Err(reason) => return refused(reason, None),
    };
    let json = match project.to_json() {
        Ok(json) => json,
        Err(error) => return refused(error.into(), None),
    };
    let mut input = object!({ PROJECT: json });
    if !discard_changes {
        input.insert(EXPECTED_REVISION.into(), session.saved_page_revision().into());
    }
    let read_opened = |text: &str| {
        let opened: OpenedInPage = serde_json::from_str(text).ok()?;
        (opened.name == project.name() && !opened.revision.is_empty()).then_some(opened)
    };
    match checked(bridge.call(REPLACE_PROJECT, &input), read_opened, LOOK_BEFORE_RETRY).await {
        Ok(PageAnswer::Done(opened, result)) => {
            session.opened_in_page(&project, file, opened.revision);
            Ok(result)
        }
        Ok(PageAnswer::Refused(refusal, _)) if refusal.is_conflict() => refused(Reason::REPLACES_UNSAVED_CHANGES, refusal.revision),
        Ok(PageAnswer::Refused(_, result)) => Ok(result),
        Err(reason) => refused(reason, None),
    }
}

/// Reads the answer of the page to a call that only the server makes: `read` gives what a success says, or nothing if it is in another form.
async fn checked<T>(
    answer: impl Future<Output = Result<CallToolResult, String>>,
    read: impl FnOnce(&str) -> Option<T>,
    advice: &str,
) -> Result<PageAnswer<T>, Reason> {
    let failed = |reason: String| Reason::page_failed(format!("{reason}; {advice}"));
    let result = answer.await.map_err(failed)?;
    let text = match result.content.as_slice() {
        [block] => block.as_text().map_or("", |block| &block.text),
        _ => "",
    };
    let answer = match result.is_error {
        Some(false) => read(text).map(|done| PageAnswer::Done(done, result)),
        Some(true) => PageRefusal::read(text).map(|refusal| PageAnswer::Refused(refusal, result)),
        None => None,
    };
    answer.ok_or_else(|| failed("the page answered in another form".into()))
}

async fn from_page(answer: impl Future<Output = Result<CallToolResult, String>>, advice: &str) -> Result<CallToolResult, ErrorData> {
    answer.await.or_else(|reason| refused(Reason::page_failed(format!("{reason}; {advice}")), None))
}

fn answered(answer: Result<Answer, Reason>, revision: Option<String>) -> Result<CallToolResult, ErrorData> {
    match answer {
        Ok(answer) => {
            let image = answer.png().map(|png| ContentBlock::image(STANDARD.encode(png), "image/png"));
            Ok(CallToolResult::success(image.into_iter().chain([ContentBlock::json(&answer)?]).collect()))
        }
        Err(reason) => refused(reason, revision),
    }
}

fn refused(reason: Reason, revision: Option<String>) -> Result<CallToolResult, ErrorData> {
    Ok(CallToolResult::error(vec![ContentBlock::json(Refusal { reason, revision })?]))
}

enum PageAnswer<T> {
    Done(T, CallToolResult),
    Refused(PageRefusal, CallToolResult),
}

#[derive(Deserialize)]
struct PageRefusal {
    error: String,
    #[serde(rename = "message")]
    _message: String,
    revision: Option<String>,
}

impl PageRefusal {
    fn read(text: &str) -> Option<Self> {
        let refusal: Self = serde_json::from_str(text).ok()?;
        (!refusal.is_conflict() || refusal.revision.is_some()).then_some(refusal)
    }

    fn is_conflict(&self) -> bool {
        json!(EditorError::RevisionConflict) == self.error.as_str()
    }
}

#[derive(Deserialize)]
struct OpenedInPage {
    revision: String,
    name: String,
    #[serde(rename = "can_undo")]
    _can_undo: bool,
    #[serde(rename = "can_redo")]
    _can_redo: bool,
    #[serde(rename = "images")]
    _images: Vec<Value>,
}

#[derive(Default)]
struct Options {
    http_port: Option<u16>,
    allowed_origins: Vec<String>,
    folder: Option<Folder>,
}

impl Options {
    fn parse(mut arguments: impl Iterator<Item = OsString>) -> Result<Self, Box<dyn Error>> {
        let mut options = Self::default();
        while let Some(flag) = arguments.next() {
            let value = arguments.next().ok_or(USAGE)?;
            match flag.to_str() {
                Some("--http") if options.http_port.is_none() => {
                    let port = value.to_str().ok_or(USAGE)?;
                    options.http_port = Some(port.parse().map_err(|error| format!("--http {port}: {error}"))?);
                }
                Some("--allow-origin") => options.allowed_origins.push(value.into_string().map_err(|_| USAGE)?),
                Some("--dir") if options.folder.is_none() => {
                    options.folder = Some(Folder::new(Path::new(&value)).map_err(|error| format!("--dir {}: {error}", value.display()))?);
                }
                _ => return Err(USAGE.into()),
            }
        }
        Ok(options)
    }
}
