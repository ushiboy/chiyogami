use editor_core::{Editor, NewImage, Project};

pub fn project_with_image(name: &str, width: u32, height: u32, colors: &[[u8; 4]]) -> Project {
    let mut editor = Editor::new(Project::new(name).expect("a project"));
    editor.add_image(NewImage { name: "Image 1", width, height, colors, id: None, layer: None, frame: None }).expect("first image");
    editor.project().clone()
}
