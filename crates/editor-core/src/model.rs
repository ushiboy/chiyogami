mod json;

use serde::{Deserialize, Serialize};

pub(crate) const LIMITS: Limits = Limits {
    side_px: 1024,
    pixels: 1024 * 1024,
    palette_entries: 256,
    batch_commands: 10_000,
    batch_pixel_visits: 8_388_608,
    history_bytes: 64 * 1024 * 1024,
    json_bytes: 16 * 1024 * 1024,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    id: ProjectId,
    name: String,
    palette: Palette,
    image: Image,
}

impl Project {
    pub fn new(name: &str, width: u32, height: u32, colors: &[[u8; 4]]) -> Result<Self, EditorError> {
        let count = validate_image(width, height, colors)?;
        let palette = Palette { id: PaletteId("palette-1".into()), colors: colors.to_vec() };
        let layer = Layer { id: LayerId("layer-1".into()) };
        let cel = Cel { layer_id: layer.id.clone(), pixels: vec![0; count] };
        let frame = Frame { id: FrameId("frame-1".into()), cel };
        let image = Image { id: ImageId("image-1".into()), width, height, palette_id: palette.id.clone(), layer, frame };
        Ok(Self { id: ProjectId("project-1".into()), name: name.to_owned(), palette, image })
    }

    pub const fn width(&self) -> u32 {
        self.image.width
    }

    pub const fn height(&self) -> u32 {
        self.image.height
    }

    pub fn colors(&self) -> &[[u8; 4]] {
        &self.palette.colors
    }

    pub fn pixels(&self) -> &[u8] {
        &self.image.frame.cel.pixels
    }

    pub(crate) fn contains(&self, (x, y): (u32, u32)) -> bool {
        x < self.width() && y < self.height()
    }

    pub(crate) fn position(&self, (x, y): (u32, u32)) -> u32 {
        y * self.width() + x
    }

    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.image.frame.cel.pixels
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorError {
    InvalidDimensions,
    InvalidJson,
    InvalidReference,
    UnsupportedFormat,
    InvalidPalette,
    IndexOutsidePalette,
    OutsideImage,
    HistoryEmpty,
    ResourceLimit,
    PngEncoding,
}

impl std::fmt::Display for EditorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidDimensions => "the pixels must fill rows of the given width with at least one row and column",
            Self::InvalidJson => "the project JSON is invalid",
            Self::InvalidReference => "a project reference is invalid",
            Self::UnsupportedFormat => "the project format is unsupported",
            Self::InvalidPalette => "the project needs a palette with a transparent first entry",
            Self::IndexOutsidePalette => "a pixel's index is outside the palette",
            Self::OutsideImage => "a coordinate is outside the image",
            Self::HistoryEmpty => "there is no edit to undo or redo in that direction",
            Self::ResourceLimit => "the input exceeds a resource limit",
            Self::PngEncoding => "the image could not be encoded as PNG",
        })
    }
}

impl std::error::Error for EditorError {}

pub(crate) struct Limits {
    side_px: u32,
    pixels: usize,
    palette_entries: usize,
    pub(crate) batch_commands: usize,
    pub(crate) batch_pixel_visits: usize,
    pub(crate) history_bytes: usize,
    json_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    id: PaletteId,
    #[serde(with = "json::colors")]
    colors: Vec<[u8; 4]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    id: ImageId,
    width: u32,
    height: u32,
    palette_id: PaletteId,
    #[serde(rename = "layers", with = "json::one")]
    layer: Layer,
    #[serde(rename = "frames", with = "json::one")]
    frame: Frame,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: LayerId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    id: FrameId,
    #[serde(rename = "cels", with = "json::one")]
    cel: Cel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cel {
    layer_id: LayerId,
    #[serde(deserialize_with = "json::pixels")]
    pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PaletteId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ImageId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LayerId(String);
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FrameId(String);

pub(crate) fn palette_entry(colors: &[[u8; 4]], index: u8) -> Result<[u8; 4], EditorError> {
    colors.get(usize::from(index)).copied().ok_or(EditorError::IndexOutsidePalette)
}

pub(crate) fn pixel_count(width: u32, height: u32) -> Result<usize, EditorError> {
    if width == 0 || height == 0 {
        return Err(EditorError::InvalidDimensions);
    }
    usize::try_from(u64::from(width) * u64::from(height)).map_err(|_| EditorError::ResourceLimit)
}

fn validate_image(width: u32, height: u32, colors: &[[u8; 4]]) -> Result<usize, EditorError> {
    if width > LIMITS.side_px || height > LIMITS.side_px {
        return Err(EditorError::ResourceLimit);
    }
    let count = pixel_count(width, height)?;
    if count > LIMITS.pixels {
        return Err(EditorError::ResourceLimit);
    }
    if colors.len() > LIMITS.palette_entries || !matches!(palette_entry(colors, 0), Ok([_, _, _, 0])) {
        return Err(EditorError::InvalidPalette);
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [[u8; 4]; 3] = [[1, 2, 3, 0], [0x33, 0x44, 0x55, 0xff], [0xaa, 0xbb, 0xcc, 0x80]];

    #[test]
    fn creating_an_oversized_image_is_rejected_before_allocating_pixels() {
        for (width, height) in [(1025, 1), (1, 1025), (65536, 65536), (u32::MAX, u32::MAX)] {
            assert!(Project::new("Star", width, height, &COLORS).is_err(), "{width} by {height} exceeds the image limit");
        }
        let largest = Project::new("Star", 1024, 1024, &COLORS).expect("the maximum dimensions are inclusive");
        assert_eq!(largest.pixels().len(), 1024 * 1024, "the entire image fits at the limit");
    }

    #[test]
    fn an_empty_image_requires_positive_width_and_height() {
        for (width, height) in [(0, 1), (1, 0), (0, 0)] {
            assert!(Project::new("Star", width, height, &COLORS).is_err(), "{width} by {height} has no pixels");
        }
    }

    #[test]
    fn creating_a_project_requires_one_to_256_palette_entries() {
        for count in [0, 257] {
            assert!(Project::new("Star", 1, 1, &vec![[0; 4]; count]).is_err(), "{count} colors are outside the allowed range");
        }
        for count in [1, 256] {
            let project = Project::new("Star", 1, 1, &vec![[0; 4]; count]).expect("a valid palette length");
            assert_eq!(project.colors().len(), count, "both palette limits are inclusive");
        }
    }

    #[test]
    fn creating_a_project_rejects_a_nontransparent_palette_entry_zero() {
        for alpha in [1, 128, 255] {
            let colors = [[0, 0, 0, alpha], [0; 4]];
            assert_eq!(Project::new("Star", 1, 1, &colors), Err(EditorError::InvalidPalette), "alpha {alpha} is not transparent");
        }
    }

    #[test]
    fn creating_a_project_makes_an_empty_image_of_the_requested_size_and_palette() {
        let project = Project::new("Star", 3, 2, &COLORS).expect("a valid project");
        let image = &project.image;

        assert_eq!(project.name, "Star", "the project keeps its name");
        assert_eq!((project.width(), project.height()), (3, 2), "the requested dimensions");
        assert_eq!(project.colors(), COLORS, "all supplied RGBA values are preserved");
        assert_eq!(project.pixels(), [0; 6], "the entire image is transparent");
        assert_eq!(image.palette_id, project.palette.id, "the image refers to the project palette");
        assert_eq!(image.frame.cel.layer_id, image.layer.id, "the cel belongs to the image layer");
    }
}
