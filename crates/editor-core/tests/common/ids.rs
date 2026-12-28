use editor_core::Project;
use serde_json::Value;

const IDS: [(&str, &str); 13] = [
    ("project-1", "7ef25b72-e430-4777-b083-a3eceed53a96"),
    ("image-1", "9de102c3-2d79-4e06-b13a-18b7d412f71c"),
    ("image-2", "ab7f0e7a-8cab-4bc0-8e64-9aa9cfd81fd1"),
    ("frame-1", "8ae226ed-b6a8-4695-adfa-cba293d36485"),
    ("frame-2", "b1f7c0de-52a4-4f0e-9a3c-6d2e8f417a90"),
    ("frame-3", "5c1d9b0e-3f7a-4d52-8b6e-0a94c7e2d185"),
    ("layer-1", "e3a8447a-d4c1-4dbb-bd57-2d0acce10ac4"),
    ("layer-2", "84a3ed87-a6c9-4b91-991f-aa967e1946c8"),
    ("layer-3", "d02b6f43-97e8-4c1a-a5d4-3e8f1b7c6029"),
    ("map-1", "2b6e0d1c-7a43-4f58-9c0e-51d8f3a7b264"),
    ("map-2", "6d0a94e7-c2b8-4e13-b5f1-0e7c3d8a9f42"),
    ("layer-4", "f04c9a72-1e5b-4d36-8a91-c7b2e6d03f58"),
    ("layer-9", "45ec890c-788e-4a34-bfa7-7bd9ac8cd36b"),
];

pub fn known_ids(json: &str) -> String {
    IDS.iter().fold(json.to_owned(), |text, (name, id)| text.replace(name, id))
}

pub fn known_project(project: &Project) -> Project {
    let mut document: Value = serde_json::from_str(&project.to_json().expect("save")).expect("JSON");
    for (path, name) in [
        ("/id", "project-1"),
        ("/images/0/id", "image-1"),
        ("/images/0/layers/0/id", "layer-1"),
        ("/images/0/frames/0/id", "frame-1"),
        ("/images/0/frames/0/cels/0/layer_id", "layer-1"),
    ] {
        *document.pointer_mut(path).expect("an ID") = known_ids(name).into();
    }
    Project::from_json(document.to_string()).expect("the same project with known IDs")
}
