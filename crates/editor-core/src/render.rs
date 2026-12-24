use crate::{
    EditorError, Project, Rect,
    command::Preview,
    model::{palette_entry, validate_palette, validate_pixel_count},
};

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

/// Turns a cel's palette indices into RGBA bytes, four per pixel in the same row-major order.
pub fn cel_to_rgba(pixels: &[u8], palette: &[[u8; 4]]) -> Result<Vec<u8>, EditorError> {
    validate_pixel_count(pixels)?;
    validate_palette(palette)?;
    pixels.iter().map(|&index| palette_entry(palette, index)).collect::<Result<Vec<_>, _>>().map(Vec::into_flattened)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 4]; 3] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    #[test]
    fn a_raw_cel_requires_at_least_one_pixel() {
        assert_eq!(cel_to_rgba(&[], &PALETTE), Err(EditorError::InvalidDimensions), "an empty buffer has no image");
    }

    #[test]
    fn raw_rgba_rejects_oversized_pixels_and_invalid_palette_counts() {
        assert_eq!(cel_to_rgba(&vec![0; 1024 * 1024 + 1], &PALETTE).err(), Some(EditorError::ResourceLimit), "pixel count is bounded");
        assert_eq!(cel_to_rgba(&[0], &[[0; 4]; 257]).err(), Some(EditorError::ResourceLimit), "palette length is bounded");
        assert_eq!(cel_to_rgba(&[0], &[]), Err(EditorError::InvalidPalette), "a palette needs an entry");
    }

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
