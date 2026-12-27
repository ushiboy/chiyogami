use std::collections::{HashMap, hash_map::Entry};

use crate::{
    CelPosition, Editor, EditorError, Image, Project, Rect,
    command::{ImageCel, MapLayer, Overlay, Preview},
    model::LIMITS,
};

const CHECKERBOARD: [[u8; 4]; 2] = [[0x99, 0x99, 0x99, 255], [0xCC, 0xCC, 0xCC, 255]];

impl Editor {
    pub fn rgba(&self, image_index: usize, frame: usize, rect: Rect) -> Result<Vec<u8>, EditorError> {
        let overlay = match &self.preview {
            Some(Preview::Pixels(overlay)) if overlay.surface.image_index == image_index => Some(overlay),
            _ => None,
        };
        self.project().images[image_index].composite_rect(frame, rect, overlay)
    }

    /// The visible layers of a map with its preview, showing the first frame of each image. `rect` is in cells, and the picture is at most 4096 pixels on each
    /// side.
    pub fn map_rgba(&self, map_index: usize, rect: Rect) -> Result<Vec<u8>, EditorError> {
        let overlay = match &self.preview {
            Some(Preview::Cells(overlay)) if overlay.surface.map_index == map_index => Some(overlay),
            _ => None,
        };
        self.project().composite_map(map_index, rect, overlay)
    }
}

impl Project {
    pub(crate) fn enlarge_map_over_checkerboard(&self, map_index: usize, rect: Rect, scale: u32) -> Result<Vec<u8>, EditorError> {
        Ok(enlarge_over_checkerboard(&self.composite_map(map_index, rect, None)?, self.maps[map_index].area_px(rect), scale))
    }

    pub(crate) fn composite_map(&self, map_index: usize, rect: Rect, overlay: Option<&Overlay<MapLayer>>) -> Result<Vec<u8>, EditorError> {
        let map = &self.maps[map_index];
        rect.area(map.rect())?;
        let (tile_width, tile_height) = map.tile_size();
        let Rect { width, height, .. } = map.area_px(rect);
        if width.max(height) > LIMITS.sheet_side_px {
            return Err(EditorError::ResourceLimit);
        }
        let mut pictures = HashMap::new();
        let mut rgba = vec![[0; 4]; (width * height) as usize];
        for (index, _) in map.layers().iter().enumerate().filter(|(_, layer)| layer.visible) {
            let cells = map.cells(index).ok_or(EditorError::InvalidReference)?;
            let overlay = overlay.filter(|overlay| overlay.surface.layer == index);
            for (cell, position) in (0..).zip(rect.positions(map.rect())) {
                let tile = overlay.and_then(|overlay| overlay.values.get(&position)).copied().unwrap_or(cells[position as usize]);
                if tile == 0 {
                    continue;
                }
                let picture: &Vec<u8> = match pictures.entry(tile) {
                    Entry::Occupied(drawn) => drawn.into_mut(),
                    Entry::Vacant(undrawn) => {
                        let (image_index, area) = self.tile(tile)?;
                        undrawn.insert(self.images[image_index].composite_rect(0, area, None)?)
                    }
                };
                let corner = (cell / rect.width * tile_height * width + cell % rect.width * tile_width) as usize;
                let rows = picture.as_chunks().0.chunks(tile_width as usize);
                for (row, colors) in rgba[corner..].chunks_mut(width as usize).zip(rows) {
                    row.iter_mut().zip(colors).for_each(|(pixel, &color)| composite(pixel, color));
                }
            }
        }
        Ok(rgba.into_flattened())
    }
}

impl Image {
    pub fn pick(&self, frame: usize, at: (u32, u32)) -> Result<u8, EditorError> {
        if !self.rect().contains(at) {
            return Err(EditorError::OutsideImage);
        }
        let position = self.rect().position(at) as usize;
        Ok(self.visible_cels(frame)?.rev().map(|(_, pixels)| pixels[position]).find(|&index| self.colors()[usize::from(index)][3] != 0).unwrap_or(0))
    }

    /// The whole frame as committed, without the preview that [`crate::Editor::rgba`] draws over it.
    pub fn rgba(&self, frame: usize) -> Result<Vec<u8>, EditorError> {
        self.composite_rect(frame, self.rect(), None)
    }

    pub(crate) fn composite_rect(&self, frame: usize, rect: Rect, overlay: Option<&Overlay<ImageCel>>) -> Result<Vec<u8>, EditorError> {
        let mut rgba = vec![[0; 4]; rect.area(self.rect())?];
        for (order, (index, layer)) in self.visible_cels(frame)?.enumerate() {
            let overlay = overlay.filter(|overlay| overlay.surface.cel == CelPosition { frame, layer: index });
            for (pixel, pos) in rgba.iter_mut().zip(rect.positions(self.rect())) {
                let color = overlay.and_then(|overlay| overlay.values.get(&pos)).copied().unwrap_or(layer[pos as usize]);
                let value = self.colors()[usize::from(color)];
                if order == 0 {
                    *pixel = value;
                } else {
                    composite(pixel, value);
                }
            }
        }
        Ok(rgba.into_flattened())
    }

    pub(crate) fn enlarge_over_checkerboard(&self, frame: usize, rect: Rect, scale: u32) -> Result<Vec<u8>, EditorError> {
        Ok(enlarge_over_checkerboard(&self.composite_rect(frame, rect, None)?, rect, scale))
    }
}

fn enlarge_over_checkerboard(rgba: &[u8], rect: Rect, scale: u32) -> Vec<u8> {
    let over_grays = |&color: &[u8; 4]| {
        CHECKERBOARD.map(|mut gray| {
            composite(&mut gray, color);
            gray
        })
    };
    let pixels: Vec<_> = rgba.as_chunks().0.iter().map(over_grays).collect();
    let columns = enlarged_side(rect.x, rect.width, scale);
    let mut enlarged = Vec::with_capacity(pixels.len() * (scale * scale) as usize);
    for (y, below) in enlarged_side(rect.y, rect.height, scale) {
        let row = &pixels[y * rect.width as usize..];
        enlarged.extend(columns.iter().map(|&(x, right)| row[x][(right + below) % 2]));
    }
    enlarged.into_flattened()
}

fn enlarged_side(start: u32, length: u32, scale: u32) -> Vec<(usize, usize)> {
    let gray = |at: u32| if scale == 1 { at } else { u32::from(at % scale >= scale / 2) };
    (start * scale..(start + length) * scale).map(|at| ((at / scale - start) as usize, gray(at) as usize)).collect()
}

fn composite(bottom: &mut [u8; 4], top: [u8; 4]) {
    let alpha = u32::from(top[3]);
    if alpha == 0 {
        return;
    }
    if alpha == 255 {
        *bottom = top;
        return;
    }
    let source = alpha * 255;
    let destination = u32::from(bottom[3]) * (255 - alpha);
    let total = source + destination;
    for channel in 0..3 {
        let sum = u32::from(top[channel]) * source + u32::from(bottom[channel]) * destination;
        bottom[channel] = rounded_channel(sum, total);
    }
    bottom[3] = rounded_channel(total, 255);
}

fn rounded_channel(value: u32, divisor: u32) -> u8 {
    ((value + divisor / 2) / divisor) as u8
}
