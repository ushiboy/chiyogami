use serde::Serialize;

use crate::{Editor, Layer, LayerId, model::json::colors};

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

impl Editor {
    pub fn summary(&self) -> ProjectSummary {
        let project = self.project();
        ProjectSummary {
            name: project.name().to_owned(),
            width: project.width(),
            height: project.height(),
            palette: project.colors().to_vec(),
            layers: project.layers().to_vec(),
            next_layer_id: LayerId::numbered(self.next_layer_number()),
        }
    }
}
