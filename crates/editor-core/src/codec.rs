use crate::cel_to_rgba;

/// Encodes a cel as an 8-bit RGBA PNG `width` pixels wide, with as many rows as `pixels` fills.
/// Returns `None` when `width` is zero, `pixels` is empty or does not fill whole rows, or an index has no entry in `palette`.
pub fn cel_to_png(width: u32, pixels: &[u8], palette: &[[u8; 4]]) -> Option<Vec<u8>> {
    let columns = usize::try_from(width).ok().filter(|&columns| columns > 0)?;
    let rows = Some(pixels.len() / columns).filter(|&rows| rows > 0 && rows * columns == pixels.len())?;
    let height = u32::try_from(rows).ok()?;
    let rgba = cel_to_rgba(pixels, palette)?;

    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rgba).ok()?;
    writer.finish().ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: [[u8; 4]; 3] = [[0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a readable PNG");
        let mut rgba = vec![0; reader.output_buffer_size().expect("a bounded image")];
        let frame = reader.next_frame(&mut rgba).expect("one frame");
        rgba.truncate(frame.buffer_size());
        (frame.width, frame.height, rgba)
    }

    #[test]
    fn a_cel_becomes_an_rgba_png_of_its_width_and_rows() {
        let png = cel_to_png(3, &[2, 0, 1, 1, 2, 0], &PALETTE).expect("a 3x2 cel encodes");

        assert_eq!(
            decode(&png),
            (
                3,
                2,
                [[0xaa, 0xbb, 0xcc, 0x80], [0, 0, 0, 0], [0x33, 0x44, 0x55, 0xff], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80], [0, 0, 0, 0]].concat()
            ),
            "the PNG is 3 wide and 2 high and holds the palette colours row by row",
        );
    }

    #[test]
    fn a_cel_without_pixels_yields_no_png() {
        assert_eq!(cel_to_png(1, &[], &PALETTE), None, "an image needs at least one row");
    }

    #[test]
    fn pixels_that_do_not_fill_whole_rows_yield_no_png() {
        assert_eq!(cel_to_png(2, &[0, 1, 2], &PALETTE), None, "3 pixels are not rows of 2");
    }

    #[test]
    fn a_zero_width_yields_no_png() {
        assert_eq!(cel_to_png(0, &[], &PALETTE), None, "an image needs at least one column");
    }

    #[test]
    fn an_index_outside_the_palette_yields_no_png() {
        assert_eq!(cel_to_png(1, &[3], &PALETTE), None, "index 3 has no entry in a 3-colour palette");
    }
}
