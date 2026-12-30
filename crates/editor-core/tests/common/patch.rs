use editor_core::{Editor, Patch, Project, Rejection};

pub fn apply_patch(project: Project, json: impl AsRef<[u8]>) -> Result<Editor, Rejection> {
    let (editor, _) = Editor::new(project).apply_patch(Patch::from_json(json)?)?;
    Ok(editor)
}
