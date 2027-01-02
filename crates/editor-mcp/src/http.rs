use std::{
    env,
    error::Error,
    io::{self, Write},
    sync::Arc,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, ORIGIN, WWW_AUTHENTICATE},
    },
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
};
use editor_core::Project;
use rmcp::{
    ServerHandler,
    transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager},
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

const TOKEN_VARIABLE: &str = "CHIYOGAMI_MCP_TOKEN";
const PATH: &str = "/mcp";
const CHALLENGE: &str = r#"Bearer realm="chiyogami-mcp""#;

/// Serves the one `server` on a loopback port, or on a free one if `port` is 0, to every MCP client that sends the token of `CHIYOGAMI_MCP_TOKEN`.
/// Writes its address to the standard output once clients can connect, and runs until the process ends.
pub async fn serve(server: impl ServerHandler, port: u16) -> Result<(), Box<dyn Error>> {
    let token = token()?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await.map_err(|error| format!("--http {port}: {error}"))?;
    let address = listener.local_addr()?;
    let server = Arc::new(server);
    let config =
        StreamableHttpServerConfig::default().with_legacy_session_mode(false).with_json_response(true).with_max_request_body_bytes(Project::MAX_JSON_BYTES);
    let service = StreamableHttpService::new(move || Ok(Arc::clone(&server)), Arc::new(NeverSessionManager::default()), config);
    let router = Router::new().route_service(PATH, service).route_layer(from_fn_with_state(token, authorize));
    writeln!(io::stdout(), "chiyogami-mcp is ready at http://{address}{PATH}")?;
    axum::serve(listener, router).await?;
    Ok(())
}

fn token() -> Result<Arc<str>, String> {
    env::var(TOKEN_VARIABLE)
        .ok()
        .filter(|token| !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_graphic()))
        .map(Arc::from)
        .ok_or_else(|| format!("--http needs a secret token in {TOKEN_VARIABLE}, of ASCII letters, digits and symbols without spaces"))
}

async fn authorize(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
    if request.headers().contains_key(ORIGIN) {
        StatusCode::FORBIDDEN.into_response()
    } else if bearer(request.headers()).is_some_and(|given| given.ct_eq(token.as_bytes()).into()) {
        next.run(request).await
    } else {
        (StatusCode::UNAUTHORIZED, [(WWW_AUTHENTICATE, CHALLENGE)]).into_response()
    }
}

fn bearer(headers: &HeaderMap) -> Option<&[u8]> {
    let (scheme, token) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then(|| token.trim_start_matches(' ').as_bytes())
}
