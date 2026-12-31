use editor_core::{Edit, Editor, LayerEdit, NewImage, Project};

pub const LARGEST_JSON: usize = 16 * 1024 * 1024;

pub fn editor_with_json_room(room: usize) -> Editor {
    let mut editor = Editor::new(Project::new("Star").expect("a large project"));
    editor
        .add_image(NewImage { name: "Image 1", width: 1004, height: 928, colors: &[[0; 4], [255, 0, 0, 255]], id: None, layer: None, frame: None })
        .expect("a large image");
    for _ in 1..9 {
        editor.apply(0, Edit::Layer(0, LayerEdit::AddAbove { id: None, name: None })).expect("nine layers of 931,712 pixels");
    }
    let mut filler = LARGEST_JSON - room - editor.project().to_json().expect("measure").len();
    for layer in 0..9 {
        let added = filler.min(280 * r"\u0000".len());
        let name = "\0".repeat(added / r"\u0000".len()) + &"x".repeat("Layer 1".len() + added % r"\u0000".len());
        editor.apply(0, Edit::Layer(layer, LayerEdit::Rename(&name))).expect("a longer name");
        filler -= added;
    }
    assert_eq!(editor.project().to_json().expect("save").len(), LARGEST_JSON - room, "only the wanted room is left");
    editor
}
