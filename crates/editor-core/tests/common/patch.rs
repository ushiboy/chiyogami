use editor_core::{Editor, Patch, Project, Rejection};

pub trait ApplyPatch {
    fn apply_patch(self, json: impl AsRef<[u8]>) -> Result<Project, Rejection>;
}

impl ApplyPatch for Project {
    fn apply_patch(self, json: impl AsRef<[u8]>) -> Result<Project, Rejection> {
        let (editor, _) = Editor::new(self).apply_patch(Patch::from_json(json)?)?;
        Ok(editor.project().clone())
    }
}
