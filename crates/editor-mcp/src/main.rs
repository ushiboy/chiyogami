mod bridge;
mod folder;
mod session;
mod tools;

use std::{error::Error, ffi::OsString, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use bridge::Bridge;
use folder::Folder;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::stdio,
};
use session::{Reason, Session};
use tokio::sync::{Mutex, OnceCell};
use tools::{Kind, PageTool, Request, definitions};

const INSTRUCTIONS: &str = "Draws retro game art in palette colors. Start with create_project or open_project, or with get_project if a project is open. \
    A project holds one or more images, each with its own size, palette, layers and frames. \
    It may also hold tilemaps: cut an image into tiles with set_tile_size, add_map with the same tile_size, then place the tiles by number with set_tiles. \
    Pixels are palette indices, and index 0 is transparent. For the look of an old console, read its limits and colors with get_console before you choose a palette. Coordinates start at [0, 0] in the top-left corner; x grows to the right and y downwards. \
    Answers about the open project have its revision; pass the latest one as expected_revision to edit, undo, redo, save or export. A call of one editing tool is at most one undo step, and undo reaches only the image or map edited last. \
    Send edits that follow each other in one call with apply_operations; its operations make the same undo steps as calls of their own, and undo and redo take several at once with steps. \
    Look at the result with preview_image. The project is only in memory until save_project writes it to a file; export_sheet writes the frames of an image as a PNG for a game, and export_map a map with its tiles.";
const USAGE: &str = "usage: chiyogami-mcp [--dir DIRECTORY] [--allow-origin ORIGIN]...";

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

    async fn connect_browser(&self) -> CallToolResult {
        match self.bridge.get_or_try_init(|| Bridge::open(self.allowed_origins.clone())).await {
            Ok(bridge) => CallToolResult::success(vec![ContentBlock::text(bridge.code())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(format!("cannot wait for the page: {error}"))]),
        }
    }

    async fn run(&self, kind: Kind, tool: &Tool, arguments: JsonObject) -> Result<CallToolResult, ErrorData> {
        let mut session = self.session.lock().await;
        let is_refused = !matches!(kind, Kind::Read | Kind::Page) && self.bridge.get().is_some_and(Bridge::has_page);
        let answer = match Request::parse(kind, &tool.name, arguments) {
            _ if is_refused => Err(Reason::PAGE_CONNECTED),
            Ok(Request::Page(PageTool::ConnectBrowser {})) => return Ok(self.connect_browser().await),
            Ok(Request::Read(read)) => session.read(read),
            Ok(Request::Change { expected_revision, change }) => session.change(&expected_revision, change),
            Ok(Request::Open { tool, discard_changes }) => {
                session.open(tool, discard_changes, getrandom::u32().map_err(|error| ErrorData::internal_error(error.to_string(), None))?)
            }
            Err(rejection) => Err(rejection.into()),
        };
        match answer {
            Ok(answer) => {
                let image = answer.png().map(|png| ContentBlock::image(STANDARD.encode(png), "image/png"));
                Ok(CallToolResult::success(image.into_iter().chain([ContentBlock::json(&answer)?]).collect()))
            }
            Err(reason) => Ok(CallToolResult::error(vec![ContentBlock::json(session.refusal(reason))?])),
        }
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
        let arguments = request.arguments.unwrap_or_default();
        if *kind == Kind::Read
            && let Some(bridge) = self.bridge.get()
            && let Some(result) = bridge.call(&tool.name, &arguments).await
        {
            return Ok(result.into());
        }
        Ok(self.run(*kind, tool, arguments).await?.into())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let Options { allowed_origins, folder } = Options::parse(std::env::args_os().skip(1))?;
    EditorServer::new(allowed_origins, folder)?.serve(stdio()).await?.waiting().await?;
    Ok(())
}

#[derive(Default)]
struct Options {
    allowed_origins: Vec<String>,
    folder: Option<Folder>,
}

impl Options {
    fn parse(mut arguments: impl Iterator<Item = OsString>) -> Result<Self, Box<dyn Error>> {
        let mut options = Self::default();
        while let Some(flag) = arguments.next() {
            let value = arguments.next().ok_or(USAGE)?;
            match flag.to_str() {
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
