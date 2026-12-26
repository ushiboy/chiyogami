use editor_core::{Editor, EditorError, EditorState, LayerId, Operation, Project, Read, Reading, Rejection};
use serde::Serialize;

use crate::tools::{Change, FileTool, HistoryTool};

#[derive(Default)]
pub struct Session {
    editor: Option<Editor>,
}

impl Session {
    pub fn read(&mut self, read: Read) -> Result<Answer, Reason> {
        answer(self.editor()?, read)
    }

    pub fn change(&mut self, revision: &str, change: Change) -> Result<Answer, Reason> {
        let editor = self.editor()?;
        editor.expect_revision(revision)?;
        let layer_id = matches!(change, Change::Edit(Operation::AddLayer { .. })).then(|| editor.next_layer_id());
        let color_index = matches!(change, Change::Edit(Operation::AddColor { .. })).then(|| editor.project().colors().len());
        match change {
            Change::Edit(operation) => operation.apply(editor)?,
            Change::History(HistoryTool::Undo {}) => editor.undo()?,
            Change::History(HistoryTool::Redo {}) => editor.redo()?,
        };
        Ok(Answer::Changed { state: editor.state(), layer_id, color_index })
    }

    /// `session_number` is a new random number that tells the revisions of the opened project from those of every other one.
    pub fn open(&mut self, tool: FileTool, session_number: u32) -> Result<Answer, Reason> {
        let FileTool::CreateProject { name, width, height, palette, discard_changes } = tool;
        if !discard_changes && self.editor.as_ref().is_some_and(has_unsaved_changes) {
            return Err(Reason::Session {
                error: SessionError::UnsavedChanges,
                message: "the open project has unsaved changes; pass discard_changes: true only if they may be lost",
            });
        }
        let editor = Editor::with_session(Project::new(&name, width, height, &palette)?, session_number);
        answer(self.editor.insert(editor), Read::GetProject {})
    }

    pub fn refusal(&self, reason: Reason) -> Refusal {
        Refusal { reason, revision: self.editor.as_ref().map(Editor::revision_token) }
    }

    fn editor(&mut self) -> Result<&mut Editor, Reason> {
        self.editor.as_mut().ok_or(Reason::Session { error: SessionError::NoProject, message: "no project is open; create one with create_project" })
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Answer {
    Project {
        #[serde(flatten)]
        project: Reading,
        unsaved_changes: bool,
    },
    Reading(Reading),
    Changed {
        #[serde(flatten)]
        state: EditorState,
        #[serde(skip_serializing_if = "Option::is_none")]
        layer_id: Option<LayerId>,
        #[serde(skip_serializing_if = "Option::is_none")]
        color_index: Option<usize>,
    },
}

impl Answer {
    pub fn png(&self) -> Option<&[u8]> {
        match self {
            Self::Reading(Reading::Image { png, .. }) => Some(png),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub struct Refusal {
    #[serde(flatten)]
    reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Reason {
    Core(Rejection),
    Session { error: SessionError, message: &'static str },
}

impl From<Rejection> for Reason {
    fn from(rejection: Rejection) -> Self {
        Self::Core(rejection)
    }
}

impl From<EditorError> for Reason {
    fn from(error: EditorError) -> Self {
        Self::Core(error.into())
    }
}

#[derive(Serialize)]
pub enum SessionError {
    NoProject,
    UnsavedChanges,
}

fn answer(editor: &Editor, read: Read) -> Result<Answer, Reason> {
    Ok(match editor.read(read)? {
        project @ Reading::Project { .. } => Answer::Project { project, unsaved_changes: has_unsaved_changes(editor) },
        reading => Answer::Reading(reading),
    })
}

const fn has_unsaved_changes(editor: &Editor) -> bool {
    editor.revision() > 0
}
