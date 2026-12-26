#![cfg(test)]

use editor_core::{Edit, Editor, LayerEdit, Project};
use serde_json::{Value, json};

fn summary(editor: &Editor) -> Value {
    serde_json::to_value(editor.summary()).expect("a summary as JSON")
}

#[test]
fn req_015_a_summary_lists_the_project_and_the_id_the_next_layer_will_get() {
    let mut editor = Editor::new(Project::new("星", 3, 2, &[[0; 4], [0x11, 0xAB, 0, 0xFF]]).expect("a project"));
    let layer = |number: usize, visible: bool| json!({"id": format!("layer-{number}"), "name": format!("Layer {number}"), "visible": visible, "locked": false});
    assert_eq!(
        summary(&editor),
        json!({"name": "星", "width": 3, "height": 2, "palette": ["#00000000", "#11AB00FF"], "layers": [layer(1, true)], "next_layer_id": "layer-2"}),
        "a new project"
    );
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add layer-2");
    editor.apply(Edit::Layer(1, LayerEdit::Delete)).expect("delete layer-2");
    editor.apply(Edit::Layer(0, LayerEdit::Visible(false))).expect("hide layer-1");
    let before = summary(&editor);
    assert_eq!((&before["layers"], &before["next_layer_id"]), (&json!([layer(1, false)]), &json!("layer-3")), "a used ID is not offered again");
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add another layer");
    assert_eq!(summary(&editor)["layers"][1]["id"], before["next_layer_id"], "the next layer gets the announced ID");
}

#[test]
fn req_015_the_next_layer_id_of_a_loaded_project_skips_the_ids_it_holds() {
    let json = Project::new("Star", 1, 1, &[[0; 4]]).expect("a project").to_json().expect("save").replace("layer-1", "layer-2");
    let mut editor = Editor::new(Project::from_json(json).expect("load"));
    assert_eq!(summary(&editor)["next_layer_id"], "layer-1", "the first free ID");
    editor.apply(Edit::Layer(0, LayerEdit::AddAbove)).expect("add layer-1");
    assert_eq!(summary(&editor)["next_layer_id"], "layer-3", "layer-2 is taken");
}
