use serde::Serialize;

use crate::{EditorError, Project, Rejection, codec::encode_png, model::LIMITS};

/// Every frame in cells of equal size without gaps, from left to right and then down.
pub struct Sheet<'a> {
    project: &'a Project,
    columns: u32,
    size: Size,
}

impl Project {
    /// Without `columns`, the sheet has as few rows as fit in the limit of its sides, which every project does.
    pub fn sheet(&self, columns: Option<u32>) -> Result<Sheet<'_>, Rejection> {
        let count = self.frame_ids().len() as u32;
        let widest = count.min(LIMITS.sheet_side_px / self.width());
        let columns = columns.unwrap_or(widest);
        if !(1..=count).contains(&columns) {
            let message = format!("the number of columns must be from 1 to {count}, the number of frames; leave it out to have it chosen");
            return Err(Rejection::new(EditorError::InvalidInput, message));
        }
        let size = Size { w: columns * self.width(), h: count.div_ceil(columns) * self.height() };
        if size.w.max(size.h) > LIMITS.sheet_side_px {
            let Size { w, h } = size;
            let side = LIMITS.sheet_side_px;
            let message = format!(
                "{columns} columns make a sheet of {w}x{h} pixels, and a sheet is at most {side} pixels on each side; use {widest} columns or leave the number out"
            );
            return Err(Rejection::new(EditorError::ResourceLimit, message));
        }
        Ok(Sheet { project: self, columns, size })
    }
}

impl Sheet<'_> {
    pub const fn columns(&self) -> u32 {
        self.columns
    }

    pub const fn rows(&self) -> u32 {
        self.size.h / self.project.height()
    }

    pub const fn width(&self) -> u32 {
        self.size.w
    }

    pub const fn height(&self) -> u32 {
        self.size.h
    }

    pub fn to_png(&self) -> Result<Vec<u8>, EditorError> {
        encode_png(self.size.w, self.size.h, &self.rgba()?)
    }

    pub fn rgba(&self) -> Result<Vec<u8>, EditorError> {
        let stride = self.size.w as usize * 4;
        let mut rgba = vec![0; stride * self.size.h as usize];
        for (frame, corner) in self.corners().enumerate() {
            let start = corner.y as usize * stride + corner.x as usize * 4;
            let pixels = self.project.rgba(frame)?;
            for (target, source) in rgba[start..].chunks_mut(stride).zip(pixels.chunks_exact(self.project.width() as usize * 4)) {
                target[..source.len()].copy_from_slice(source);
            }
        }
        Ok(rgba)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn req_018_every_project_that_can_be_saved_fits_in_a_sheet_without_choosing_columns() {
        let sizes = || 1..=LIMITS.side_px;
        for (width, height) in sizes().flat_map(|width| sizes().map(move |height| (width, height))) {
            let savable = LIMITS.frames.min(LIMITS.json_bytes / (2 * (width * height) as usize));
            let cells = (LIMITS.sheet_side_px / width) * (LIMITS.sheet_side_px / height);
            assert!(savable <= cells as usize, "{savable} frames of {width}x{height} have only {cells} cells");
        }
    }
}
