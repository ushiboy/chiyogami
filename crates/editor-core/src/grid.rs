use serde::Serialize;

use crate::{EditorError, codec::encode_png};

/// Cells of equal size without gaps, from left to right and then down. The unused ones at the end are transparent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub(crate) count: u32,
    pub(crate) columns: u32,
    pub(crate) cell: Size,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Size {
    pub(crate) w: u32,
    pub(crate) h: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Corner {
    pub(crate) x: u32,
    pub(crate) y: u32,
}

impl Grid {
    /// As many columns as `side_px` holds, which is at least the width of a cell. The rows may still be too many for it.
    pub(crate) fn widest(count: u32, cell: Size, side_px: u32) -> Self {
        Self { count, columns: count.min(side_px / cell.w), cell }
    }

    pub(crate) const fn size(&self) -> Size {
        Size { w: self.columns * self.cell.w, h: self.rows() * self.cell.h }
    }

    pub(crate) const fn rows(&self) -> u32 {
        self.count.div_ceil(self.columns)
    }

    pub(crate) fn fits(&self, side_px: u32) -> bool {
        let Size { w, h } = self.size();
        w.max(h) <= side_px
    }

    pub(crate) fn corners(self) -> impl Iterator<Item = Corner> {
        (0..self.count).map(move |index| Corner { x: index % self.columns * self.cell.w, y: index / self.columns * self.cell.h })
    }

    pub(crate) fn to_png(self, cell_rgba: impl Fn(usize) -> Result<Vec<u8>, EditorError>) -> Result<Vec<u8>, EditorError> {
        let Size { w, h } = self.size();
        encode_png(w, h, &self.rgba(cell_rgba)?)
    }

    pub(crate) fn rgba(self, cell_rgba: impl Fn(usize) -> Result<Vec<u8>, EditorError>) -> Result<Vec<u8>, EditorError> {
        let Size { w, h } = self.size();
        let stride = w as usize * 4;
        let mut rgba = vec![0; stride * h as usize];
        for (index, corner) in self.corners().enumerate() {
            let start = corner.y as usize * stride + corner.x as usize * 4;
            let pixels = cell_rgba(index)?;
            for (target, source) in rgba[start..].chunks_mut(stride).zip(pixels.chunks_exact(self.cell.w as usize * 4)) {
                target[..source.len()].copy_from_slice(source);
            }
        }
        Ok(rgba)
    }
}
