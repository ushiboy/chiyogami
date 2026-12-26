use serde::Serialize;

use crate::{EditorError, Project, Rejection, codec::encode_png, model::LIMITS};

/// Every frame in cells of equal size without gaps, from left to right and then down.
pub struct Sheet<'a> {
    project: &'a Project,
    columns: u32,
    size: Size,
}

impl Project {
    /// Without `columns`, the sheet has as few rows as fit in the limits.
    pub fn sheet(&self, columns: Option<u32>) -> Result<Sheet<'_>, Rejection> {
        let count = self.frame_ids().len() as u32;
        let size = |columns: u32| Size { w: columns * self.width(), h: count.div_ceil(columns) * self.height() };
        let fits = |columns: &u32| size(*columns).fits();
        let widest = || (1..=count).rev().find(fits);
        let columns = match columns {
            Some(columns) if !(1..=count).contains(&columns) => {
                let message = format!("the number of columns must be from 1 to {count}, the number of frames; leave it out to have it chosen");
                return Err(Rejection::new(EditorError::InvalidInput, message));
            }
            Some(columns) if fits(&columns) => columns,
            Some(columns) => {
                let Size { w, h } = size(columns);
                let refused = format!("{columns} columns make a sheet of {w}x{h} pixels");
                return Err(too_large(&refused, widest()));
            }
            None => widest().ok_or_else(|| too_large("the frames do not fit in one sheet", None))?,
        };
        Ok(Sheet { project: self, columns, size: size(columns) })
    }
}

impl Sheet<'_> {
    pub fn to_png(&self) -> Result<Vec<u8>, EditorError> {
        let Size { w, h } = self.size;
        let stride = w as usize * 4;
        let mut rgba = vec![0; stride * h as usize];
        for (frame, corner) in self.corners().enumerate() {
            let start = corner.y as usize * stride + corner.x as usize * 4;
            let pixels = self.project.rgba(frame)?;
            for (target, source) in rgba[start..].chunks_mut(stride).zip(pixels.chunks_exact(self.project.width() as usize * 4)) {
                target[..source.len()].copy_from_slice(source);
            }
        }
        encode_png(w, h, &rgba)
    }

    /// Where each frame is, how long it is shown and the named ranges, in the array form of Aseprite. `image` is the file name of the PNG.
    pub fn to_json(&self, image: &str) -> Result<String, EditorError> {
        let source_size = Size { w: self.project.width(), h: self.project.height() };
        let cell = |corner| Cell { corner, size: source_size };
        let frames = self.corners().zip(self.project.durations_ms()).enumerate().map(|(index, (corner, duration))| Entry {
            filename: index.to_string(),
            frame: cell(corner),
            rotated: false,
            trimmed: false,
            sprite_source_size: cell(Corner { x: 0, y: 0 }),
            source_size,
            duration,
        });
        let ranges = self.project.ranges().iter().map(|range| {
            let span = self.project.image.span(range);
            Tag { name: &range.name, from: *span.start(), to: *span.end(), direction: "forward" }
        });
        let meta = Meta { image, format: "RGBA8888", size: self.size, scale: "1", frame_tags: ranges.collect() };
        serde_json::to_string(&Coordinates { frames: frames.collect(), meta }).map_err(|_| EditorError::InvalidJson)
    }

    fn corners(&self) -> impl Iterator<Item = Corner> {
        let count = self.project.frame_ids().len() as u32;
        (0..count).map(|index| Corner { x: index % self.columns * self.project.width(), y: index / self.columns * self.project.height() })
    }
}

#[derive(Clone, Copy, Serialize)]
struct Size {
    w: u32,
    h: u32,
}

impl Size {
    const fn fits(self) -> bool {
        self.w <= LIMITS.sheet_side_px && self.h <= LIMITS.sheet_side_px && self.w * self.h <= LIMITS.sheet_pixels
    }
}

#[derive(Clone, Copy, Serialize)]
struct Corner {
    x: u32,
    y: u32,
}

#[derive(Serialize)]
struct Coordinates<'a> {
    frames: Vec<Entry>,
    meta: Meta<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    filename: String,
    frame: Cell,
    rotated: bool,
    trimmed: bool,
    sprite_source_size: Cell,
    source_size: Size,
    duration: u32,
}

#[derive(Serialize)]
struct Cell {
    #[serde(flatten)]
    corner: Corner,
    #[serde(flatten)]
    size: Size,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Meta<'a> {
    image: &'a str,
    format: &'static str,
    size: Size,
    scale: &'static str,
    frame_tags: Vec<Tag<'a>>,
}

#[derive(Serialize)]
struct Tag<'a> {
    name: &'a str,
    from: usize,
    to: usize,
    direction: &'static str,
}

fn too_large(refused: &str, fitting: Option<u32>) -> Rejection {
    let way_out = match fitting {
        Some(columns) => format!("use {columns} columns or leave the number out"),
        None => "no number of columns makes it fit; export single frames instead".into(),
    };
    let message = format!("{refused}, and a sheet is at most {} pixels on each side and {} in all; {way_out}", LIMITS.sheet_side_px, LIMITS.sheet_pixels);
    Rejection::new(EditorError::ResourceLimit, message)
}
