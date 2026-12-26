#![cfg(test)]

mod common;

use common::connect;

#[tokio::test]
async fn the_server_introduces_itself_as_chiyogami() {
    let client = connect(&[]).await;

    let info = client.peer_info().expect("the server answered initialize");

    assert_eq!(info.server_info.as_ref().map(|server| server.name.as_str()), Some("chiyogami"), "the server names itself, not the SDK");
}
