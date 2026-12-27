use serde::Serialize;

use crate::{
    EditorError, Project, Rejection,
    grid::{Corner, Grid, Size},
    model::LIMITS,
};

/// Every frame in cells of equal size without gaps, from left to right and then down.
pub struct Sheet<'a> {
    project: &'a Project,
    grid: Grid,
}

impl Project {
    /// Without `columns`, the sheet has as few rows as fit in the limit of its sides, which every project does.
    pub fn sheet(&self, columns: Option<u32>) -> Result<Sheet<'_>, Rejection> {
        let count = self.frame_ids().len() as u32;
        let side = LIMITS.sheet_side_px;
        let widest = Grid::widest(count, Size { w: self.width(), h: self.height() }, side);
        let grid = Grid { columns: columns.unwrap_or(widest.columns), ..widest };
        if !(1..=count).contains(&grid.columns) {
            let message = format!("the number of columns must be from 1 to {count}, the number of frames; leave it out to have it chosen");
            return Err(Rejection::new(EditorError::InvalidInput, message));
        }
        if !grid.fits(side) {
            let Size { w, h } = grid.size();
            let message = format!(
                "{} columns make a sheet of {w}x{h} pixels, and a sheet is at most {side} pixels on each side; use {} columns or leave the number out",
                grid.columns, widest.columns
            );
            return Err(Rejection::new(EditorError::ResourceLimit, message));
        }
        Ok(Sheet { project: self, grid })
    }
}

impl Sheet<'_> {
    pub const fn layout(&self) -> SheetLayout {
        let Size { w: width, h: height } = self.grid.size();
        SheetLayout { width, height, columns: self.grid.columns, rows: self.grid.rows(), frame_count: self.grid.count }
    }

    pub fn to_png(&self) -> Result<Vec<u8>, EditorError> {
        self.grid.to_png(|frame| self.project.rgba(frame))
    }

    pub fn rgba(&self) -> Result<Vec<u8>, EditorError> {
        self.grid.rgba(|frame| self.project.rgba(frame))
    }

    /// Where each frame is, how long it is shown and the named ranges, in the array form of Aseprite. `image` is the file name of the PNG.
    pub fn to_json(&self, image: &str) -> Result<String, EditorError> {
        let source_size = self.grid.cell;
        let cell = |corner| Cell { corner, size: source_size };
        let frames = self.grid.corners().zip(self.project.durations_ms()).enumerate().map(|(index, (corner, duration))| Entry {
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
        let meta = Meta { image, format: "RGBA8888", size: self.grid.size(), scale: "1", frame_tags: ranges.collect() };
        serde_json::to_string(&Coordinates { frames: frames.collect(), meta }).map_err(|_| EditorError::InvalidJson)
    }
}

/// `width` and `height` are those of the whole sheet in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SheetLayout {
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    pub frame_count: u32,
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
