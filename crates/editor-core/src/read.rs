use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

use crate::{
    Editor, EditorError, EditorState, FrameId, ImageId, LayerId, ProjectSummary, Rect, Rejection,
    grid::{Grid, Size},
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
    GetPixels {
        frame: Option<FrameId>,
        layer: LayerId,
        x: u32,
        y: u32,
        width: NonZeroU32,
        height: NonZeroU32,
    },
    PreviewImage {
        image: Option<ImageId>,
        #[cfg_attr(feature = "schemars", schemars(with = "Option<String>"))]
        frame: Option<FrameChoice>,
        x: Option<u32>,
        y: Option<u32>,
        width: Option<NonZeroU32>,
        height: Option<NonZeroU32>,
        scale: Option<NonZeroU32>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
pub enum FrameChoice {
    All,
    One(FrameId),
}

impl TryFrom<String> for FrameChoice {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text == "all" {
            return Ok(Self::All);
        }
        text.parse().map(Self::One).map_err(|error| format!("frame must be \"all\" or a frame ID from get_project, a UUID: {error}"))
    }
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
        /// Present when every frame was asked for.
        #[serde(skip_serializing_if = "Option::is_none")]
        frames: Option<Vec<ShownFrame>>,
    },
}

/// `position` counts from 0 in playing order, and `at` is the top-left corner of the frame in the PNG.
#[derive(Debug, Serialize)]
pub struct ShownFrame {
    id: FrameId,
    position: usize,
    at: [u32; 2],
    duration_ms: u32,
}

impl Editor {
    pub fn read(&self, read: Read) -> Result<Reading, Rejection> {
        let project = self.project();
        let revision = self.revision_token();
        match read {
            Read::GetProject {} => Ok(Reading::Project { state: self.state(), summary: self.summary() }),
            Read::GetPixels { frame, layer, x, y, width, height } => {
                let (image_index, cel) = project.cel_position(frame, layer)?;
                let image = &project.images()[image_index];
                let layer = image.pixels(cel).ok_or(EditorError::InvalidReference)?;
                let rect = Rect { x, y, width: width.get(), height: height.get() };
                match rect.area(image.rect()) {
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
                let rows = layer.chunks(image.width() as usize).skip(y as usize).take(rect.height as usize);
                Ok(Reading::Pixels { revision, rows: rows.map(|row| hex(&row[columns.clone()])).collect() })
            }
            Read::PreviewImage { image, frame, x, y, width, height, scale } => {
                let one = |id| project.frame_position(image, id).map(|(image_index, frame)| (image_index, Some(frame)));
                let (image_index, one) = match frame {
                    Some(FrameChoice::All) => (project.image_position(image)?, None),
                    Some(FrameChoice::One(id)) => one(Some(id))?,
                    None => one(None)?,
                };
                let image = &project.images()[image_index];
                let (first, count, ways_out) = match one {
                    Some(position) => (position, 1, "preview a smaller area"),
                    None => (0, image.frame_ids().len() as u32, "preview a smaller area, or one frame by its ID"),
                };
                let side = LIMITS.preview_side_px;
                let (x, width) = span(x, width, image.width());
                let (y, height) = span(y, height, image.height());
                let rect = Rect { x, y, width, height };
                rect.area(image.rect()).map_err(|error| match error {
                    EditorError::ResourceLimit => Rejection::new(error, format!("a preview is at most {side} pixels on each side; {ways_out}")),
                    _ => error.into(),
                })?;
                let grid = |scale: u32| Grid::widest(count, Size { w: width * scale, h: height * scale }, side);
                let largest = (1..=side / width.max(height)).rev().find(|&scale| grid(scale).fits(side)).ok_or_else(|| {
                    let message = format!("{count} frames of this area do not fit in a preview, which is at most {side} pixels on each side; {ways_out}");
                    Rejection::new(EditorError::ResourceLimit, message)
                })?;
                let scale = scale.map_or(largest, NonZeroU32::get);
                if scale > largest {
                    let message =
                        format!("a preview is at most {side} pixels on each side, so this area allows a scale up to {largest}; lower the scale or {ways_out}");
                    return Err(Rejection::new(EditorError::ResourceLimit, message));
                }
                let grid = grid(scale);
                let png = grid.to_png(|index| image.enlarge_over_checkerboard(first + index, rect, scale))?;
                let listed = || {
                    let frames = image.frame_ids().zip(image.durations_ms()).zip(grid.corners()).enumerate();
                    frames.map(|(position, ((id, duration_ms), corner))| ShownFrame { id, position, at: [corner.x, corner.y], duration_ms }).collect()
                };
                let frames = one.is_none().then(listed);
                Ok(Reading::Image { png, revision, x, y, width, height, scale, frames })
            }
        }
    }
}

fn span(start: Option<u32>, length: Option<NonZeroU32>, side: u32) -> (u32, u32) {
    let start = start.unwrap_or(0);
    (start, length.map_or(side.saturating_sub(start).max(1), NonZeroU32::get))
}
