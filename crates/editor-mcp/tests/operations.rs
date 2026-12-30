#![cfg(test)]

#[path = "common/calls.rs"]
mod calls;
mod common;

use calls::{at_revision, bottom, create_with_image, edit, first_image, folder_and_client, project, refused, refused_for, success};
use common::{Client, connect};
use serde_json::{Value, json};

const IMAGE: &str = "00000000-0000-4000-8000-000000000001";
const LAYER: &str = "00000000-0000-4000-8000-000000000002";
const FRAME: &str = "00000000-0000-4000-8000-000000000003";
const NEXT_FRAME: &str = "00000000-0000-4000-8000-000000000004";
const MAP: &str = "00000000-0000-4000-8000-000000000005";
const MAP_LAYER: &str = "00000000-0000-4000-8000-000000000006";

async fn rows(client: &Client, layer: &Value) -> Value {
    success(client, "get_pixels", &json!({"layer": layer, "x": 0, "y": 0, "width": 3, "height": 2})).await["rows"].clone()
}

#[tokio::test]
async fn req_012_one_call_adds_draws_names_cuts_and_places_what_its_earlier_operations_added() {
    let client = connect(&[]).await;
    success(&client, "create_project", &json!({"name": "Forest"})).await;
    let operations = json!([
        {"op": "add_image", "name": "Grass", "width": 2, "height": 1, "palette": ["#00000000", "#00FF00FF"], "id": IMAGE, "layer_id": LAYER, "frame_id": FRAME},
        {"op": "set_tile_size", "image": IMAGE, "tile_size": [1, 1]},
        {"op": "add_map", "name": "Field", "width": 2, "height": 1, "tile_size": [1, 1], "id": MAP, "layer_id": MAP_LAYER},
        {"op": "set_tiles", "layer": MAP_LAYER, "x": 0, "y": 0, "rows": [[2, 1]]},
        {"op": "update_layer", "layer": LAYER, "change": {"name": "Blades"}},
        {"op": "add_color", "rgba": "#FF0000FF"},
        {"op": "add_frame", "after": FRAME, "id": NEXT_FRAME},
        {"op": "update_frame", "frame": NEXT_FRAME, "change": {"duration_ms": 80}},
        {"op": "set_pixels", "frame": NEXT_FRAME, "layer": LAYER, "x": 0, "y": 0, "rows": ["0201"]},
    ]);
    let answer = edit(&client, "apply_operations", json!({"operations": operations})).await;
    let after = project(&client).await;
    assert_eq!(
        answer,
        json!({"revision": after["revision"], "can_undo": true, "can_redo": false, "added": [
            {"operation": 0, "image_id": IMAGE, "layer_id": LAYER, "frame_id": FRAME},
            {"operation": 2, "map_id": MAP, "layer_id": MAP_LAYER},
            {"operation": 5, "color_index": 2},
            {"operation": 6, "frame_id": NEXT_FRAME},
        ]}),
        "the state as after the last operation, and everything added"
    );
    let image = first_image(&after);
    assert_eq!(json!([image["layers"][0]["name"], image["frames"][1]["duration_ms"], after["maps"][0]["name"]]), json!(["Blades", 80, "Field"]));
    let drawn = json!({"frame": NEXT_FRAME, "layer": LAYER, "x": 0, "y": 0, "width": 2, "height": 1});
    assert_eq!(success(&client, "get_pixels", &drawn).await["rows"], json!(["0201"]), "drawn in the new frame");
    let placed = json!({"layer": MAP_LAYER, "x": 0, "y": 0, "width": 2, "height": 1});
    assert_eq!(success(&client, "get_tiles", &placed).await["rows"], json!([[2, 1]]), "placed on the new map");
    let nothing = edit(&client, "apply_operations", json!({"operations": []})).await;
    assert_eq!((&nothing["revision"], &nothing["added"]), (&after["revision"], &json!([])), "no operations change nothing");
}

#[tokio::test]
async fn req_010_and_017_a_layer_gets_its_name_and_a_frame_its_time_in_the_call_that_adds_it() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let (layer, frame) = (bottom(&created).clone(), first_image(&created)["frames"][0]["id"].clone());
    edit(&client, "add_layer", json!({"above": layer, "name": "Sky"})).await;
    edit(&client, "add_frame", json!({"after": frame, "duration_ms": 250})).await;
    edit(&client, "add_frame", json!({"after": frame, "duplicate": true, "duration_ms": 80})).await;
    let listed = async || {
        let project = project(&client).await;
        let values = |list: &str, key: &str| first_image(&project)[list].as_array().expect("a list").iter().map(|item| item[key].clone()).collect::<Vec<_>>();
        json!([values("layers", "name"), values("frames", "duration_ms")])
    };
    assert_eq!(listed().await, json!([["Layer 1", "Sky"], [100, 80, 250]]));
    for (tool, arguments, error, reason) in [
        ("add_layer", json!({"above": layer, "name": " "}), "InvalidLayerName", "non-whitespace"),
        ("add_layer", json!({"above": layer, "name": "a".repeat(301)}), "NameTooLong", "300"),
        ("add_frame", json!({"after": frame, "duration_ms": 0}), "InvalidInput", "1 to 60000"),
        ("add_frame", json!({"after": frame, "duplicate": true, "duration_ms": 60_001}), "InvalidInput", "1 to 60000"),
        ("add_frame", json!({"after": frame, "duration_ms": -1}), "InvalidInput", "-1"),
    ] {
        refused_for(&client, tool, arguments, error, &[reason]).await;
    }
    edit(&client, "undo", json!({"steps": 3})).await;
    assert_eq!(listed().await, json!([["Layer 1"], [100]]), "each addition is one step");
    edit(&client, "redo", json!({"steps": 3})).await;
    assert_eq!(listed().await, json!([["Layer 1", "Sky"], [100, 80, 250]]));
}

#[tokio::test]
async fn req_005_undo_takes_back_the_operations_of_one_call_one_by_one() {
    let client = connect(&[]).await;
    let layer = bottom(&create_with_image(&client, false).await).clone();
    let point = |x: u32| json!({"op": "draw_line", "layer": layer, "from": [x, 0], "to": [x, 0], "color": 1});
    edit(&client, "apply_operations", json!({"operations": [point(0), point(1), point(2)]})).await;
    for (tool, row, can_undo) in
        [("undo", "010100", true), ("undo", "010000", true), ("redo", "010100", true), ("undo", "010000", true), ("undo", "000000", false)]
    {
        let answer = edit(&client, tool, json!({})).await;
        assert_eq!((rows(&client, &layer).await, &answer["can_undo"]), (json!([row, "000000"]), &json!(can_undo)), "{tool}");
    }
}

#[tokio::test]
async fn req_005_undo_and_redo_take_as_many_steps_as_asked_for_or_as_there_are() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let (image, layer) = (&first_image(&created)["id"], bottom(&created));
    let point = |x: u32| json!({"op": "draw_line", "layer": layer, "from": [x, 0], "to": [x, 0], "color": 1});
    for tool in ["undo", "redo"] {
        refused_for(&client, tool, json!({"steps": 3}), "HistoryEmpty", &[]).await;
    }
    edit(&client, "apply_operations", json!({"operations": [point(0), point(1), point(1), point(2)]})).await;
    for (tool, arguments, taken, row) in [
        ("undo", json!({"steps": 2}), 2, "010000"),
        ("redo", json!({"steps": 1}), 1, "010100"),
        ("redo", json!({"steps": 5}), 1, "010101"),
        ("undo", json!({}), 1, "010100"),
        ("undo", json!({"steps": u32::MAX}), 2, "000000"),
        ("redo", json!({"steps": 3}), 3, "010101"),
    ] {
        let before = project(&client).await;
        for steps in [json!(0), json!(-1), json!(1.5), json!("2"), json!(u64::from(u32::MAX) + 1)] {
            refused_for(&client, tool, json!({"steps": steps}), "InvalidInput", &[]).await;
        }
        let answer = edit(&client, tool, arguments.clone()).await;
        let number = |revision: &Value| revision.as_str().and_then(|text| text.split_once('-')).and_then(|(_, number)| number.parse::<u32>().ok());
        let revision = &answer["revision"];
        assert_eq!(number(revision), number(&before["revision"]).map(|number| number + taken), "{tool} {arguments}: each step raises the revision");
        assert_eq!(
            answer,
            json!({"revision": revision, "can_undo": row != "000000", "can_redo": row != "010101", "image_id": image, "steps": taken}),
            "{tool} {arguments}: the steps really taken"
        );
        assert_eq!(rows(&client, layer).await, json!([row, "000000"]), "{tool} {arguments}");
    }
}

#[tokio::test]
async fn req_012_added_colors_have_the_indices_from_when_their_operation_was_applied() {
    let client = connect(&[]).await;
    create_with_image(&client, false).await;
    let add = |rgba: &str| json!({"op": "add_color", "rgba": rgba});
    let operations = json!([add("#FF0000FF"), add("#00FF00FF"), {"op": "delete_color", "index": 2}]);
    let answer = edit(&client, "apply_operations", json!({"operations": operations})).await;
    assert_eq!(answer["added"], json!([{"operation": 0, "color_index": 2}, {"operation": 1, "color_index": 3}]), "not moved by the deletion");
    assert_eq!(first_image(&project(&client).await)["palette"], json!(["#00000000", "#334455FF", "#00FF00FF"]), "the second one is at 2 by now");
}

#[tokio::test]
async fn req_028_a_refused_operation_takes_back_those_before_it_and_keeps_undo_and_redo() {
    let client = connect(&[]).await;
    let created = create_with_image(&client, false).await;
    let layer = bottom(&created);
    let fill = |color: u8| json!({"op": "flood_fill", "layer": layer, "at": [0, 0], "color": color});
    for x in [0, 1] {
        edit(&client, "draw_line", json!({"layer": layer, "from": [x, 0], "to": [x, 0], "color": 1})).await;
    }
    edit(&client, "undo", json!({})).await;
    let before = project(&client).await;
    let rename = json!({"op": "rename_project", "name": "Galaxy"});
    let cases = [
        (fill(2), "IndexOutsidePalette", "palette"),
        (json!({"op": "undo"}), "InvalidInput", "unknown variant `undo`"),
        (json!({"op": "flood_fill", "layer": layer, "at": [0, 0], "color": 1, "expected_revision": before["revision"]}), "InvalidInput", "expected_revision"),
        (json!({"name": "Galaxy"}), "InvalidInput", "op"),
        (json!("undo"), "InvalidInput", "a JSON object"),
    ];
    for (wrong, kind, reason) in cases {
        let error = refused(&client, "apply_operations", json!({"operations": [fill(1), rename, wrong, {}]})).await;
        assert_eq!((&error["error"], &error["operation"]), (&json!(kind), &json!(2)), "{wrong}: {error}");
        assert!(error["message"].as_str().is_some_and(|message| message.contains(reason)), "{wrong}: {error}");
        assert_eq!(rows(&client, layer).await, json!(["010000", "000000"]), "{wrong} takes back the fill");
    }
    edit(&client, "redo", json!({})).await;
    assert_eq!(rows(&client, layer).await, json!(["010100", "000000"]), "the redo from before");
    edit(&client, "undo", json!({})).await;
    edit(&client, "undo", json!({})).await;
    assert_eq!(rows(&client, layer).await, json!(["000000", "000000"]), "the undo from before");
}

#[tokio::test]
async fn req_028_images_and_maps_are_deleted_only_by_their_own_tools() {
    let (_folder, client) = folder_and_client().await;
    let created = create_with_image(&client, false).await;
    let map = edit(&client, "add_map", json!({"name": "Field", "width": 1, "height": 1, "tile_size": [1, 1]})).await["map_id"].clone();
    edit(&client, "save_project", json!({"path": "star.chiyogami.json"})).await;
    let first = json!({"op": "rename_project", "name": "Galaxy"});
    for deletion in [
        json!({"op": "delete_image", "image": first_image(&created)["id"]}),
        json!({"op": "delete_map", "map": map}),
        json!({"op": "delete_map", "map": map, "discard_changes": true}),
    ] {
        let tool = deletion["op"].as_str().expect("a name");
        for operations in [json!([deletion]), json!([first, deletion])] {
            let number = operations.as_array().map(|operations| operations.len() - 1);
            let error = refused(&client, "apply_operations", json!({"operations": operations})).await;
            assert_eq!((&error["error"], &error["operation"]), (&json!("InvalidInput"), &json!(number)), "{error}");
            assert!(error["message"].as_str().is_some_and(|message| message.contains(&format!("call {tool} on its own"))), "the way out: {error}");
        }
    }
    for index in [20, 24] {
        let error = refused(&client, "apply_operations", json!({"operations": [{"op": index, "image": first_image(&created)["id"], "map": map}]})).await;
        assert_eq!(error["error"], "InvalidInput", "an operation has a name, not a number: {error}");
    }
}

#[tokio::test]
async fn req_028_the_pixel_visits_of_one_call_are_added_up() {
    let client = connect(&[]).await;
    success(&client, "create_project", &json!({"name": "Sky"})).await;
    let image = json!({"op": "add_image", "name": "Sky", "width": 1024, "height": 1024, "palette": ["#00000000"], "layer_id": LAYER});
    let fill = json!({"op": "flood_fill", "layer": LAYER, "at": [0, 0], "color": 0});
    let mut operations = [vec![image], vec![fill.clone(); 7]].concat();
    operations.push(json!({"op": "draw_line", "layer": LAYER, "from": [0, 0], "to": [0, 0], "color": 0}));
    let error = refused(&client, "apply_operations", json!({"operations": operations})).await;
    assert_eq!((&error["error"], &error["operation"]), (&json!("ResourceLimit"), &json!(8)), "one visit over 8,388,608");
    operations.pop();
    edit(&client, "apply_operations", json!({"operations": operations})).await;
}

#[tokio::test]
async fn req_012_a_wrong_list_of_operations_is_refused_before_the_revision_is_looked_at() {
    let client = connect(&[]).await;
    create_with_image(&client, false).await;
    refused_for(&client, "apply_operations", json!({"operations": {}}), "InvalidInput", &["expected an array of at most 10000"]).await;
    let current = project(&client).await;
    for operations in [json!({}), json!(null), json!([{"op": "delete_map"}])] {
        let arguments = at_revision(json!({"operations": operations}), &json!("7"));
        assert_eq!(calls::failure(&client, "apply_operations", &arguments).await["error"], "InvalidInput", "{operations}");
    }
    assert_eq!(project(&client).await, current, "nothing changed");
}
