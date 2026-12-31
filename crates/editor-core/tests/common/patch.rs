use editor_core::{EditScope, Editor, Patch, Project, Rejection};

pub fn apply_patch(project: Project, json: impl AsRef<[u8]>) -> Result<Editor, Rejection> {
    let (editor, ..) = Editor::new(project).apply_patch(Patch::from_json(json)?, EditScope::Project)?;
    Ok(editor)
}
