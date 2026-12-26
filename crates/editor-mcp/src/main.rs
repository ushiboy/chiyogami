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
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext, wrapper::Parameters},
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool,
    },
    schemars,
    service::RequestContext,
    tool, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use session::Session;
use tokio::sync::{Mutex, OnceCell};
use tools::{Kind, PageTool, Request, definitions};

const CONNECT_BROWSER: &str = "connect_browser";
const INSTRUCTIONS: &str = "Draws retro game art in palette colors. Start with create_project or open_project, or with get_project if a project is open. \
    Pixels are palette indices, and index 0 is transparent. Coordinates start at [0, 0] in the top-left corner; x grows to the right and y downwards. \
    Every answer has the revision; pass the latest one as expected_revision to edit, undo, redo or save. One edit call is one undo step. \
    Look at the result with preview_image. The project is only in memory until save_project writes it to a file.";
const USAGE: &str = "usage: chiyogami-mcp [--dir DIRECTORY] [--allow-origin ORIGIN]...";

struct EditorServer {
    cel_tools: ToolRouter<Self>,
    tools: Vec<(Kind, Tool)>,
    allowed_origins: Vec<String>,
    bridge: OnceCell<Bridge>,
    session: Mutex<Session>,
}

#[tool_router]
impl EditorServer {
    fn new(allowed_origins: Vec<String>, folder: Option<Folder>) -> serde_json::Result<Self> {
        let session = Mutex::new(Session::new(folder));
        Ok(Self { cel_tools: Self::tool_router(), tools: definitions()?, allowed_origins, bridge: OnceCell::new(), session })
    }

    #[tool(description = "Draw a cel as a PNG image to look at")]
    fn preview_cel(&self, Parameters(PreviewCelRequest { width, pixels, palette }): Parameters<PreviewCelRequest>) -> Result<ContentBlock, String> {
        editor_core::cel_to_png(width, &pixels, &palette).map(|png| ContentBlock::image(STANDARD.encode(png), "image/png")).map_err(|error| error.to_string())
    }

    async fn connect_browser(&self) -> CallToolResult {
        match self.bridge.get_or_try_init(|| Bridge::open(self.allowed_origins.clone())).await {
            Ok(bridge) => CallToolResult::success(vec![ContentBlock::text(bridge.code())]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(format!("cannot wait for the page: {error}"))]),
        }
    }

    async fn run(&self, kind: Kind, tool: &str, arguments: JsonObject) -> Result<CallToolResult, ErrorData> {
        let mut session = self.session.lock().await;
        let answer = match Request::parse(kind, tool, arguments) {
            Ok(Request::Page(PageTool::ConnectBrowser {})) => return Ok(self.connect_browser().await),
            Ok(Request::Read(read)) => session.read(read),
            Ok(Request::Change { expected_revision, change }) => session.change(&expected_revision, change),
            Ok(Request::Open(tool)) => session.open(tool, getrandom::u32().map_err(|error| ErrorData::internal_error(error.to_string(), None))?),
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
        let tools = self.tools.iter().map(|(_, tool)| tool.clone());
        Ok(ListToolsResult::with_all_items(tools.chain(self.cel_tools.list_all()).collect()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if request.name != CONNECT_BROWSER
            && let Some(bridge) = self.bridge.get()
            && let Some(result) = bridge.call(&request.name, &request.arguments.clone().unwrap_or_default()).await
        {
            return Ok(result.into());
        }
        match self.tools.iter().find(|(_, tool)| tool.name == request.name) {
            Some((kind, tool)) => Ok(self.run(*kind, &tool.name, request.arguments.unwrap_or_default()).await?.into()),
            None => self.cel_tools.call(ToolCallContext::new(self, request, context)).await,
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct PreviewCelRequest {
    #[schemars(description = "Width of the cel in pixels")]
    width: u32,
    #[schemars(description = "Palette indices of the cel, row-major from the top-left")]
    pixels: Vec<u8>,
    #[schemars(description = "Palette entries as [r, g, b, a]")]
    palette: Vec<[u8; 4]>,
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
