use serde_json::json;

use crate::{
    calls::call,
    common::{Client, within},
};

pub async fn until_the_server_answers_itself(client: &Client) {
    within(async { while call(client, "get_project", &json!({})).await.is_error == Some(true) {} }).await;
}
