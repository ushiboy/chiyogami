use serde::Serialize;

use crate::{
    ChangeSet, Editor, FrameId, Layer,
    model::{FrameRange, json::colors},
};

/// The layers run from the bottom up.
#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    name: String,
    width: u32,
    height: u32,
    #[serde(serialize_with = "colors::serialize")]
    palette: Vec<[u8; 4]>,
    layers: Vec<Layer>,
    frames: Vec<FrameSummary>,
    ranges: Vec<FrameRange>,
}

#[derive(Debug, Serialize)]
struct FrameSummary {
    id: FrameId,
    duration_ms: u32,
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

    pub fn summary(&self) -> ProjectSummary {
        let project = self.project();
        ProjectSummary {
            name: project.name().to_owned(),
            width: project.width(),
            height: project.height(),
            palette: project.colors().to_vec(),
            layers: project.layers().to_vec(),
            frames: project.image.frames.iter().map(|frame| FrameSummary { id: frame.id, duration_ms: frame.duration_ms }).collect(),
            ranges: project.image.ranges.clone(),
        }
    }
}
