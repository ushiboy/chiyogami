use crate::{EditorError, Project, Rect, command::Preview};

const CHECKERBOARD: [[u8; 4]; 2] = [[0x99, 0x99, 0x99, 255], [0xCC, 0xCC, 0xCC, 255]];

impl Project {
    pub fn pick(&self, frame: usize, at: (u32, u32)) -> Result<u8, EditorError> {
        if !self.contains(at) {
            return Err(EditorError::OutsideImage);
        }
        let position = self.position(at) as usize;
        Ok(self.image.visible_cels(frame)?.rev().map(|(_, pixels)| pixels[position]).find(|&index| self.colors()[usize::from(index)][3] != 0).unwrap_or(0))
    }

    /// The whole frame as committed, without the preview that [`crate::Editor::rgba`] draws over it.
    pub fn rgba(&self, frame: usize) -> Result<Vec<u8>, EditorError> {
        self.composite_rect(frame, self.rect(), None)
    }

    pub(crate) fn composite_rect(&self, frame: usize, rect: Rect, preview: Option<&Preview>) -> Result<Vec<u8>, EditorError> {
        let mut rgba = vec![[0; 4]; rect.area(self)?];
        for (order, (index, layer)) in self.image.visible_cels(frame)?.enumerate() {
            let overlay = preview.filter(|p| p.index.frame == frame && p.index.layer == index);
            for (pixel, pos) in rgba.iter_mut().zip(rect.positions(self)) {
                let color = overlay.and_then(|p| p.pixels.get(&pos)).copied().unwrap_or(layer[pos as usize]);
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
        let rgba = self.composite_rect(frame, rect, None)?;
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
        Ok(enlarged.into_flattened())
    }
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
