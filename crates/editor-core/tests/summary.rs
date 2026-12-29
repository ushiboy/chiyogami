#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;
#[path = "common/project.rs"]
mod project;

use editor_core::{Edit, Editor, LayerEdit, NewImage, Project};
use ids::{known_ids, known_project};
use serde_json::{Value, json};

#[test]
fn req_015_a_summary_lists_the_project_and_its_layers() {
    let mut editor = Editor::new(known_project(&project::project_with_image("星", 3, 2, &[[0; 4], [0x11, 0xAB, 0, 0xFF]])));
    editor.apply(0, Edit::Layer(0, LayerEdit::Visible(false))).expect("hide the layer");
    assert_eq!(
        serde_json::to_value(editor.summary()).expect("a summary as JSON"),
        json!({
            "name": "星",
            "images": [{
                "id": known_ids("image-1"), "name": "Image 1", "width": 3, "height": 2, "palette": ["#00000000", "#11AB00FF"],
                "frames": [{"id": known_ids("frame-1"), "duration_ms": 100}],
                "ranges": [],
                "layers": [{"id": known_ids("layer-1"), "name": "Layer 1", "visible": false, "locked": false}]
            }]
        }),
        "nothing else is told"
    );
}

#[test]
fn req_015_a_summary_lists_every_image_in_its_order_with_its_own_size_and_palette() {
    let mut editor = Editor::new(project::project_with_image("Town", 1, 1, &[[0; 4]]));
    let tree = NewImage { name: "Tree", width: 3, height: 2, colors: &[[0; 4], [9; 4]], id: None, layer: None, frame: None };
    editor.add_image(tree).expect("a second image");
    let summary = serde_json::to_value(editor.summary()).expect("a summary as JSON");
    let facts: Vec<_> = summary["images"].as_array().expect("images").iter().map(|image| ["id", "name", "width", "palette"].map(|key| &image[key])).collect();
    let [first, second] = [0, 1].map(|index| json!(editor.project().images()[index].id()));
    assert_eq!(json!(facts), json!([[first, "Image 1", 1, ["#00000000"]], [second, "Tree", 3, ["#00000000", "#09090909"]]]));
}

#[test]
fn req_006_every_new_project_gets_ids_of_its_own() {
    let ids = || {
        let json = project::project_with_image("Star", 1, 1, &[[0; 4]]).to_json().expect("save");
        let document: Value = serde_json::from_str(&json).expect("JSON");
        ["/id", "/images/0/id", "/images/0/layers/0/id", "/images/0/frames/0/id"]
            .map(|path| document.pointer(path).and_then(Value::as_str).expect("an ID").to_owned())
    };
    let mut all = [ids(), ids()].concat();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 8, "no two are equal");
    assert!(all.iter().all(|id| id.len() == 36 && id.as_bytes()[14] == b'4'), "random UUIDs: {all:?}");
}

#[test]
fn req_017_a_summary_lists_every_frame_with_its_duration_and_the_named_ranges() {
    let [first, second] = ["frame-1", "frame-2"].map(known_ids);
    let project = known_project(&project::project_with_image("Walk", 1, 1, &[[0; 4]]));
    let mut document: Value = serde_json::from_str(&project.to_json().expect("save")).expect("JSON");
    let image = &mut document["images"][0];
    let mut frame = image["frames"][0].clone();
    (frame["id"], frame["duration_ms"]) = (json!(second), json!(80));
    image["frames"].as_array_mut().expect("frames").push(frame);
    image["ranges"] = json!([{"name": "walk", "from": first, "to": second}]);
    let editor = Editor::new(Project::from_json(document.to_string()).expect("two frames"));
    let summary = serde_json::to_value(editor.summary()).expect("a summary as JSON");
    assert_eq!(summary["images"][0]["frames"], json!([{"id": first, "duration_ms": 100}, {"id": second, "duration_ms": 80}]), "in playing order");
    assert_eq!(summary["images"][0]["ranges"], json!([{"name": "walk", "from": first, "to": second}]), "both ends by ID");
}
