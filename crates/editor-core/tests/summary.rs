#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;

use editor_core::{Edit, Editor, LayerEdit, Project};
use ids::{known_ids, known_project};
use serde_json::{Value, json};

#[test]
fn req_015_a_summary_lists_the_project_and_its_layers() {
    let mut editor = Editor::new(known_project(&Project::new("星", 3, 2, &[[0; 4], [0x11, 0xAB, 0, 0xFF]]).expect("a project")));
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide the layer");
    assert_eq!(
        serde_json::to_value(editor.summary()).expect("a summary as JSON"),
        json!({
            "name": "星", "width": 3, "height": 2, "palette": ["#00000000", "#11AB00FF"],
            "frames": [{"id": known_ids("frame-1")}],
            "layers": [{"id": known_ids("layer-1"), "name": "Layer 1", "visible": false, "locked": false}]
        }),
        "nothing else is told"
    );
}

#[test]
fn req_006_every_new_project_gets_ids_of_its_own() {
    let ids = || {
        let json = Project::new("Star", 1, 1, &[[0; 4]]).expect("a project").to_json().expect("save");
        let document: Value = serde_json::from_str(&json).expect("JSON");
        ["/id", "/palettes/0/id", "/images/0/id", "/images/0/layers/0/id", "/images/0/frames/0/id"]
            .map(|path| document.pointer(path).and_then(Value::as_str).expect("an ID").to_owned())
    };
    let mut all = [ids(), ids()].concat();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 10, "no two are equal");
    assert!(all.iter().all(|id| id.len() == 36 && id.as_bytes()[14] == b'4'), "random UUIDs: {all:?}");
}
