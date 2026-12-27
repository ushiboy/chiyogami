use serde::Serialize;

use crate::{
    ChangeSet, Editor, FrameId, Image, ImageId, Layer,
    model::{FrameRange, json::colors},
};

#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    name: String,
    images: Vec<ImageSummary>,
}

/// The layers run from the bottom up.
#[derive(Debug, Serialize)]
struct ImageSummary {
    id: ImageId,
    name: String,
    width: u32,
    height: u32,
    #[serde(serialize_with = "colors::serialize")]
    palette: Vec<[u8; 4]>,
    layers: Vec<Layer>,
    frames: Vec<FrameSummary>,
    ranges: Vec<FrameRange>,
}

impl From<&Image> for ImageSummary {
    fn from(image: &Image) -> Self {
        Self {
            id: image.id(),
            name: image.name().to_owned(),
            width: image.width(),
            height: image.height(),
            palette: image.colors().to_vec(),
            layers: image.layers().to_vec(),
            frames: image.frames.iter().map(|frame| FrameSummary { id: frame.id, duration_ms: frame.duration_ms }).collect(),
            ranges: image.ranges().to_vec(),
        }
    }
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
        ProjectSummary { name: project.name().to_owned(), images: project.images().iter().map(ImageSummary::from).collect() }
    }
}
