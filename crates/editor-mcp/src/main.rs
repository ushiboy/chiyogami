use base64::{Engine, engine::general_purpose::STANDARD};
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;

#[derive(Clone)]
struct EditorServer;

#[tool_router]
impl EditorServer {
    #[tool(description = "Draw a cel as a PNG image to look at")]
    fn preview_cel(&self, Parameters(PreviewCelRequest { width, pixels, palette }): Parameters<PreviewCelRequest>) -> Result<ContentBlock, String> {
        editor_core::cel_to_png(width, &pixels, &palette)
            .map(|png| ContentBlock::image(STANDARD.encode(png), "image/png"))
            .ok_or_else(|| "the pixels must fill rows of width and every index must be in the palette".to_owned())
    }
}

#[tool_handler]
impl ServerHandler for EditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new("chiyogami", env!("CARGO_PKG_VERSION")))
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
    EditorServer.serve(stdio()).await?.waiting().await?;
    Ok(())
}
