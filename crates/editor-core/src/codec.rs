use crate::{EditorError, Project, cel_to_rgba, model::pixel_count};

impl Project {
    pub fn to_png(&self) -> Result<Vec<u8>, EditorError> {
        cel_to_png(self.width(), self.pixels(), self.colors())
    }
}

impl From<png::EncodingError> for EditorError {
    fn from(_: png::EncodingError) -> Self {
        Self::PngEncoding
    }
}

/// Encodes a cel as an 8-bit RGBA PNG `width` pixels wide, with as many rows as `pixels` fills.
pub fn cel_to_png(width: u32, pixels: &[u8], palette: &[[u8; 4]]) -> Result<Vec<u8>, EditorError> {
    let columns = usize::try_from(width).map_err(|_| EditorError::ResourceLimit)?;
    let rows = pixels.len().checked_div(columns).ok_or(EditorError::InvalidDimensions)?;
    let height = u32::try_from(rows).map_err(|_| EditorError::ResourceLimit)?;
    if pixel_count(width, height)? != pixels.len() {
        return Err(EditorError::InvalidDimensions);
    }
    let rgba = cel_to_rgba(pixels, palette)?;

    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 4]; 3] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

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
