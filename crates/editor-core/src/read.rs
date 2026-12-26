use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{
    Editor, EditorError, EditorState, FrameId, LayerId, ProjectSummary, Rect, Rejection,
    model::{LIMITS, json::pixels::hex},
};

/// A JSON array of tools as MCP lists them. `inputSchema` describes the fields of [`Read`] without `op`, which holds the name of the tool.
pub const READ_TOOLS: &str = include_str!("read_tools.json");

/// One question about the committed project, received as JSON.
/// An omitted range of `PreviewImage` reaches to the edges of the image, and an omitted `scale` is the largest one allowed.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Read {
    GetProject {},
    GetPixels { frame: Option<FrameId>, layer: LayerId, x: u32, y: u32, width: NonZeroU32, height: NonZeroU32 },
    PreviewImage { frame: Option<FrameId>, x: Option<u32>, y: Option<u32>, width: Option<NonZeroU32>, height: Option<NonZeroU32>, scale: Option<NonZeroU32> },
}

/// Serializes to the JSON answer. The PNG travels beside it and is left out.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Reading {
    Project {
        #[serde(flatten)]
        state: EditorState,
        #[serde(flatten)]
        summary: ProjectSummary,
    },
    Pixels {
        revision: String,
        rows: Vec<String>,
    },
    Image {
        #[serde(skip)]
        png: Vec<u8>,
        revision: String,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        scale: u32,
    },
}

impl Editor {
    pub fn read(&self, read: Read) -> Result<Reading, Rejection> {
        let project = self.project();
        let revision = self.revision_token();
        match read {
            Read::GetProject {} => Ok(Reading::Project { state: self.state(), summary: self.summary() }),
            Read::GetPixels { frame, layer, x, y, width, height } => {
                let layer = project.pixels(project.cel_position(frame, layer)?).ok_or(EditorError::InvalidReference)?;
                let rect = Rect { x, y, width: width.get(), height: height.get() };
                match rect.area(project) {
                    Ok(pixels) if pixels <= LIMITS.batch_commands => {}
                    Ok(_) | Err(EditorError::ResourceLimit) => {
                        let message = format!(
                            "at most {} pixels can be read at once, and at most {} on each side; read a smaller area",
                            LIMITS.batch_commands, LIMITS.side_px
                        );
                        return Err(Rejection::new(EditorError::ResourceLimit, message));
                    }
                    Err(error) => return Err(error.into()),
                }
                let columns = x as usize..(x + rect.width) as usize;
                let rows = layer.chunks(project.width() as usize).skip(y as usize).take(rect.height as usize);
                Ok(Reading::Pixels { revision, rows: rows.map(|row| hex(&row[columns.clone()])).collect() })
            }
            Read::PreviewImage { frame, x, y, width, height, scale } => {
                let frame = project.frame_position(frame)?;
                let (x, width) = span(x, width, project.width());
                let (y, height) = span(y, height, project.height());
                let rect = Rect { x, y, width, height };
                rect.area(project).map_err(|error| match error {
                    EditorError::ResourceLimit => {
                        Rejection::new(error, format!("a preview is at most {} pixels on each side; preview a smaller area", LIMITS.preview_side_px))
                    }
                    _ => error.into(),
                })?;
                let largest = LIMITS.preview_side_px / width.max(height);
                let scale = scale.map_or(largest, NonZeroU32::get);
                if scale > largest {
                    let message = format!(
                        "a preview is at most {} pixels on each side, so this area allows a scale up to {largest}; lower the scale or preview a smaller area",
                        LIMITS.preview_side_px
                    );
                    return Err(Rejection::new(EditorError::ResourceLimit, message));
                }
                Ok(Reading::Image { png: project.preview_png(frame, rect, scale)?, revision, x, y, width, height, scale })
            }
        }
    }
}

fn span(start: Option<u32>, length: Option<NonZeroU32>, side: u32) -> (u32, u32) {
    let start = start.unwrap_or(0);
    (start, length.map_or(side.saturating_sub(start).max(1), NonZeroU32::get))
}
