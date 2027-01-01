#![cfg(test)]

mod common;

use std::process::{Command, Stdio};

use common::connect;

#[tokio::test]
async fn the_server_introduces_itself_as_chiyogami() {
    let client = connect(&[]).await;

    let info = client.peer_info().expect("the server answered initialize");

    assert_eq!(info.server_info.as_ref().map(|server| server.name.as_str()), Some("chiyogami"), "the server names itself, not the SDK");
}

#[test]
fn req_012_the_version_is_printed_on_request() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp")).arg(flag).stdin(Stdio::null()).output().expect("run");
        let text = String::from_utf8_lossy(&output.stdout);
        assert_eq!((output.status.code(), text.as_ref()), (Some(0), concat!("chiyogami-mcp ", env!("CARGO_PKG_VERSION"), "\n")), "{flag}");
    }
}

#[test]
fn req_012_the_version_with_any_other_argument_is_a_usage_error() {
    for arguments in
        [["--allow-origin", "--version"].as_slice(), &["--dir", "-V"], &["--dir", ".", "--version"], &["--version", "--dir", "."], &["--version", "-V"]]
    {
        let output = Command::new(env!("CARGO_BIN_EXE_chiyogami-mcp")).args(arguments).stdin(Stdio::null()).output().expect("run");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains("usage"), "{arguments:?}: {stderr}");
        assert_eq!(output.stdout, b"", "{arguments:?}: no version is printed");
    }
}
