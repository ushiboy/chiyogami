use std::time::Duration;

use rmcp::{RoleClient, ServiceExt, service::RunningService, transport::TokioChildProcess};
use tokio::{process::Command, time::timeout};

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);

pub type Client = RunningService<RoleClient, ()>;

pub async fn connect(arguments: &[&str]) -> Client {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp"));
    command.args(arguments);
    connect_to(command).await
}

pub async fn connect_to(command: Command) -> Client {
    let transport = TokioChildProcess::new(command).expect("spawn the server");
    within(().serve(transport)).await.expect("initialize over stdio")
}

pub async fn within<T>(step: impl Future<Output = T>) -> T {
    timeout(RESPONSE_TIMEOUT, step).await.expect("the server answers within the timeout")
}
