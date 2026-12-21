mod bridge;

use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use bridge::Bridge;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext, wrapper::Parameters},
    model::{CallToolRequestParams, CallToolResponse, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig},
    schemars,
    service::RequestContext,
    tool, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use tokio::sync::OnceCell;

const CONNECT_BROWSER: &str = "connect_browser";
const USAGE: &str = "usage: chiyogami-mcp [--allow-origin ORIGIN]...";

#[derive(Clone)]
struct EditorServer {
    tools: ToolRouter<Self>,
    allowed_origins: Vec<String>,
    bridge: Arc<OnceCell<Bridge>>,
}

#[tool_router]
impl EditorServer {
    fn new(allowed_origins: Vec<String>) -> Self {
        Self { tools: Self::tool_router(), allowed_origins, bridge: Arc::default() }
    }

    #[tool(description = "Draw a cel as a PNG image to look at")]
    fn preview_cel(&self, Parameters(PreviewCelRequest { width, pixels, palette }): Parameters<PreviewCelRequest>) -> Result<ContentBlock, String> {
        editor_core::cel_to_png(width, &pixels, &palette)
            .map(|png| ContentBlock::image(STANDARD.encode(png), "image/png"))
            .ok_or_else(|| "the pixels must fill rows of width and every index must be in the palette".to_owned())
    }

    #[tool(
        description = "Get the connection code for a chiyogami page open in the user's browser. Give it to the user to paste into the page; while it is connected, the other tools run in that page"
    )]
    async fn connect_browser(&self) -> Result<String, String> {
        let bridge =
            self.bridge.get_or_try_init(|| Bridge::open(self.allowed_origins.clone())).await.map_err(|error| format!("cannot wait for the page: {error}"))?;
        Ok(bridge.code().to_owned())
    }
}

impl ServerHandler for EditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new("chiyogami", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.list_all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if request.name != CONNECT_BROWSER
            && let Some(bridge) = self.bridge.get()
            && let Some(result) = bridge.call(&request.name, &request.arguments.clone().unwrap_or_default()).await
        {
            return Ok(result.into());
        }
        self.tools.call(ToolCallContext::new(self, request, context)).await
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
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    EditorServer::new(allowed_origins(std::env::args().skip(1))?).serve(stdio()).await?.waiting().await?;
    Ok(())
}

fn allowed_origins(mut arguments: impl Iterator<Item = String>) -> Result<Vec<String>, &'static str> {
    let mut origins = Vec::new();
    while let Some(flag) = arguments.next() {
        match (flag.as_str(), arguments.next()) {
            ("--allow-origin", Some(origin)) => origins.push(origin),
            _ => return Err(USAGE),
        }
    }
    Ok(origins)
}
