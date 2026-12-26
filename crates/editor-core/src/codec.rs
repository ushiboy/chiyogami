use crate::model::{LIMITS, pixel_count, validate_pixels};
use crate::{EditorError, Project, Rect};
use png::Transformations;
use std::{collections::HashMap, io::Cursor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PngPalette {
    Created,
    Kept,
    Moved(u8),
    Shifted,
    Removed(u8, [u8; 4]),
}

impl From<png::DecodingError> for EditorError {
    fn from(_: png::DecodingError) -> Self {
        Self::InvalidPng
    }
}

impl Project {
    pub fn check_png_size_bytes(bytes: usize) -> Result<(), EditorError> {
        if bytes > LIMITS.png_bytes { Err(EditorError::PngTooLarge) } else { Ok(()) }
    }

    pub fn from_png(name: &str, data: &[u8]) -> Result<(Self, PngPalette), EditorError> {
        Self::check_png_size_bytes(data.len())?;
        let mut options = png::DecodeOptions::default();
        options.set_ignore_text_chunk(true);
        options.set_ignore_iccp_chunk(true);
        options.set_ignore_adler32(false);
        options.set_skip_ancillary_crc_failures(false);
        let mut decoder = png::Decoder::new_with_options(Cursor::new(data), options);
        decoder.set_limits(png::Limits { bytes: LIMITS.png_decoder_bytes });
        let header = decoder.read_header_info()?;
        let (width, height) = header.size();
        let count = pixel_count(width, height).map_err(|_| EditorError::PngDimensions)?;
        if header.color_type != png::ColorType::Indexed {
            decoder.set_transformations(Transformations::ALPHA | Transformations::STRIP_16);
        }
        let mut reader = decoder.read_info()?;
        if reader.info().animation_control.is_some() {
            return Err(EditorError::AnimatedPng);
        }
        let len = reader.output_buffer_size().filter(|&len| len <= count * 4).ok_or(EditorError::InvalidPng)?;
        let mut buffer = vec![0; len];
        let output = reader.next_frame(&mut buffer)?;
        reader.finish()?;
        let mut pixels = Vec::with_capacity(count);
        let (colors, change) = if output.color_type == png::ColorType::Indexed {
            let bits = output.bit_depth as usize;
            for row in buffer.chunks_exact(output.line_size) {
                for x in 0..width as usize {
                    pixels.push((row[x * bits / 8] >> (8 - bits - x * bits % 8)) & (255 >> (8 - bits)));
                }
            }
            indexed_palette(reader.info(), &mut pixels)?
        } else {
            (collect_colors(&buffer, output.color_type.samples(), &mut pixels)?, PngPalette::Created)
        };
        validate_pixels(width, height, &pixels)?;
        let mut project = Self::new(name, width, height, &colors)?;
        project.image.pixels_mut(crate::CelPosition::FIRST).copy_from_slice(&pixels);
        Ok((project, change))
    }
}

fn collect_colors(buffer: &[u8], channels: usize, pixels: &mut Vec<u8>) -> Result<Vec<[u8; 4]>, EditorError> {
    let mut colors = vec![[0; 4]];
    let mut indices = HashMap::new();
    for sample in buffer.chunks_exact(channels) {
        let color = match *sample {
            [g, a] => [g, g, g, a],
            [r, g, b, a] => [r, g, b, a],
            _ => return Err(EditorError::InvalidPng),
        };
        let index = if color[3] == 0 {
            0
        } else if let Some(&i) = indices.get(&color) {
            i
        } else {
            let i = u8::try_from(colors.len()).map_err(|_| EditorError::TooManyColors)?;
            colors.push(color);
            indices.insert(color, i);
            i
        };
        pixels.push(index);
    }
    Ok(colors)
}

fn indexed_palette(info: &png::Info<'_>, pixels: &mut [u8]) -> Result<(Vec<[u8; 4]>, PngPalette), EditorError> {
    let entries = info.palette.as_deref().ok_or(EditorError::InvalidPng)?;
    let (rgb, tail) = entries.as_chunks::<3>();
    let alpha = info.trns.as_deref().unwrap_or_default();
    if !tail.is_empty() || rgb.is_empty() || rgb.len() > 1 << info.bit_depth as usize || alpha.len() > rgb.len() {
        return Err(EditorError::InvalidPng);
    }
    let mut colors: Vec<_> = rgb.iter().enumerate().map(|(i, &[r, g, b])| [r, g, b, alpha.get(i).copied().unwrap_or(255)]).collect();
    let mut used = [false; LIMITS.palette_entries];
    let used = &mut used[..colors.len()];
    for &index in pixels.iter() {
        *used.get_mut(index as usize).ok_or(EditorError::IndexOutsidePalette)? = true;
    }
    let (at, first, change) = match alpha.iter().position(|&a| a == 0) {
        Some(0) => return Ok((colors, PngPalette::Kept)),
        Some(i) => (i, colors.remove(i), PngPalette::Moved(i as u8)),
        None if colors.len() < LIMITS.palette_entries => (colors.len(), [0; 4], PngPalette::Shifted),
        None => {
            let i = used.iter().rposition(|&u| !u).ok_or(EditorError::PaletteFull)?;
            (i, [0; 4], PngPalette::Removed(i as u8, colors.remove(i)))
        }
    };
    colors.insert(0, first);
    for index in pixels {
        if (*index as usize) < at {
            *index += 1;
        } else if *index as usize == at {
            *index = 0;
        }
    }
    Ok((colors, change))
}

impl Project {
    pub fn to_png(&self, frame: usize) -> Result<Vec<u8>, EditorError> {
        encode_png(self.width(), self.height(), &self.composite_rect(frame, self.rect(), None)?)
    }

    pub(crate) fn preview_png(&self, frame: usize, rect: Rect, scale: u32) -> Result<Vec<u8>, EditorError> {
        encode_png(rect.width * scale, rect.height * scale, &self.enlarge_over_checkerboard(frame, rect, scale)?)
    }
}

impl From<png::EncodingError> for EditorError {
    fn from(_: png::EncodingError) -> Self {
        Self::PngEncoding
    }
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
