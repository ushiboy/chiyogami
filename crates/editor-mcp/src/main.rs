use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{Implementation, ServerCapabilities, ServerConfig},
    schemars, serde_json, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;

#[derive(Clone)]
struct EditorServer;

#[tool_router]
impl EditorServer {
    #[tool(description = "Turn a cel's palette indices into RGBA bytes, four per pixel")]
    fn render_cel(&self, Parameters(RenderCelRequest { pixels, palette }): Parameters<RenderCelRequest>) -> Result<String, String> {
        editor_core::cel_to_rgba(&pixels, &palette)
            .map(|rgba| serde_json::Value::from(rgba).to_string())
            .ok_or_else(|| "a pixel's index is outside the palette".to_owned())
    }
}

#[tool_handler]
impl ServerHandler for EditorServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new("chiyogami", env!("CARGO_PKG_VERSION")))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RenderCelRequest {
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
