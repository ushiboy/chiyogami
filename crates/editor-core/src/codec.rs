use crate::{EditorError, Project, cel_to_rgba, model::validate_pixels};

impl Project {
    pub fn to_png(&self) -> Result<Vec<u8>, EditorError> {
        encode_png(self.width(), self.height(), &self.composite_rgba()?)
    }
}

impl From<png::EncodingError> for EditorError {
    fn from(_: png::EncodingError) -> Self {
        Self::PngEncoding
    }
}

/// Encodes a cel as an 8-bit RGBA PNG `width` pixels wide, with as many rows as `pixels` fills.
pub fn cel_to_png(width: u32, pixels: &[u8], palette: &[[u8; 4]]) -> Result<Vec<u8>, EditorError> {
    let count = u32::try_from(pixels.len()).map_err(|_| EditorError::ResourceLimit)?;
    let height = count.checked_div(width).ok_or(EditorError::InvalidDimensions)?;
    validate_pixels(width, height, pixels)?;
    encode_png(width, height, &cel_to_rgba(pixels, palette)?)
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, EditorError> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 4]; 3] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    #[test]
    fn raw_png_rejects_oversized_sides_and_invalid_palette_counts() {
        assert_eq!(cel_to_png(1024, &vec![0; 1024 * 1024 + 1], &PALETTE).err(), Some(EditorError::ResourceLimit), "the count limit precedes a partial row");
        for width in [1, 1025] {
            assert_eq!(cel_to_png(width, &[0; 1025], &PALETTE).err(), Some(EditorError::ResourceLimit), "neither side may exceed 1024 pixels");
        }
        assert_eq!(cel_to_png(1, &[0], &[[0; 4]; 257]).err(), Some(EditorError::ResourceLimit), "palette length is bounded");
        assert_eq!(cel_to_png(1, &[0], &[]), Err(EditorError::InvalidPalette), "a palette needs an entry");
    }

    #[test]
    fn a_cel_without_pixels_yields_no_png() {
        assert_eq!(cel_to_png(1, &[], &PALETTE), Err(EditorError::InvalidDimensions), "an image needs at least one row");
    }

    #[test]
    fn pixels_that_do_not_fill_whole_rows_yield_no_png() {
        assert_eq!(cel_to_png(2, &[0, 1, 2], &PALETTE), Err(EditorError::InvalidDimensions), "3 pixels are not rows of 2");
    }

    #[test]
    fn a_zero_width_yields_no_png() {
        assert_eq!(cel_to_png(0, &[], &PALETTE), Err(EditorError::InvalidDimensions), "an image needs at least one column");
    }

    #[test]
    fn png_export_reports_an_index_outside_the_palette() {
        assert_eq!(cel_to_png(1, &[3], &PALETTE), Err(EditorError::IndexOutsidePalette), "index 3 has no entry in a 3-colour palette");
    }
}
