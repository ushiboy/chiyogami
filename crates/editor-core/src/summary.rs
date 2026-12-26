use serde::Serialize;

use crate::{ChangeSet, Editor, Layer, LayerId, model::json::colors};

/// What a caller needs to know before editing a project. The layers run from the bottom up.
#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    name: String,
    width: u32,
    height: u32,
    #[serde(serialize_with = "colors::serialize")]
    palette: Vec<[u8; 4]>,
    layers: Vec<Layer>,
    next_layer_id: LayerId,
}

/// What a caller needs to know after every step: the revision to send next and which way the history can go.
#[derive(Debug, Serialize)]
pub struct EditorState {
    revision: String,
    can_undo: bool,
    can_redo: bool,
}

impl Editor {
    pub fn state(&self) -> EditorState {
        let ChangeSet { can_undo, can_redo, .. } = self.change_set();
        EditorState { revision: self.revision_token(), can_undo, can_redo }
    }

    pub fn next_layer_id(&self) -> LayerId {
        LayerId::numbered(self.next_layer_number())
    }

    pub fn summary(&self) -> ProjectSummary {
        let project = self.project();
        ProjectSummary {
            name: project.name().to_owned(),
            width: project.width(),
            height: project.height(),
            palette: project.colors().to_vec(),
            layers: project.layers().to_vec(),
            next_layer_id: self.next_layer_id(),
        }
    }
}
