use crate::{
    EditorError, Project, Rect,
    command::Preview,
    model::{palette_entry, validate_palette},
};

const CHECKERBOARD: [[u8; 4]; 2] = [[0x99, 0x99, 0x99, 255], [0xCC, 0xCC, 0xCC, 255]];

impl Project {
    pub fn pick(&self, at: (u32, u32)) -> Result<u8, EditorError> {
        if !self.contains(at) {
            return Err(EditorError::OutsideImage);
        }
        let position = self.position(at) as usize;
        Ok(self.visible_cels().rev().map(|(_, pixels)| pixels[position]).find(|&index| self.colors()[usize::from(index)][3] != 0).unwrap_or(0))
    }

    pub(crate) fn composite_rgba(&self) -> Result<Vec<u8>, EditorError> {
        self.composite_rect(self.rect(), None)
    }

    pub(crate) fn composite_rect(&self, rect: Rect, preview: Option<&Preview>) -> Result<Vec<u8>, EditorError> {
        let mut rgba = vec![[0; 4]; rect.area(self)?];
        for (order, (index, layer)) in self.visible_cels().enumerate() {
            let overlay = preview.filter(|p| p.index == index);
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

    pub(crate) fn enlarge_over_checkerboard(&self, rect: Rect, scale: u32) -> Result<Vec<u8>, EditorError> {
        let rgba = self.composite_rect(rect, None)?;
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

pub(crate) fn cel_to_rgba(pixels: &[u8], palette: &[[u8; 4]]) -> Result<Vec<u8>, EditorError> {
    validate_palette(palette)?;
    pixels.iter().map(|&index| palette_entry(palette, index)).collect::<Result<Vec<_>, _>>().map(Vec::into_flattened)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 4]; 3] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    #[test]
    fn each_pixel_takes_the_rgba_of_its_palette_entry() {
        let rgba = cel_to_rgba(&[2, 0, 1], &PALETTE);

        assert_eq!(
            rgba,
            Ok(vec![0xaa, 0xbb, 0xcc, 0x80, 0, 0, 0, 0, 0x33, 0x44, 0x55, 0xff]),
            "every index is replaced by its palette colour, in row-major order",
        );
    }

    #[test]
    fn a_raw_cel_keeps_an_opaque_palette_entry_zero() {
        assert_eq!(cel_to_rgba(&[0], &[[1, 2, 3, 255]]), Ok(vec![1, 2, 3, 255]), "the raw preview uses the supplied alpha");
    }

    #[test]
    fn rgba_conversion_reports_an_index_outside_the_palette() {
        assert_eq!(cel_to_rgba(&[0, 3], &PALETTE), Err(EditorError::IndexOutsidePalette), "index 3 has no entry in a 3-colour palette");
    }
}
